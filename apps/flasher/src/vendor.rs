// SPDX-License-Identifier: GPL-3.0-or-later
//! The vendor's own update package, fetched on the user's machine from the vendor's server
//! (the profile's `vendor.toml`), never redistributed: the flasher writes its parts into the new
//! image before the recipe, as `cardroid-key image --vendor-update` does, so the recipe always
//! finds the vendor version it was written for and a key that already runs Car Droid is rebuilt
//! from the vendor's fresh partitions, not patched twice. Mirrors
//! `contrib/key/fetch-vendor-update.sh`.

use std::path::{Path, PathBuf};

use cardroid_key::unpack_ota;
use cardroid_key::vendor::VendorProfile;

use crate::profiles::KeyProfile;
use crate::wizard::WizardError;

/// The vendor's description of its package is small; the package is a few tens of MiB.
const JSON_LIMIT: u64 = 1 << 20;
const PACKAGE_LIMIT: u64 = 256 << 20;

/// How the flasher reads a URL (a fake in tests).
pub trait Http {
    /// The body of `url`, at most `limit` bytes.
    fn get(&self, url: &str, limit: u64) -> Result<Vec<u8>, String>;
}

/// The real network.
pub struct Ureq;

impl Http for Ureq {
    fn get(&self, url: &str, limit: u64) -> Result<Vec<u8>, String> {
        let mut response = ureq::get(url).call().map_err(|e| e.to_string())?;
        response
            .body_mut()
            .with_config()
            .limit(limit)
            .read_to_vec()
            .map_err(|e| e.to_string())
    }
}

/// A vendor package kept on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VendorUpdate {
    /// The vendor's version (`appver`).
    pub version: String,
    /// Whether the profile's recipe was checked against this version.
    pub tested: bool,
    /// The package (`update.img`).
    pub package: PathBuf,
}

/// The first string value of `"field"` in a JSON text: the vendor's own entry comes before any
/// test entries, as the fetch script reads it.
fn first_string(json: &str, field: &str) -> Option<String> {
    let at = json.find(&format!("\"{field}\""))? + field.len() + 2;
    let rest = json[at..]
        .trim_start()
        .strip_prefix(':')?
        .trim_start()
        .strip_prefix('"')?;
    Some(rest[..rest.find('"')?].to_owned())
}

/// `scheme://host` of a URL.
fn server(url: &str) -> Option<&str> {
    let after = url.find("://")? + 3;
    let end = url[after..].find('/').map_or(url.len(), |i| after + i);
    Some(&url[..end])
}

fn bad(what: String) -> WizardError {
    WizardError::Vendor(what)
}

/// The vendor's latest package for `profile`, downloaded once into
/// `<firmware_root>/<profile>/<version>/update.img` and checked (MD5 and file sums) before it is
/// kept. `None` when the profile has no `vendor.toml`.
///
/// # Errors
/// [`WizardError::Vendor`] when the vendor's server cannot be read, describes no usable package,
/// points elsewhere, or the package does not check out.
pub fn fetch_update(
    profile: &KeyProfile,
    firmware_root: &Path,
    http: &dyn Http,
) -> Result<Option<VendorUpdate>, WizardError> {
    let toml = profile.dir.join("vendor.toml");
    if std::fs::File::open(&toml).is_err() {
        return Ok(None);
    }
    let vendor = VendorProfile::load(&toml)?;
    let json = http
        .get(&vendor.version_url, JSON_LIMIT)
        .map_err(|e| bad(format!("cannot read {}: {e}", vendor.version_url)))?;
    let json = String::from_utf8_lossy(&json);
    let version = first_string(&json, "appver").unwrap_or_default();
    if version.is_empty()
        || !version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
    {
        return Err(bad("the vendor's description has no usable version".into()));
    }
    let url = first_string(&json, "url").unwrap_or_default();
    if server(&url).is_none() || server(&url) != server(&vendor.version_url) {
        return Err(bad(format!(
            "the package ({url}) is not on the vendor's server"
        )));
    }
    let dir = firmware_root.join(&profile.id).join(&version);
    let package = dir.join("update.img");
    if std::fs::File::open(&package).is_err() {
        let bytes = http
            .get(&url, PACKAGE_LIMIT)
            .map_err(|e| bad(format!("cannot download {url}: {e}")))?;
        let check = firmware_root.join(&profile.id).join(".check");
        let _ = std::fs::remove_dir_all(&check);
        let checked = unpack_ota(&bytes, &check);
        let _ = std::fs::remove_dir_all(&check);
        checked.map_err(|e| bad(format!("the package does not check out: {e}")))?;
        let io = |e: std::io::Error| WizardError::Io(dir.display().to_string(), e);
        std::fs::create_dir_all(&dir).map_err(io)?;
        std::fs::write(&package, &bytes).map_err(io)?;
        std::fs::write(dir.join("version.json"), json.as_bytes()).map_err(io)?;
    }
    Ok(Some(VendorUpdate {
        tested: version == vendor.tested_version,
        version,
        package,
    }))
}

/// The partitions a package writes: its parts, named by the profile's `vendor.toml`.
pub(crate) fn parts(
    profile: &KeyProfile,
    package: &Path,
    work: &Path,
) -> Result<Vec<(String, Vec<u8>)>, WizardError> {
    let vendor = VendorProfile::load(&profile.dir.join("vendor.toml"))?;
    let bytes =
        std::fs::read(package).map_err(|e| WizardError::Io(package.display().to_string(), e))?;
    let unpacked = work.join("vendor");
    unpack_ota(&bytes, &unpacked)?;
    Ok(vendor.parts_in(&unpacked)?)
}
