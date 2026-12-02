//! SquashFS partitions of a flash image: extract, repack with the same compression and
//! block size, and put the result back.
//!
//! Extraction uses `unsquashfs` and packing uses `mksquashfs` (squashfs-tools), run without
//! a shell. An unprivileged `unsquashfs` cannot create device nodes, and when it hits one it
//! aborts the extraction part-way (exit status 2 with files missing), so ignoring that
//! status is not safe. Instead the special files are listed first (`unsquashfs -lln`),
//! excluded from the extraction by name, and recorded in `<workdir>/<name>.special` as
//! ready-made `mksquashfs -p` pseudo definitions that `pack_partition` replays.
//!
//! That is the Linux way, and the way of the folder commands (`unpack`, `patch`, `pack`) on any
//! Unix system with squashfs-tools. [`build_image`] on Windows and macOS rebuilds the partition
//! in memory instead ([`crate::memfs`]): no tools to install, nothing that a Windows folder
//! would lose.

use std::ffi::OsString;
use std::path::Path;
use std::process::Command;

use crate::error::ImageError;
use crate::layout::FlashLayout;

const STDERR_CAP: usize = 2000;

/// Compression and block size of a SquashFS filesystem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SquashInfo {
    /// Compressor name as `mksquashfs -comp` spells it.
    pub compression: String,
    /// Block size in bytes.
    pub block_size: u32,
}

/// Read the SquashFS superblock.
pub fn squash_info(bytes: &[u8]) -> Result<SquashInfo, ImageError> {
    if bytes.len() < 96 || &bytes[..4] != b"hsqs" {
        return Err(ImageError::BadSquashfs("no `hsqs` superblock".into()));
    }
    let block_size = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
    let id = u16::from_le_bytes([bytes[20], bytes[21]]);
    let compression = match id {
        1 => "gzip",
        2 => "lzma",
        3 => "lzo",
        4 => "xz",
        5 => "lz4",
        6 => "zstd",
        other => {
            return Err(ImageError::BadSquashfs(format!(
                "unknown compression id {other}"
            )));
        }
    };
    Ok(SquashInfo {
        compression: compression.into(),
        block_size,
    })
}

fn run(tool: &str, args: &[OsString]) -> Result<Vec<u8>, ImageError> {
    let out = Command::new(tool).args(args).output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            ImageError::ToolMissing(tool.into())
        } else {
            ImageError::io(format!("running `{tool}`"), e)
        }
    })?;
    if !out.status.success() {
        let text = String::from_utf8_lossy(&out.stderr);
        let stderr: String = text.trim().chars().take(STDERR_CAP).collect();
        return Err(ImageError::ToolFailed {
            tool: tool.into(),
            status: out.status.to_string(),
            stderr,
        });
    }
    Ok(out.stdout)
}

/// Permission bits (with setuid, setgid, sticky) from the `rwxr-xr-x` part of a listing.
fn mode_from_perms(perms: &str) -> Option<u32> {
    let c: Vec<char> = perms.chars().skip(1).collect();
    if c.len() != 9 {
        return None;
    }
    let mut mode = 0;
    for (i, ch) in c.iter().enumerate() {
        let bit = 8 - i as u32;
        let special = match (i, ch) {
            (2, 's' | 'S') => Some(0o4000),
            (5, 's' | 'S') => Some(0o2000),
            (8, 't' | 'T') => Some(0o1000),
            _ => None,
        };
        if let Some(s) = special {
            mode |= s;
        }
        if matches!(ch, 'r' | 'w' | 'x' | 's' | 't') {
            mode |= 1 << bit;
        }
    }
    Some(mode)
}

fn bad_listing(msg: impl Into<String>) -> ImageError {
    ImageError::BadSquashfs(msg.into())
}

/// Is this the start of a `unsquashfs -lln` line (`-` `d` `l` `c` `b` `p` `s` plus nine
/// permission characters and a space)? A name with a newline in it breaks this.
fn looks_like_entry(line: &str) -> bool {
    let b = line.as_bytes();
    b.len() > 11
        && b"-dlcbps".contains(&b[0])
        && b[1..10].iter().all(|c| b"rwxsStT-".contains(c))
        && b[10] == b' '
}

