// SPDX-License-Identifier: GPL-3.0-or-later
//! A SquashFS partition edited in memory: read with `backhand` (MIT OR Apache-2.0), patched by a
//! recipe, written back. This is how [`crate::build_image`] works on Windows and macOS, where
//! there are no squashfs-tools to run and (on Windows) a folder cannot hold Unix modes, owners,
//! symlinks or device nodes. Linux keeps squashfs-tools ([`crate::image`]).
//!
//! It produces what the Linux path produces, as `mksquashfs -noappend -all-root -no-xattrs
//! -comp <c> -b <size> -mkfs-time <t>` does from the unpacked and patched folder: every entry
//! owned by root, the original's compression (default options) and block size, its creation
//! time, the same modes, contents, symlink targets and device numbers, and the recipe's changes
//! with the same refusals (`..`, absolute paths, symlinks on the way). Entries the recipe
//! creates or changes get the build's time, as files written into a folder do. Not the same bytes:
//! another writer lays the filesystem out differently. `tests/memfs.rs` builds images both ways
//! on Linux and compares them entry by entry.
//!
//! It also follows the Linux path where that path departs from the original partition, so both
//! give the key the same filesystem: `unsquashfs` run as an ordinary user drops the setuid and
//! setgid bits of the partition's own files and directories, the recipe never sees device nodes,
//! and `mksquashfs` gives them the time of packing.
//!
//! Known differences, none of which a reader of the filesystem sees: the root directory's
//! timestamp is 0 (backhand offers no way to set it), there is no NFS export table (only
//! exporting the filesystem over NFS needs one), and hard links come out as separate entries
//! with the same contents (stored once). A recipe that rewrites a hard-linked file in place
//! (`replace_line`) changes every name of it on Linux, only the one it names here.

use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::path::Path;

use backhand::compression::Compressor;
use backhand::{FilesystemCompressor, FilesystemReader, FilesystemWriter, InnerNode, NodeHeader};

use crate::error::ImageError;
use crate::image::{SquashInfo, squash_info};
use crate::recipe::{Op, Recipe};

/// Permission bits (with setuid, setgid and sticky) of a new directory: what `mkdir` gives under
/// the usual umask 022.
const NEW_DIR_MODE: u16 = 0o755;

/// Owner, permissions and modification time of an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Meta {
    /// Permission bits, with setuid, setgid and sticky.
    pub mode: u16,
    /// Owner.
    pub uid: u32,
    /// Group.
    pub gid: u32,
    /// Modification time, seconds since 1970.
    pub mtime: u32,
}

/// What an entry is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Body {
    /// A directory (its entries are the tree's paths below it).
    Dir,
    /// A regular file and its contents.
    File(Vec<u8>),
    /// A symlink and its target, as stored.
    Symlink(String),
    /// A character device and its encoded device number.
    Char(u32),
    /// A block device and its encoded device number.
    Block(u32),
    /// A named pipe.
    Fifo,
    /// A socket.
    Socket,
}

/// One entry of the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Owner, mode and time.
    pub meta: Meta,
    /// Kind and contents.
    pub body: Body,
}

/// A whole SquashFS filesystem in memory: the root's metadata and every other entry by its path
/// (`app/lib/x.so`, `/`-separated, relative to the root).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tree {
    /// The root directory's metadata.
    pub root: Meta,
    /// Every entry below the root, parents before their children.
    pub entries: BTreeMap<String, Entry>,
}

fn bad(msg: impl Into<String>) -> ImageError {
    ImageError::BadSquashfs(msg.into())
}

fn io(context: impl Into<String>, kind: std::io::ErrorKind, msg: &str) -> ImageError {
    ImageError::io(context, std::io::Error::new(kind, msg.to_owned()))
}

