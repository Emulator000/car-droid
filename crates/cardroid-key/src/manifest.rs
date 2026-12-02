//! Backup manifest: binds a flash dump to the chip it came from and to its SHA-256.

use std::io::{self, Read};
use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const MANIFEST_FILE: &str = "manifest.toml";

/// Why a manifest could not be written, loaded or verified.
#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    /// A file could not be read or written.
    #[error("manifest IO error: {0}")]
    Io(#[from] io::Error),
    /// `manifest.toml` is not valid.
    #[error("manifest is not valid: {0}")]
    Parse(#[from] toml::de::Error),
    /// The manifest could not be serialized.
    #[error("manifest cannot be serialized: {0}")]
    Serialize(#[from] toml::ser::Error),
    /// The image name is not a plain file name.
    #[error("image name `{0}` is not a plain file name")]
    BadImageName(String),
    /// The image size differs from the recorded flash size.
    #[error("image is {actual} bytes, manifest says {expected}")]
    SizeMismatch {
        /// Size recorded in the manifest.
        expected: u64,
        /// Size of the file on disk.
        actual: u64,
    },
    /// The image hash differs from the recorded one.
    #[error("image sha256 is {actual}, manifest says {expected}")]
    HashMismatch {
        /// Hash recorded in the manifest.
        expected: String,
        /// Hash of the file on disk.
        actual: String,
    },
}

/// Metadata of one flash dump.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupManifest {
    /// Version of the tool that made the dump.
    pub tool_version: String,
    /// Free-form label chosen by the user.
    pub label: String,
    /// Creation time, RFC 3339.
    pub created: String,
    /// SoC id reported over FEL.
    pub chip_id: u32,
    /// Human-readable SoC name.
    pub chip_name: String,
    /// Chip unique id (hex) the dump is bound to.
    pub unique_id: String,
    /// Flash size in bytes.
    pub flash_size: u64,
    /// File name of the image, relative to the backup directory.
    pub image: String,
    /// SHA-256 of the image, lowercase hex.
    pub sha256: String,
    /// How many identical full reads confirmed the dump.
    pub reads: u8,
}

fn check_name(name: &str) -> Result<(), ManifestError> {
    let p = Path::new(name);
    if name.is_empty() || p.file_name().map(|f| f != name).unwrap_or(true) {
        return Err(ManifestError::BadImageName(name.to_string()));
    }
    Ok(())
}

impl BackupManifest {
    /// Write `manifest.toml` and `<image>.sha256` (`sha256sum` format) into `dir`.
    pub fn write(&self, dir: &Path) -> Result<(), ManifestError> {
        check_name(&self.image)?;
        std::fs::create_dir_all(dir)?;
        std::fs::write(dir.join(MANIFEST_FILE), toml::to_string_pretty(self)?)?;
        std::fs::write(
            dir.join(format!("{}.sha256", self.image)),
            format!("{}  {}\n", self.sha256, self.image),
        )?;
        Ok(())
    }

    /// Read `manifest.toml` from `dir`.
    pub fn load(dir: &Path) -> Result<Self, ManifestError> {
        Ok(toml::from_str(&std::fs::read_to_string(
            dir.join(MANIFEST_FILE),
        )?)?)
    }

    /// Check that the image in `dir` still has the recorded size and SHA-256.
    pub fn verify(&self, dir: &Path) -> Result<(), ManifestError> {
        check_name(&self.image)?;
        let path = dir.join(&self.image);
        let actual = std::fs::metadata(&path)?.len();
        if actual != self.flash_size {
            return Err(ManifestError::SizeMismatch {
                expected: self.flash_size,
                actual,
            });
        }
        let hash = sha256_file(&path)?;
        if !hash.eq_ignore_ascii_case(&self.sha256) {
            return Err(ManifestError::HashMismatch {
                expected: self.sha256.clone(),
                actual: hash,
            });
        }
        Ok(())
    }
}

/// SHA-256 of a file as lowercase hex.
pub fn sha256_file(path: &Path) -> io::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

/// Today's date (UTC) as `YYYY-MM-DD`, for a backup's name.
pub fn today_utc() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    utc_date(secs)
}

/// The UTC date of `unix_secs` as `YYYY-MM-DD` (Howard Hinnant's civil-from-days algorithm).
pub fn utc_date(unix_secs: u64) -> String {
    let days = (unix_secs / 86_400) as i64;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}
