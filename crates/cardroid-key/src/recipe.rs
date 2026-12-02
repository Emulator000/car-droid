//! Declarative patches for an unpacked partition tree.
//!
//! ```toml
//! partition = "customer"
//!
//! [[op]]
//! kind = "put"
//! src = "cardroid-agent"          # relative to the recipe's directory
//! dst = "app/cardroid-agent"      # relative to the partition root
//! mode = "0755"               # octal string; a decimal integer (493) also works
//!
//! [[op]]
//! kind = "replace_line"
//! file = "app/lyLink.sh"
//! find = "raaservice -B -w"   # the whole trimmed line must equal this, exactly once
//! replace = "/mnt/customer/app/cardroid-supervisor"
//!
//! [[op]]
//! kind = "remove"
//! path = "app/libwcarplay_new.so"
//!
//! [[op]]
//! kind = "extract_lypack"     # files out of a vendor `lypack` archive in the tree
//! archive = "app/lylink"
//! files = ["liblyx264.so"]    # plain names inside the archive
//! dst = "app"                 # directory, relative to the partition root
//! mode = "0755"
//! ```
//!
//! TOML has no octal literal, so `mode` is either an integer (`493`) or a string that is
//! read as octal (`"0755"`). `put` defaults to `"0644"` when `mode` is left out.

use std::path::{Component, Path, PathBuf};

use serde::Deserialize;

use crate::error::ImageError;

/// A patch recipe: which partition it applies to and what to do to its tree.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Recipe {
    /// Partition name the recipe is meant for.
    pub partition: String,
    /// Operations, applied in order.
    #[serde(rename = "op", default)]
    pub ops: Vec<Op>,
}

/// One edit of the tree.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Op {
    /// Copy a file from the recipe's directory into the tree.
    Put {
        /// Source, relative to the recipe's directory.
        src: PathBuf,
        /// Destination, relative to the partition root.
        dst: String,
        /// Permission bits of the new file.
        #[serde(default = "default_mode", deserialize_with = "mode")]
        mode: u32,
    },
    /// Replace the single line whose trimmed content equals `find`.
    ReplaceLine {
        /// File, relative to the partition root.
        file: String,
        /// The whole trimmed line to look for.
        find: String,
        /// New content of the line (the original indentation is kept).
        replace: String,
    },
    /// Delete a file or directory.
    Remove {
        /// Path, relative to the partition root.
        path: String,
    },
    /// Write named files out of a vendor `lypack` archive in the tree (see [`crate::lypack`]).
    ExtractLypack {
        /// The archive, relative to the partition root.
        archive: String,
        /// Plain file names inside the archive.
        files: Vec<String>,
        /// Directory they are written to, relative to the partition root.
        dst: String,
        /// Permission bits of the new files.
        #[serde(default = "default_mode", deserialize_with = "mode")]
        mode: u32,
    },
}

fn default_mode() -> u32 {
    0o644
}

fn mode<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Mode {
        Int(u32),
        Text(String),
    }
    match Mode::deserialize(d)? {
        Mode::Int(n) if n <= 0o7777 => Ok(n),
        Mode::Int(n) => Err(serde::de::Error::custom(format!("mode {n} out of range"))),
        Mode::Text(t) => u32::from_str_radix(t.trim_start_matches("0o"), 8)
            .ok()
            .filter(|m| *m <= 0o7777)
            .ok_or_else(|| serde::de::Error::custom(format!("bad octal mode `{t}`"))),
    }
}

impl Recipe {
    /// Parse a recipe from TOML text.
    pub fn parse(text: &str) -> Result<Self, ImageError> {
        toml::from_str(text).map_err(|e| ImageError::BadRecipe(e.to_string()))
    }

    /// Read and parse a recipe file.
    pub fn load(path: &Path) -> Result<Self, ImageError> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| ImageError::io(format!("reading {}", path.display()), e))?;
        Self::parse(&text)
    }
}

/// Components of a relative, `..`-free path.
fn components(rel: &str) -> Result<Vec<&std::ffi::OsStr>, ImageError> {
    let mut out = Vec::new();
    for c in Path::new(rel).components() {
        match c {
            Component::Normal(n) => out.push(n),
            Component::CurDir => {}
            Component::ParentDir => {
                return Err(ImageError::UnsafePath(rel.into(), "contains `..`"));
            }
            _ => return Err(ImageError::UnsafePath(rel.into(), "is absolute")),
        }
    }
    if out.is_empty() {
        return Err(ImageError::UnsafePath(rel.into(), "names the root itself"));
    }
    Ok(out)
}

fn is_symlink(path: &Path) -> Result<bool, ImageError> {
    match std::fs::symlink_metadata(path) {
        Ok(m) => Ok(m.file_type().is_symlink()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(ImageError::io(format!("inspecting {}", path.display()), e)),
    }
}

/// Resolve `rel` inside `root`, refusing `..`, absolute paths and any symlink among the
/// existing components. With `create_parents` the missing parent directories are created
/// one at a time, so nothing is ever created behind a symlink. `last_may_be_symlink` lets
/// `remove` delete a link itself.
fn resolve(
    root: &Path,
    rel: &str,
    create_parents: bool,
    last_may_be_symlink: bool,
) -> Result<PathBuf, ImageError> {
    let parts = components(rel)?;
    let mut cur = root.to_path_buf();
    for (i, part) in parts.iter().enumerate() {
        cur.push(part);
        let last = i + 1 == parts.len();
        if is_symlink(&cur)? && !(last && last_may_be_symlink) {
            return Err(ImageError::UnsafePath(rel.into(), "goes through a symlink"));
        }
        if !last && create_parents && !cur.exists() {
            std::fs::create_dir(&cur)
                .map_err(|e| ImageError::io(format!("creating {}", cur.display()), e))?;
        }
    }
    Ok(cur)
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> Result<(), ImageError> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
        .map_err(|e| ImageError::io(format!("setting mode of {}", path.display()), e))
}

/// A folder on Windows cannot hold the modes a recipe sets ([`apply`] refuses to start there).
#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32) -> Result<(), ImageError> {
    Err(ImageError::NeedsUnix)
}