/// Runs a backhand call, turning both its errors and its panics (it unwraps file names that are
/// not UTF-8 on Windows) into [`ImageError`]s: the flasher's worker must get an answer.
fn guarded<T>(what: &str, f: impl FnOnce() -> Result<T, ImageError>) -> Result<T, ImageError> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(r) => r,
        Err(_) => Err(bad(format!(
            "{what}: the SquashFS library gave up (a file name that is not UTF-8?)"
        ))),
    }
}

/// A name or symlink target with a control character is refused, as the Linux path refuses it.
fn check_text(text: &str, what: &str) -> Result<(), ImageError> {
    if text.chars().any(|c| (c as u32) < 0x20 || c as u32 == 0x7f) {
        return Err(bad(format!("a {what} contains a control character")));
    }
    Ok(())
}

impl Tree {
    /// Reads a SquashFS filesystem (`bytes` from its superblock on) into memory.
    ///
    /// # Errors
    /// [`ImageError::BadSquashfs`] for anything backhand cannot read, a name or symlink target
    /// that is not UTF-8 text or holds a control character.
    pub fn read(bytes: &[u8]) -> Result<Self, ImageError> {
        squash_info(bytes)?;
        guarded("reading the filesystem", || {
            let fs = FilesystemReader::from_reader(Cursor::new(bytes))
                .map_err(|e| bad(format!("reading the filesystem: {e}")))?;
            let meta = |h: &NodeHeader| Meta {
                mode: h.permissions & 0o7777,
                uid: h.uid,
                gid: h.gid,
                mtime: h.mtime,
            };
            let mut root = None;
            let mut entries = BTreeMap::new();
            for node in fs.files() {
                let mut parts = Vec::new();
                for c in node.fullpath.components() {
                    match c {
                        std::path::Component::RootDir => {}
                        std::path::Component::Normal(n) => {
                            let n = n.to_str().ok_or_else(|| bad("a file name is not UTF-8"))?;
                            check_text(n, "file name")?;
                            parts.push(n.to_owned());
                        }
                        _ => return Err(bad("an entry has an unexpected path")),
                    }
                }
                if parts.is_empty() {
                    root = Some(meta(&node.header));
                    continue;
                }
                let body = match &node.inner {
                    InnerNode::Dir(_) => Body::Dir,
                    InnerNode::File(f) => {
                        let mut data = Vec::new();
                        fs.file(f)
                            .reader()
                            .read_to_end(&mut data)
                            .map_err(|e| bad(format!("reading /{}: {e}", parts.join("/"))))?;
                        Body::File(data)
                    }
                    InnerNode::Symlink(s) => {
                        let target = s
                            .link
                            .to_str()
                            .ok_or_else(|| bad("a symlink target is not UTF-8"))?;
                        check_text(target, "symlink target")?;
                        Body::Symlink(target.to_owned())
                    }
                    InnerNode::CharacterDevice(d) => Body::Char(d.device_number),
                    InnerNode::BlockDevice(d) => Body::Block(d.device_number),
                    InnerNode::NamedPipe => Body::Fifo,
                    InnerNode::Socket => Body::Socket,
                };
                entries.insert(
                    parts.join("/"),
                    Entry {
                        meta: meta(&node.header),
                        body,
                    },
                );
            }
            let root = root.ok_or_else(|| bad("the filesystem has no root"))?;
            Ok(Tree { root, entries })
        })
    }

