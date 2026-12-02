//! Devices the user has allowed: they reconnect without asking.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The consent store.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownDevices {
    devices: BTreeSet<String>,
}

impl KnownDevices {
    /// Loads the store; a missing file is an empty store.
    ///
    /// # Errors
    /// I/O errors other than "not found", or an invalid file.
    pub fn load(path: &Path) -> std::io::Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(s) => toml::from_str(&s)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }

    /// Saves the store, creating parent directories.
    ///
    /// # Errors
    /// I/O errors.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let s = toml::to_string(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        std::fs::write(path, s)
    }

    /// True when the device with this identity key was allowed before.
    pub fn is_known(&self, key: &str) -> bool {
        self.devices.contains(key)
    }

    /// Remembers a device.
    pub fn remember(&mut self, key: &str) {
        self.devices.insert(key.to_string());
    }

    /// `known-devices.toml` in [`config_dir`].
    pub fn default_path() -> PathBuf {
        config_dir().join("known-devices.toml")
    }
}

/// Car Droid's settings folder, the platform's own: `$XDG_CONFIG_HOME/cardroid` (falling back
/// to `~/.config/cardroid`) on Linux and other Unix systems, `%APPDATA%\cardroid` on Windows,
/// `~/Library/Application Support/cardroid` on macOS. Std only: no crate for three cases.
pub fn config_dir() -> PathBuf {
    let var = |k: &str| {
        std::env::var_os(k)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let base = if cfg!(windows) {
        var("APPDATA").or_else(|| var("USERPROFILE").map(|h| h.join("AppData").join("Roaming")))
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library").join("Application Support"))
    } else {
        var("XDG_CONFIG_HOME")
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    };
    base.unwrap_or_else(|| PathBuf::from(".")).join("cardroid")
}

/// The user's home folder: `$HOME` on Linux and macOS, `%USERPROFILE%` on Windows (where `HOME`
/// is usually unset, or set by a Unix-like shell to something else).
pub fn home_dir() -> Option<PathBuf> {
    let key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(key)
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}
