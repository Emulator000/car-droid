//! Errors of the image-editing side (SquashFS unpack and pack, recipes, OTA packages).

use std::path::PathBuf;

/// Why an image operation failed.
#[derive(Debug, thiserror::Error)]
pub enum ImageError {
    /// A filesystem operation failed.
    #[error("{context}: {source}")]
    Io {
        /// What was being done.
        context: String,
        /// The underlying error.
        source: std::io::Error,
    },
    /// An external tool is not installed.
    #[error("`{0}` not found on PATH: install squashfs-tools")]
    ToolMissing(String),
    /// Unpacking to a folder, patching one or packing one needs a Unix filesystem.
    #[error(
        "unpacking to a folder, patching it and packing it need a Unix system (Linux, or macOS \
         with squashfs-tools): a Windows folder cannot hold the files' modes, owners and links. \
         `cardroid-key image` builds a whole image in memory on any system"
    )]
    NeedsUnix,
    /// An external tool exited with an error.
    #[error("`{tool}` failed ({status}): {stderr}")]
    ToolFailed {
        /// Tool name.
        tool: String,
        /// Exit status description.
        status: String,
        /// Captured standard error, capped.
        stderr: String,
    },
    /// The layout has no partition with this name (or it lies outside the image).
    #[error("partition `{0}` not found in the image")]
    NoPartition(String),
    /// The partition does not hold a SquashFS filesystem.
    #[error("not a SquashFS image: {0}")]
    BadSquashfs(String),
    /// The repacked filesystem does not fit in its partition.
    #[error("repacked filesystem is {size} bytes but the partition holds only {max}")]
    TooBig {
        /// Size of the new filesystem.
        size: u64,
        /// Size of the partition.
        max: u64,
    },
    /// The destination of an unpack already exists.
    #[error("{0} already exists: remove it first")]
    Exists(PathBuf),
    /// A recipe could not be parsed.
    #[error("bad recipe: {0}")]
    BadRecipe(String),
    /// A recipe path is absolute, contains `..` or goes through a symlink.
    #[error("refusing path `{0}`: {1}")]
    UnsafePath(String, &'static str),
    /// A `replace_line` found no matching line.
    #[error("{file}: no line equals `{find}`")]
    NoMatch {
        /// File that was searched.
        file: String,
        /// Line that was looked for.
        find: String,
    },
    /// A `replace_line` found more than one matching line.
    #[error("{file}: {count} lines equal `{find}`, expected exactly one")]
    Ambiguous {
        /// File that was searched.
        file: String,
        /// Line that was looked for.
        find: String,
        /// Number of matches.
        count: usize,
    },
    /// An OTA package is malformed.
    #[error("bad OTA package: {0}")]
    BadOta(String),
    /// A vendor `lypack` archive is malformed, or lacks an entry.
    #[error("bad lypack archive: {0}")]
    BadArchive(String),
    /// A raw file does not look like what its partition holds.
    #[error("partition `{partition}` holds {holds}, but the file is {file}")]
    KindMismatch {
        /// The partition.
        partition: String,
        /// What it holds now.
        holds: &'static str,
        /// What the file looks like.
        file: String,
    },
}

impl ImageError {
    pub(crate) fn io(context: impl Into<String>, source: std::io::Error) -> Self {
        Self::Io {
            context: context.into(),
            source,
        }
    }
}