    /// Writes the tree as a SquashFS filesystem with `info`'s compression (its default options,
    /// as `mksquashfs -comp` without `-X` options uses) and block size, `mkfs_time` as its
    /// creation time, every entry owned by root, padded to 4 KiB.
    ///
    /// # Errors
    /// [`ImageError::BadSquashfs`] for a compression this builder does not write (it writes xz
    /// and gzip) or a block size SquashFS does not allow, and backhand's errors.
    pub fn write(&self, info: &SquashInfo, mkfs_time: u32) -> Result<Vec<u8>, ImageError> {
        let compressor = match info.compression.as_str() {
            "xz" => Compressor::Xz,
            "gzip" => Compressor::Gzip,
            other => {
                return Err(bad(format!(
                    "{other} compression: this system's image builder writes xz and gzip only; \
                     build this image on Linux (squashfs-tools)"
                )));
            }
        };
        let bs = info.block_size;
        if !(4096..=1 << 20).contains(&bs) || !bs.is_power_of_two() {
            return Err(bad(format!("block size {bs} is not a SquashFS block size")));
        }
        guarded("writing the filesystem", || {
            let err = |e: backhand::BackhandError| bad(format!("writing the filesystem: {e}"));
            let mut fs = FilesystemWriter::default();
            fs.set_block_size(bs);
            fs.set_time(mkfs_time);
            fs.set_only_root_id();
            fs.set_compressor(FilesystemCompressor::new(compressor, None).map_err(err)?);
            fs.set_root_mode(self.root.mode);
            fs.set_root_uid(0);
            fs.set_root_gid(0);
            // `-all-root`: every entry is root's.
            let header = |m: &Meta| NodeHeader::new(m.mode, 0, 0, m.mtime);
            for (path, entry) in &self.entries {
                let at = format!("/{path}");
                let h = header(&entry.meta);
                match &entry.body {
                    Body::Dir => fs.push_dir(&at, h),
                    Body::File(data) => fs.push_file(Cursor::new(data.as_slice()), &at, h),
                    Body::Symlink(target) => fs.push_symlink(target, &at, h),
                    Body::Char(n) => fs.push_char_device(*n, &at, h),
                    Body::Block(n) => fs.push_block_device(*n, &at, h),
                    Body::Fifo => fs.push_fifo(&at, h),
                    Body::Socket => fs.push_socket(&at, h),
                }
                .map_err(err)?;
            }
            let mut out = Cursor::new(Vec::new());
            fs.write(&mut out).map_err(err)?;
            Ok(out.into_inner())
        })
    }

