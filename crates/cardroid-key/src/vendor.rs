//! A key profile's `vendor.toml`: where the vendor publishes its update packages, which vendor
//! version the profile's recipes were checked against, and which partition each part of a
//! package is written to.
//!
//! ```toml
//! version_url = "https://vendor.example/2809/version.json"
//! tested_version = "25092511.2809.2"
//! [parts]
//! kernel = "boot"
//! customer = "customer"
//! ```

use std::collections::BTreeMap;
use std::path::{Component, Path};

use serde::Deserialize;

use crate::error::ImageError;

/// A parsed `vendor.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VendorProfile {
    /// The vendor's description of its latest package.
    pub version_url: String,
    /// The vendor version the profile's recipes were checked against.
    pub tested_version: String,
    /// Package part (a file name in the package) to the partition it is written to.
    pub parts: BTreeMap<String, String>,
}

fn bad(reason: String) -> ImageError {
    ImageError::BadRecipe(format!("vendor profile: {reason}"))
}

impl VendorProfile {
    /// Parses and checks a profile: at least one part, each a plain file name.
    ///
    /// # Errors
    /// [`ImageError::BadRecipe`].
    pub fn parse(text: &str) -> Result<Self, ImageError> {
        let profile: Self = toml::from_str(text).map_err(|e| bad(e.to_string()))?;
        if profile.parts.is_empty() {
            return Err(bad("no [parts]".into()));
        }
        for part in profile.parts.keys() {
            let mut components = Path::new(part).components();
            let plain = matches!(components.next(), Some(Component::Normal(_)))
                && components.next().is_none();
            if !plain {
                return Err(bad(format!("part `{part}` is not a plain file name")));
            }
        }
        Ok(profile)
    }

    /// Reads and parses a profile file.
    ///
    /// # Errors
    /// [`ImageError::Io`] or [`ImageError::BadRecipe`].
    pub fn load(path: &Path) -> Result<Self, ImageError> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| ImageError::io(format!("reading {}", path.display()), e))?;
        Self::parse(&text)
    }

    /// The parts of a package unpacked into `dir` (see [`crate::unpack_ota`]), each with the
    /// partition it goes to, in the order of the part names.
    ///
    /// # Errors
    /// [`ImageError::BadOta`] naming a part the package lacks.
    pub fn parts_in(&self, dir: &Path) -> Result<Vec<(String, Vec<u8>)>, ImageError> {
        self.parts
            .iter()
            .map(|(part, partition)| {
                let bytes = std::fs::read(dir.join(part))
                    .map_err(|_| ImageError::BadOta(format!("the package has no `{part}`")))?;
                Ok((partition.clone(), bytes))
            })
            .collect()
    }
}
