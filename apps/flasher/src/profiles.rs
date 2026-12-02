// SPDX-License-Identifier: GPL-3.0-or-later
//! Supported keys: every folder of `profiles/keys/` with a `key.toml`, and its payload (the files
//! `contrib/key/build.sh <profile> release` stages: `recipe.toml` and what it puts).

use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeyToml {
    name: String,
    fel: String,
    chip: String,
    flash_mib: u64,
    #[serde(default)]
    detect: Detect,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Detect {
    #[serde(default)]
    usb_product: Vec<String>,
    #[serde(default)]
    recovery_usb: Vec<String>,
}

/// `vvvv:pppp` (hex) as a USB vendor and product id.
fn usb_id(text: &str) -> Option<(u16, u16)> {
    let (v, p) = text.split_once(':')?;
    let hex = |t: &str| {
        (t.len() == 4)
            .then(|| u16::from_str_radix(t, 16).ok())
            .flatten()
    };
    Some((hex(v)?, hex(p)?))
}

/// One supported key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyProfile {
    /// The folder's name (`smartbox`).
    pub id: String,
    /// What people call it.
    pub name: String,
    /// How to put it in recovery (FEL) mode, in plain words.
    pub fel: String,
    /// The chip name xfel reports in FEL mode (`V851/V853`).
    pub chip: String,
    /// Flash size in MiB.
    pub flash_mib: u64,
    /// USB product names it shows while it runs.
    pub usb_products: Vec<String>,
    /// The USB ids its chip shows in recovery mode (the boot ROM's, profile data like the
    /// names above): only to tell the user what this computer lacks when xfel cannot open it.
    pub recovery_usb: Vec<(u16, u16)>,
    /// Its profile folder.
    pub dir: PathBuf,
    /// Its payload folder (`recipe.toml` and the files it puts).
    pub payload: PathBuf,
}

impl KeyProfile {
    /// The payload's recipe.
    pub fn recipe(&self) -> PathBuf {
        self.payload.join("recipe.toml")
    }

    /// Whether the payload is there to build an image from.
    pub fn payload_ready(&self) -> bool {
        std::fs::File::open(self.recipe()).is_ok()
    }

    /// Whether a chip xfel reports as `chip_name` with `flash_size` bytes is this key's.
    pub fn matches_chip(&self, chip_name: &str, flash_size: u64) -> bool {
        chip_name.eq_ignore_ascii_case(&self.chip) && flash_size == self.flash_mib * 1024 * 1024
    }
}

/// Why profiles could not be read.
#[derive(Debug, thiserror::Error)]
pub enum ProfileError {
    #[error("reading {0}: {1}")]
    Io(PathBuf, std::io::Error),
    #[error("{0}: {1}")]
    Toml(PathBuf, toml::de::Error),
}

/// The payload folder for profile `id` under `root`: `root/<id>/`, or `root/<id>/release/` as
/// `contrib/key/build.sh` stages it in `local/key/`.
fn payload_dir(root: &Path, id: &str) -> PathBuf {
    let flat = root.join(id);
    let staged = flat.join("release");
    if std::fs::File::open(staged.join("recipe.toml")).is_ok() {
        staged
    } else {
        flat
    }
}

/// Every supported key under `profiles_root`, sorted by name; payloads under `payload_root`.
///
/// # Errors
/// [`ProfileError`] when the folder or a `key.toml` cannot be read.
pub fn load_profiles(
    profiles_root: &Path,
    payload_root: &Path,
) -> Result<Vec<KeyProfile>, ProfileError> {
    let entries =
        std::fs::read_dir(profiles_root).map_err(|e| ProfileError::Io(profiles_root.into(), e))?;
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let dir = entry.path();
        let file = dir.join("key.toml");
        // Open, never stat: a folder without key.toml is not a supported key.
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        let k: KeyToml = toml::from_str(&text).map_err(|e| ProfileError::Toml(file.clone(), e))?;
        let id = entry.file_name().to_string_lossy().into_owned();
        let mut recovery_usb = Vec::new();
        for text in &k.detect.recovery_usb {
            let parsed = usb_id(text).ok_or_else(|| {
                ProfileError::Toml(
                    file.clone(),
                    serde::de::Error::custom(format!(
                        "recovery_usb `{text}` is not a USB id like 1f3a:efe8"
                    )),
                )
            })?;
            recovery_usb.push(parsed);
        }
        out.push(KeyProfile {
            payload: payload_dir(payload_root, &id),
            id,
            name: k.name,
            fel: k.fel,
            chip: k.chip,
            flash_mib: k.flash_mib,
            usb_products: k.detect.usb_product,
            recovery_usb,
            dir,
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}