    /// Applies `recipe` to the tree as [`crate::apply`] applies it to a folder, with the same
    /// refusals; `put` sources come from `recipe_dir` on this computer. Entries it creates or
    /// changes, and the directories it adds to or removes from, get `now` as their time.
    /// Returns one line per operation, as [`crate::apply`] does.
    ///
    /// # Errors
    /// The errors [`crate::apply`] gives for the same recipe on the same tree.
    pub fn apply(
        &mut self,
        recipe: &Recipe,
        recipe_dir: &Path,
        now: u32,
    ) -> Result<Vec<String>, ImageError> {
        let mut log = Vec::new();
        for op in &recipe.ops {
            match op {
                Op::Put { src, dst, mode } => {
                    let src_path = crate::recipe::source_path(recipe_dir, src)?;
                    let data = std::fs::read(&src_path).map_err(|e| {
                        ImageError::io(format!("reading {}", src_path.display()), e)
                    })?;
                    let len = data.len();
                    self.write_file(dst, data, *mode, now)?;
                    log.push(format!("put {dst} ({len} bytes, mode {mode:04o})"));
                }
                Op::ReplaceLine {
                    file,
                    find,
                    replace,
                } => {
                    let target = self.resolve(file, false, false, now)?;
                    let entry = self.entries.get_mut(&target).ok_or_else(|| {
                        io(
                            format!("reading {target}"),
                            std::io::ErrorKind::NotFound,
                            "no such file",
                        )
                    })?;
                    let Body::File(bytes) = &entry.body else {
                        return Err(io(
                            format!("reading {target}"),
                            std::io::ErrorKind::InvalidInput,
                            "not a regular file",
                        ));
                    };
                    let text = String::from_utf8(bytes.clone())
                        .map_err(|_| ImageError::BadRecipe(format!("{file} is not UTF-8 text")))?;
                    let out = crate::recipe::replace_line(&text, file, find, replace)?;
                    entry.body = Body::File(out.into_bytes());
                    entry.meta.mtime = now;
                    log.push(format!("replace_line {file}: `{find}` -> `{replace}`"));
                }
                Op::ExtractLypack {
                    archive,
                    files,
                    dst,
                    mode,
                } => {
                    for name in files {
                        if split(name)?.len() != 1 {
                            return Err(ImageError::UnsafePath(
                                name.clone(),
                                "is not a plain name",
                            ));
                        }
                    }
                    let source = self.resolve(archive, false, false, now)?;
                    let raw = match self.entries.get(&source).map(|e| &e.body) {
                        Some(Body::File(raw)) => raw.clone(),
                        Some(_) => {
                            return Err(io(
                                format!("reading {source}"),
                                std::io::ErrorKind::InvalidInput,
                                "not a regular file",
                            ));
                        }
                        None => {
                            return Err(io(
                                format!("reading {source}"),
                                std::io::ErrorKind::NotFound,
                                "no such file",
                            ));
                        }
                    };
                    let names: Vec<&str> = files.iter().map(String::as_str).collect();
                    for (name, data) in crate::lypack::extract(&raw, &names)? {
                        let rel = format!("{}/{name}", dst.trim_end_matches('/'));
                        self.write_file(&rel, data, *mode, now)?;
                    }
                    log.push(format!(
                        "extract_lypack {archive}: {} -> {dst}/ (mode {mode:04o})",
                        files.join(", ")
                    ));
                }
                Op::Remove { path } => {
                    let target = self.resolve(path, false, true, now)?;
                    let entry = self.entries.remove(&target).ok_or_else(|| {
                        io(
                            format!("removing {target}"),
                            std::io::ErrorKind::NotFound,
                            "no such file or directory",
                        )
                    })?;
                    if entry.body == Body::Dir {
                        let inside = format!("{target}/");
                        self.entries.retain(|k, _| !k.starts_with(&inside));
                    }
                    self.touch_parent(&target, now);
                    log.push(format!("remove {path}"));
                }
            }
        }
        Ok(log)
    }

    /// Makes the tree what the Linux path's unpacked folder holds, and returns the device nodes
    /// it took out. `unsquashfs` run as an ordinary user drops the setuid and setgid bits of
    /// every file and directory (it keeps the sticky bit), its symlinks are rwxrwxrwx as every
    /// Linux symlink is, and it does not create device nodes:
    /// they are recorded apart and handed back to `mksquashfs` at pack time, so a recipe never
    /// sees them ([`Tree::put_back_devices`]).
    fn unpack_like_linux(&mut self) -> Vec<(String, Entry)> {
        self.root.mode &= !0o6000;
        let mut devices = Vec::new();
        self.entries.retain(|path, e| match e.body {
            Body::Char(_) | Body::Block(_) => {
                devices.push((path.clone(), e.clone()));
                false
            }
            _ => true,
        });
        for e in self.entries.values_mut() {
            if matches!(e.body, Body::Symlink(_)) {
                // A symlink made on Linux is always rwxrwxrwx, whatever the image said.
                e.meta.mode = 0o777;
            } else {
                e.meta.mode &= !0o6000;
            }
        }
        devices
    }

    /// Puts the device nodes back as `mksquashfs -p` does at pack time: with the time of packing,
    /// their own mode and owner, and only where the folder has a directory for them and nothing
    /// else at their path (a file there wins; with no directory the node is dropped).
    fn put_back_devices(&mut self, devices: Vec<(String, Entry)>, now: u32) {
        for (path, mut entry) in devices {
            let parent_ok = match path.rsplit_once('/') {
                Some((parent, _)) => self.entries.get(parent).map(|e| &e.body) == Some(&Body::Dir),
                None => true,
            };
            if parent_ok && !self.entries.contains_key(&path) {
                entry.meta.mtime = now;
                self.entries.insert(path, entry);
            }
        }
    }