/// Where a `put` reads its source: `src` inside `recipe_dir`, refusing `..` and absolute paths.
pub(crate) fn source_path(recipe_dir: &Path, src: &Path) -> Result<PathBuf, ImageError> {
    let src_rel = src.to_string_lossy();
    let mut src_path = recipe_dir.to_path_buf();
    src_path.extend(components(&src_rel)?);
    Ok(src_path)
}

/// `text` with its one line whose trimmed content equals `find` replaced by `replace`, the
/// line's indentation and ending kept. No such line, or more than one, is an error.
pub(crate) fn replace_line(
    text: &str,
    file: &str,
    find: &str,
    replace: &str,
) -> Result<String, ImageError> {
    let hit = |l: &str| l.trim() == find;
    let count = text.split_inclusive('\n').filter(|l| hit(l)).count();
    match count {
        0 => {
            return Err(ImageError::NoMatch {
                file: file.to_owned(),
                find: find.to_owned(),
            });
        }
        1 => {}
        count => {
            return Err(ImageError::Ambiguous {
                file: file.to_owned(),
                find: find.to_owned(),
                count,
            });
        }
    }
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        if hit(line) {
            let indent = &line[..line.len() - line.trim_start().len()];
            let body = line.trim_end_matches(['\n', '\r']);
            out.push_str(indent);
            out.push_str(replace);
            out.push_str(&line[body.len()..]);
        } else {
            out.push_str(line);
        }
    }
    Ok(out)
}

/// Writes `data` at `rel` inside `root` (parents created, an existing file replaced) with
/// `mode`.
fn write_file(root: &Path, rel: &str, data: &[u8], mode: u32) -> Result<(), ImageError> {
    let target = resolve(root, rel, true, false)?;
    if target.is_dir() {
        return Err(ImageError::UnsafePath(rel.to_owned(), "is a directory"));
    }
    if target.exists() {
        std::fs::remove_file(&target)
            .map_err(|e| ImageError::io(format!("replacing {}", target.display()), e))?;
    }
    std::fs::write(&target, data)
        .map_err(|e| ImageError::io(format!("writing {}", target.display()), e))?;
    set_mode(&target, mode)
}

/// Apply the operations of `recipe` to the tree at `root`. `recipe_dir` is where `put`
/// sources are found. Returns one line per operation describing what was done.
///
/// A folder keeps the modes, owners and symlinks of a Unix filesystem only on Unix: on Windows
/// this refuses with [`ImageError::NeedsUnix`] ([`crate::build_image`] works in memory there).
pub fn apply(recipe: &Recipe, root: &Path, recipe_dir: &Path) -> Result<Vec<String>, ImageError> {
    if cfg!(not(unix)) {
        return Err(ImageError::NeedsUnix);
    }
    let mut log = Vec::new();
    for op in &recipe.ops {
        match op {
            Op::Put { src, dst, mode } => {
                let src_path = source_path(recipe_dir, src)?;
                let data = std::fs::read(&src_path)
                    .map_err(|e| ImageError::io(format!("reading {}", src_path.display()), e))?;
                write_file(root, dst, &data, *mode)?;
                log.push(format!("put {dst} ({} bytes, mode {mode:04o})", data.len()));
            }
            Op::ReplaceLine {
                file,
                find,
                replace,
            } => {
                let target = resolve(root, file, false, false)?;
                let bytes = std::fs::read(&target)
                    .map_err(|e| ImageError::io(format!("reading {}", target.display()), e))?;
                let text = String::from_utf8(bytes)
                    .map_err(|_| ImageError::BadRecipe(format!("{file} is not UTF-8 text")))?;
                let out = replace_line(&text, file, find, replace)?;
                std::fs::write(&target, out)
                    .map_err(|e| ImageError::io(format!("writing {}", target.display()), e))?;
                log.push(format!("replace_line {file}: `{find}` -> `{replace}`"));
            }
            Op::ExtractLypack {
                archive,
                files,
                dst,
                mode,
            } => {
                for name in files {
                    if components(name)?.len() != 1 {
                        return Err(ImageError::UnsafePath(name.clone(), "is not a plain name"));
                    }
                }
                let source = resolve(root, archive, false, false)?;
                let raw = std::fs::read(&source)
                    .map_err(|e| ImageError::io(format!("reading {}", source.display()), e))?;
                let names: Vec<&str> = files.iter().map(String::as_str).collect();
                for (name, data) in crate::lypack::extract(&raw, &names)? {
                    let rel = format!("{}/{name}", dst.trim_end_matches('/'));
                    write_file(root, &rel, &data, *mode)?;
                }
                log.push(format!(
                    "extract_lypack {archive}: {} -> {dst}/ (mode {mode:04o})",
                    files.join(", ")
                ));
            }
            Op::Remove { path } => {
                let target = resolve(root, path, false, true)?;
                let meta = std::fs::symlink_metadata(&target)
                    .map_err(|e| ImageError::io(format!("removing {}", target.display()), e))?;
                let res = if meta.is_dir() {
                    std::fs::remove_dir_all(&target)
                } else {
                    std::fs::remove_file(&target)
                };
                res.map_err(|e| ImageError::io(format!("removing {}", target.display()), e))?;
                log.push(format!("remove {path}"));
            }
        }
    }
    Ok(log)
}
