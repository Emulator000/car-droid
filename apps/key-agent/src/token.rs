//! The side channel's pairing token file.

use std::io::{self, Write};
use std::path::Path;

/// Token length when the file is created.
const TOKEN_LEN: usize = 32;

/// Token file problems.
#[derive(Debug, thiserror::Error)]
pub enum TokenError {
    /// The file cannot be read or created.
    #[error("pairing token file {path}: {source}")]
    Io {
        /// The path.
        path: String,
        /// Underlying error.
        source: io::Error,
    },
    /// The file is empty: anyone could compute the side channel's HMAC.
    #[error("pairing token file {0} is empty; delete it to create a new token")]
    Empty(String),
    /// No random bytes available.
    #[error("cannot get random bytes: {0}")]
    Random(String),
}

/// Reads the token, creating the file (32 random bytes, mode 0600 on Unix, parent directory
/// included) when it is missing.
///
/// # Errors
/// [`TokenError`] when the file cannot be read or created, or is empty.
pub fn load_or_create(path: &Path) -> Result<Vec<u8>, TokenError> {
    let io_err = |source| TokenError::Io {
        path: path.display().to_string(),
        source,
    };
    match std::fs::read(path) {
        Ok(bytes) => return non_empty(path, bytes),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(io_err(e)),
    }
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(io_err)?;
    }
    let mut bytes = vec![0u8; TOKEN_LEN];
    getrandom::fill(&mut bytes).map_err(|e| TokenError::Random(e.to_string()))?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    // Readable by this user only. Windows has no mode bits: a file in the user's own profile
    // (`%APPDATA%`) is already private to that user.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let created = options.open(path);
    match created {
        Ok(mut f) => {
            f.write_all(&bytes).map_err(io_err)?;
            Ok(bytes)
        }
        // Another instance created it first: use its token.
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            non_empty(path, std::fs::read(path).map_err(io_err)?)
        }
        Err(e) => Err(io_err(e)),
    }
}

fn non_empty(path: &Path, bytes: Vec<u8>) -> Result<Vec<u8>, TokenError> {
    if bytes.is_empty() {
        Err(TokenError::Empty(path.display().to_string()))
    } else {
        Ok(bytes)
    }
}