    /// The directory holding `path` changed: its time becomes `now`.
    fn touch_parent(&mut self, path: &str, now: u32) {
        match path.rsplit_once('/') {
            Some((parent, _)) => {
                if let Some(e) = self.entries.get_mut(parent) {
                    e.meta.mtime = now;
                }
            }
            None => self.root.mtime = now,
        }
    }

    /// Adds `entry` at `path`, whose parent must be a directory.
    fn add(&mut self, path: &str, entry: Entry, now: u32) -> Result<(), ImageError> {
        if let Some((parent, _)) = path.rsplit_once('/')
            && self.entries.get(parent).map(|e| &e.body) != Some(&Body::Dir)
        {
            return Err(io(
                format!("writing {path}"),
                std::io::ErrorKind::NotADirectory,
                "not a directory",
            ));
        }
        self.entries.insert(path.to_owned(), entry);
        self.touch_parent(path, now);
        Ok(())
    }

    /// [`crate::recipe`]'s `resolve`, on the tree: `rel` checked component by component,
    /// refusing `..`, absolute paths and symlinks on the way (the last one too unless
    /// `last_may_be_symlink`); with `create_parents` the missing directories are created.
    fn resolve(
        &mut self,
        rel: &str,
        create_parents: bool,
        last_may_be_symlink: bool,
        now: u32,
    ) -> Result<String, ImageError> {
        let parts = split(rel)?;
        let mut cur = String::new();
        for (i, part) in parts.iter().enumerate() {
            if !cur.is_empty() {
                cur.push('/');
            }
            cur.push_str(part);
            let last = i + 1 == parts.len();
            let body = self.entries.get(&cur).map(|e| &e.body);
            if matches!(body, Some(Body::Symlink(_))) && !(last && last_may_be_symlink) {
                return Err(ImageError::UnsafePath(rel.into(), "goes through a symlink"));
            }
            if !last && create_parents && body.is_none() {
                let dir = Entry {
                    meta: Meta {
                        mode: NEW_DIR_MODE,
                        uid: 0,
                        gid: 0,
                        mtime: now,
                    },
                    body: Body::Dir,
                };
                self.add(&cur.clone(), dir, now)?;
            }
        }
        Ok(cur)
    }

    /// Writes a new file at `rel` (parents created, an existing file replaced) with `mode`.
    fn write_file(
        &mut self,
        rel: &str,
        data: Vec<u8>,
        mode: u32,
        now: u32,
    ) -> Result<(), ImageError> {
        let target = self.resolve(rel, true, false, now)?;
        if self.entries.get(&target).map(|e| &e.body) == Some(&Body::Dir) {
            return Err(ImageError::UnsafePath(rel.to_owned(), "is a directory"));
        }
        self.entries.remove(&target);
        let entry = Entry {
            meta: Meta {
                mode: (mode & 0o7777) as u16,
                uid: 0,
                gid: 0,
                mtime: now,
            },
            body: Body::File(data),
        };
        self.add(&target, entry, now)
    }
}

/// The components of a recipe path, as `Path::components` splits it on Unix (on `/` only, on
/// every system): `..` and absolute paths refused, `.` and empty components skipped.
fn split(rel: &str) -> Result<Vec<&str>, ImageError> {
    if rel.starts_with('/') {
        return Err(ImageError::UnsafePath(rel.into(), "is absolute"));
    }
    let mut out = Vec::new();
    for c in rel.split('/') {
        match c {
            "" | "." => {}
            ".." => return Err(ImageError::UnsafePath(rel.into(), "contains `..`")),
            c => out.push(c),
        }
    }
    if out.is_empty() {
        return Err(ImageError::UnsafePath(rel.into(), "names the root itself"));
    }
    Ok(out)
}