/// Backslash-escape every character `mksquashfs -p` could treat specially: anything that is
/// not ASCII alphanumeric or one of `/._-`.
fn pseudo_escape(path: &str) -> String {
    let mut s = String::new();
    for ch in path.chars() {
        if !(ch.is_ascii_alphanumeric() || "/._-".contains(ch)) {
            s.push('\\');
        }
        s.push(ch);
    }
    s
}

fn decimal(text: &str) -> Option<u64> {
    (!text.is_empty() && text.len() <= 10 && text.bytes().all(|b| b.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

/// Device nodes in a `unsquashfs -lln` listing as `(path, pseudo definition)`, the
/// definition being `escaped-path c|b mode uid gid major minor`. The listing prints names
/// raw, so a control character in any name, a line that is not a listing entry, or a device
/// line that does not parse strictly is an error: the definitions are later handed to
/// `mksquashfs`, which would split a name at whitespace.
fn parse_special(listing: &str) -> Result<Vec<(String, String)>, ImageError> {
    const ROOT: &str = " squashfs-root/";
    let mut out = Vec::new();
    // Everything after `squashfs-root/` on every line (for symlinks: `name -> target`).
    let mut rests: Vec<&str> = Vec::new();
    for line in listing.lines().filter(|l| !l.is_empty()) {
        if line.chars().any(char::is_control) {
            return Err(bad_listing("a file name contains a control character"));
        }
        if !looks_like_entry(line) {
            return Err(bad_listing(format!(
                "unexpected listing line `{line}` (newline in a name?)"
            )));
        }
        let kind = line.as_bytes()[0] as char;
        if let Some(at) = line.find(ROOT) {
            rests.push(&line[at + ROOT.len()..]);
        }
        if kind != 'c' && kind != 'b' {
            continue;
        }
        let err = || bad_listing(format!("cannot parse device line `{line}`"));
        let at = line.find(ROOT).ok_or_else(err)?;
        let path = &line[at + ROOT.len()..];
        let head: Vec<&str> = line[..at].split_whitespace().collect();
        // perms, uid/gid, major and minor (one or two tokens), date, time
        if head.len() < 5 || head.len() > 6 {
            return Err(err());
        }
        let mode = mode_from_perms(head[0]).ok_or_else(err)?;
        let (uid, gid) = head[1].split_once('/').ok_or_else(err)?;
        let (uid, gid) = (decimal(uid).ok_or_else(err)?, decimal(gid).ok_or_else(err)?);
        let dev = head[2..head.len() - 2].concat();
        let (hi, lo) = dev.split_once(',').ok_or_else(err)?;
        // unsquashfs prints `%3d,%3d` of data>>8 and data&0xff of the encoded number
        let data = (decimal(hi).ok_or_else(err)? << 8) | decimal(lo).ok_or_else(err)?;
        let major = (data >> 8) & 0xfff;
        let minor = (data & 0xff) | ((data >> 12) & 0xfff00);
        if path.is_empty() {
            return Err(err());
        }
        out.push((
            path.to_string(),
            format!(
                "{} {kind} {mode:o} {uid} {gid} {major} {minor}",
                pseudo_escape(path)
            ),
        ));
    }
    // A real device node is a leaf that is listed once. Anything else sharing its name is
    // a carrier whose symlink target forged the device line (and would be excluded from
    // the extraction), so refuse. False positives fail closed.
    for (path, _) in &out {
        let mut seen = 0;
        for rest in &rests {
            let hit = *rest == path
                || rest.starts_with(&format!("{path}/"))
                || rest.starts_with(&format!("{path} -> "));
            if hit {
                seen += 1;
            }
        }
        if seen != 1 {
            return Err(bad_listing(format!(
                "device `{path}` is listed more than once or has children: forged listing?"
            )));
        }
    }
    Ok(out)
}

/// Refuse an unpacked tree that holds a control character in a name or symlink target.
#[cfg(unix)]
fn check_tree(dir: &Path) -> Result<(), ImageError> {
    use std::os::unix::ffi::OsStrExt;
    let ctl = |b: &[u8]| b.iter().any(|c| *c < 0x20 || *c == 0x7f);
    let entries = std::fs::read_dir(dir)
        .map_err(|e| ImageError::io(format!("reading {}", dir.display()), e))?;
    for entry in entries {
        let entry = entry.map_err(|e| ImageError::io(format!("reading {}", dir.display()), e))?;
        let path = entry.path();
        if ctl(entry.file_name().as_bytes()) {
            return Err(bad_listing("a file name contains a control character"));
        }
        let meta = std::fs::symlink_metadata(&path)
            .map_err(|e| ImageError::io(format!("inspecting {}", path.display()), e))?;
        if meta.file_type().is_symlink() {
            let target = std::fs::read_link(&path)
                .map_err(|e| ImageError::io(format!("reading link {}", path.display()), e))?;
            if ctl(target.as_os_str().as_bytes()) {
                return Err(bad_listing("a symlink target contains a control character"));
            }
        } else if meta.is_dir() {
            check_tree(&path)?;
        }
    }
    Ok(())
}

/// Check a `.special` line against the only shape `pack_partition` will pass on:
/// `escaped-path c|b octal-mode uid gid major minor`.
fn validate_definition(line: &str) -> Result<(), ImageError> {
    let err = || {
        bad_listing(format!(
            "invalid line in the special-files record: `{line}`"
        ))
    };
    let mut chars = line.chars();
    let mut path = String::new();
    loop {
        match chars.next().ok_or_else(err)? {
            '\\' => {
                let c = chars.next().ok_or_else(err)?;
                if c.is_control() {
                    return Err(err());
                }
                path.push(c);
            }
            ' ' => break,
            c if c.is_control() => return Err(err()),
            c => path.push(c),
        }
    }
    if path.is_empty()
        || path.starts_with('/')
        || path.split('/').any(|c| c.is_empty() || c == "..")
    {
        return Err(err());
    }
    let rest: Vec<&str> = chars.as_str().split(' ').collect();
    if rest.len() != 6 || !matches!(rest[0], "c" | "b") {
        return Err(err());
    }
    let octal = !rest[1].is_empty()
        && rest[1].len() <= 4
        && rest[1].bytes().all(|b| (b'0'..=b'7').contains(&b));
    if !octal || !rest[2..].iter().all(|t| decimal(t).is_some()) {
        return Err(err());
    }
    Ok(())
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), ImageError> {
    std::fs::write(path, bytes)
        .map_err(|e| ImageError::io(format!("writing {}", path.display()), e))
}

/// Extract partition `name` into `<workdir>/<name>/`. Device nodes cannot be created
/// without privileges, so they are recorded in `<workdir>/<name>.special` instead, and the
/// filesystem creation time in `<workdir>/<name>.mkfs-time`.
pub fn unpack_partition(
    image: &[u8],
    layout: &FlashLayout,
    name: &str,
    workdir: &Path,
) -> Result<SquashInfo, ImageError> {
    let bytes = layout
        .slice(image, name)
        .ok_or_else(|| ImageError::NoPartition(name.into()))?;
    let info = squash_info(bytes)?;
    if cfg!(not(unix)) {
        return Err(ImageError::NeedsUnix);
    }
    let target = workdir.join(name);
    if target.exists() {
        return Err(ImageError::Exists(target));
    }
    std::fs::create_dir_all(workdir)
        .map_err(|e| ImageError::io(format!("creating {}", workdir.display()), e))?;
    let sqsh = workdir.join(format!("{name}.sqsh"));
    write(&sqsh, bytes)?;
    let result = unpack_file(&sqsh, &target, workdir, name, bytes);
    let _ = std::fs::remove_file(&sqsh);
    result.map(|()| info)
}

/// A Windows folder cannot hold what the tree holds (modes, owners, symlinks).
#[cfg(not(unix))]
fn check_tree(_dir: &Path) -> Result<(), ImageError> {
    Err(ImageError::NeedsUnix)
}

fn unpack_file(
    sqsh: &Path,
    target: &Path,
    workdir: &Path,
    name: &str,
    bytes: &[u8],
) -> Result<(), ImageError> {
    let listing = run("unsquashfs", &["-lln".into(), sqsh.into()])?;
    let special = parse_special(&String::from_utf8_lossy(&listing))?;
    let mut args: Vec<OsString> = vec![
        "-no-xattrs".into(),
        "-no-progress".into(),
        "-quiet".into(),
        "-no-wildcards".into(),
        "-d".into(),
        target.into(),
    ];
    // Positional names after `-excludes` are exclusion names (the `-ef` file form does
    // not exclude anything in 4.7); `-no-wildcards` makes them literal, extglob included.
    args.push("-excludes".into());
    args.push(sqsh.into());
    for (path, _) in &special {
        args.push(path.into());
    }
    run("unsquashfs", &args)?;
    check_tree(target)?;
    let defs: Vec<&str> = special.iter().map(|(_, d)| d.as_str()).collect();
    let mut text = defs.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    write(&workdir.join(format!("{name}.special")), text.as_bytes())?;
    let mkfs_time = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    write(
        &workdir.join(format!("{name}.mkfs-time")),
        format!("{mkfs_time}\n").as_bytes(),
    )
}

/// Build a SquashFS from `<workdir>/<name>/` with the compression and block size of `info`,
/// recreating the recorded device nodes, and check it fits in `max_size`. The filesystem
/// creation time of the original is reused when recorded, so a repack of an unchanged tree
/// is reproducible.
pub fn pack_partition(
    workdir: &Path,
    name: &str,
    info: &SquashInfo,
    max_size: u64,
) -> Result<Vec<u8>, ImageError> {
    if cfg!(not(unix)) {
        return Err(ImageError::NeedsUnix);
    }
    let dir = workdir.join(name);
    if !dir.is_dir() {
        return Err(ImageError::io(
            format!("reading {}", dir.display()),
            std::io::Error::from(std::io::ErrorKind::NotFound),
        ));
    }
    let out = workdir.join(format!("{name}.new.sqsh"));
    let _ = std::fs::remove_file(&out);
    let mut args: Vec<OsString> = vec![
        (&dir).into(),
        (&out).into(),
        "-noappend".into(),
        "-all-root".into(),
        "-no-progress".into(),
        "-quiet".into(),
        "-no-xattrs".into(),
        "-comp".into(),
        (&info.compression).into(),
        "-b".into(),
        info.block_size.to_string().into(),
    ];
    if let Ok(t) = std::fs::read_to_string(workdir.join(format!("{name}.mkfs-time")))
        && let Ok(t) = t.trim().parse::<u32>()
    {
        args.push("-mkfs-time".into());
        args.push(t.to_string().into());
    }
    let special = workdir.join(format!("{name}.special"));
    let text = std::fs::read_to_string(&special)
        .map_err(|e| ImageError::io(format!("reading {}", special.display()), e))?;
    for def in text.lines().filter(|l| !l.trim().is_empty()) {
        validate_definition(def)?;
        args.push("-p".into());
        args.push(def.into());
    }
    let result = run("mksquashfs", &args).and_then(|_| {
        std::fs::read(&out).map_err(|e| ImageError::io(format!("reading {}", out.display()), e))
    });
    let _ = std::fs::remove_file(&out);
    let bytes = result?;
    let size = bytes.len() as u64;
    if size > max_size {
        return Err(ImageError::TooBig {
            size,
            max: max_size,
        });
    }
    Ok(bytes)
}

/// Like [`replace_partition`], for a raw file such as a vendor kernel or filesystem: when the
/// partition holds something recognisable ([`crate::known_magic`]), the file must be the same
/// kind, so a kernel never lands in a filesystem's place or the other way round.
///
/// # Errors
/// [`ImageError::KindMismatch`], and the errors of [`replace_partition`].
pub fn put_partition(
    image: &mut [u8],
    layout: &FlashLayout,
    name: &str,
    bytes: &[u8],
) -> Result<(), ImageError> {
    let current = layout
        .slice(image, name)
        .ok_or_else(|| ImageError::NoPartition(name.into()))?;
    if let Some(holds) = crate::known_magic(current) {
        let file = crate::known_magic(bytes);
        if file != Some(holds) {
            return Err(ImageError::KindMismatch {
                partition: name.into(),
                holds,
                file: file.unwrap_or("not recognisable").into(),
            });
        }
    }
    replace_partition(image, layout, name, bytes)
}

/// Write `bytes` at the start of partition `name` in `image`, filling the rest of the
/// partition with 0xFF (erased flash).
pub fn replace_partition(
    image: &mut [u8],
    layout: &FlashLayout,
    name: &str,
    bytes: &[u8],
) -> Result<(), ImageError> {
    let p = layout
        .get(name)
        .ok_or_else(|| ImageError::NoPartition(name.into()))?;
    if bytes.len() as u64 > p.size {
        return Err(ImageError::TooBig {
            size: bytes.len() as u64,
            max: p.size,
        });
    }
    let start = usize::try_from(p.offset).map_err(|_| ImageError::NoPartition(name.into()))?;
    let end =
        usize::try_from(p.offset + p.size).map_err(|_| ImageError::NoPartition(name.into()))?;
    let region = image
        .get_mut(start..end)
        .ok_or_else(|| ImageError::NoPartition(name.into()))?;
    region[..bytes.len()].copy_from_slice(bytes);
    region[bytes.len()..].fill(0xFF);
    Ok(())
}

/// What [`build_image`] produced.
#[derive(Debug)]
pub struct BuiltImage {
    /// The full new flash image.
    pub image: Vec<u8>,
    /// One line per recipe operation.
    pub log: Vec<String>,
    /// Bytes the repacked filesystem uses.
    pub used: u64,
    /// The partition's size.
    pub max: u64,
}

/// Builds a full image in one go: `base` with each vendor part written raw into its partition
/// (see [`put_partition`]), then the recipe's partition unpacked into `workdir`, patched with
/// `recipe` (sources in `recipe_dir`) and repacked with its own compression and block size.
/// `base` is never modified; `workdir` must not hold an earlier unpack of that partition.
///
/// On Linux this runs squashfs-tools in `workdir`; on Windows and macOS it is
/// [`build_image_in_memory`], which leaves `workdir` alone.
///
/// # Errors
/// [`ImageError`] from any step: an unknown partition, a vendor part of the wrong kind or size,
/// a recipe that does not apply, or a filesystem that no longer fits.
pub fn build_image(
    base: &[u8],
    layout: &FlashLayout,
    vendor_parts: &[(&str, &[u8])],
    recipe: &crate::Recipe,
    recipe_dir: &Path,
    workdir: &Path,
) -> Result<BuiltImage, ImageError> {
    if cfg!(not(target_os = "linux")) {
        return build_image_in_memory(base, layout, vendor_parts, recipe, recipe_dir);
    }
    let partition = recipe.partition.as_str();
    let max = layout
        .get(partition)
        .ok_or_else(|| ImageError::NoPartition(partition.into()))?
        .size;
    let mut image = base.to_vec();
    for (name, bytes) in vendor_parts {
        put_partition(&mut image, layout, name, bytes)?;
    }
    let info = unpack_partition(&image, layout, partition, workdir)?;
    let log = crate::recipe::apply(recipe, &workdir.join(partition), recipe_dir)?;
    let fs = pack_partition(workdir, partition, &info, max)?;
    replace_partition(&mut image, layout, partition, &fs)?;
    Ok(BuiltImage {
        image,
        log,
        used: fs.len() as u64,
        max,
    })
}

/// [`build_image`] without squashfs-tools or a work folder: the recipe's partition is read,
/// patched and rebuilt in memory ([`crate::memfs`]), with its own compression, block size and
/// creation time. What Windows and macOS use; on Linux the tests compare it with the tools.
///
/// # Errors
/// As [`build_image`]; a compression other than xz or gzip is refused.
pub fn build_image_in_memory(
    base: &[u8],
    layout: &FlashLayout,
    vendor_parts: &[(&str, &[u8])],
    recipe: &crate::Recipe,
    recipe_dir: &Path,
) -> Result<BuiltImage, ImageError> {
    let partition = recipe.partition.as_str();
    let max = layout
        .get(partition)
        .ok_or_else(|| ImageError::NoPartition(partition.into()))?
        .size;
    let mut image = base.to_vec();
    for (name, bytes) in vendor_parts {
        put_partition(&mut image, layout, name, bytes)?;
    }
    let current = layout
        .slice(&image, partition)
        .ok_or_else(|| ImageError::NoPartition(partition.into()))?;
    let (fs, log) = crate::memfs::rebuild_partition(current, recipe, recipe_dir, max)?;
    replace_partition(&mut image, layout, partition, &fs)?;
    Ok(BuiltImage {
        image,
        log,
        used: fs.len() as u64,
        max,
    })
}