/// How two trees that should hold the same filesystem differ, one line per difference (none:
/// equivalent). Paths, kinds, contents, symlink targets, device numbers, owners and modes must
/// match, and so must the times of entries no build touched. Entries both sides give a time at
/// or after `built_from` were written by the builds: their times may differ by up to a minute,
/// and when they are directories their modes are compared without the group and other write
/// bits (a folder made on Linux takes the user's umask). The root's time is not compared (see
/// the module's notes).
pub fn differences(a: &Tree, b: &Tree, built_from: u32) -> Vec<String> {
    let mut out = Vec::new();
    let compare =
        |out: &mut Vec<String>, path: &str, ma: &Meta, mb: &Meta, dir: bool, root: bool| {
            let built = ma.mtime >= built_from && mb.mtime >= built_from;
            let mask = if built && dir { !0o022 } else { !0 };
            if ma.mode & mask != mb.mode & mask {
                out.push(format!(
                    "/{path}: mode {:04o} against {:04o}",
                    ma.mode, mb.mode
                ));
            }
            if (ma.uid, ma.gid) != (mb.uid, mb.gid) {
                out.push(format!(
                    "/{path}: owner {}:{} against {}:{}",
                    ma.uid, ma.gid, mb.uid, mb.gid
                ));
            }
            let times_differ = if built {
                ma.mtime.abs_diff(mb.mtime) > 60
            } else {
                ma.mtime != mb.mtime
            };
            if !root && times_differ {
                out.push(format!("/{path}: time {} against {}", ma.mtime, mb.mtime));
            }
        };
    compare(&mut out, "", &a.root, &b.root, true, true);
    for (path, ea) in &a.entries {
        let Some(eb) = b.entries.get(path) else {
            out.push(format!("/{path}: only in the first"));
            continue;
        };
        compare(
            &mut out,
            path,
            &ea.meta,
            &eb.meta,
            ea.body == Body::Dir,
            false,
        );
        if ea.body != eb.body {
            let kind = |b: &Body| match b {
                Body::Dir => "a directory".to_owned(),
                Body::File(d) => format!("a file of {} bytes", d.len()),
                Body::Symlink(t) => format!("a symlink to {t}"),
                Body::Char(n) => format!("character device {n:#x}"),
                Body::Block(n) => format!("block device {n:#x}"),
                Body::Fifo => "a named pipe".to_owned(),
                Body::Socket => "a socket".to_owned(),
            };
            let (ka, kb) = (kind(&ea.body), kind(&eb.body));
            if ka == kb {
                out.push(format!("/{path}: contents differ ({ka})"));
            } else {
                out.push(format!("/{path}: {ka} against {kb}"));
            }
        }
    }
    for path in b.entries.keys() {
        if !a.entries.contains_key(path) {
            out.push(format!("/{path}: only in the second"));
        }
    }
    out
}

/// The SquashFS partition `bytes` with `recipe` applied, rebuilt in memory with its own
/// compression, block size and creation time: what [`crate::image`]'s unpack, apply and pack
/// give on Linux. Fails when the result is larger than `max_size`.
///
/// # Errors
/// [`ImageError`] from reading, the recipe, writing, or [`ImageError::TooBig`].
pub fn rebuild_partition(
    bytes: &[u8],
    recipe: &Recipe,
    recipe_dir: &Path,
    max_size: u64,
) -> Result<(Vec<u8>, Vec<String>), ImageError> {
    let info = squash_info(bytes)?;
    let mkfs_time = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    let mut tree = Tree::read(bytes)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs().min(u64::from(u32::MAX)) as u32)
        .unwrap_or(0);
    let devices = tree.unpack_like_linux();
    let log = tree.apply(recipe, recipe_dir, now)?;
    tree.put_back_devices(devices, now);
    let fs = tree.write(&info, mkfs_time)?;
    let size = fs.len() as u64;
    if size > max_size {
        return Err(ImageError::TooBig {
            size,
            max: max_size,
        });
    }
    Ok((fs, log))
}
