//! Device profiles: per-device quirks, matched by USB strings.

use serde::{Deserialize, Serialize};

use crate::candidate::DeviceSummary;

/// Timing quirks. Defaults follow what cars do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Quirks {
    /// Wait before sending the version request, in milliseconds.
    pub settle_before_version_ms: u64,
    /// Give up without a version response after this many milliseconds.
    pub version_timeout_ms: u64,
    /// Wait before probing the device again after a session ends, in milliseconds.
    pub reprobe_backoff_ms: u64,
}

impl Default for Quirks {
    fn default() -> Self {
        Quirks {
            settle_before_version_ms: 0,
            version_timeout_ms: 10_000,
            reprobe_backoff_ms: 1_000,
        }
    }
}

/// Which devices a profile applies to. Unset fields match anything.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Matcher {
    /// Manufacturer string, exact.
    pub manufacturer: Option<String>,
    /// Product string, exact.
    pub product: Option<String>,
}

impl Matcher {
    fn matches(&self, d: &DeviceSummary) -> bool {
        let field = |want: &Option<String>, have: &Option<String>| {
            want.as_ref()
                .is_none_or(|w| have.as_deref() == Some(w.as_str()))
        };
        (self.manufacturer.is_some() || self.product.is_some())
            && field(&self.manufacturer, &d.manufacturer)
            && field(&self.product, &d.product)
    }
}

/// A device profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceProfile {
    /// Profile name.
    pub name: String,
    /// Which devices it applies to.
    #[serde(default)]
    pub matcher: Matcher,
    /// Timing quirks.
    #[serde(default)]
    pub quirks: Quirks,
    /// Free-form notes (observations, sources).
    #[serde(default)]
    pub notes: String,
}

impl DeviceProfile {
    /// The profile used when nothing matches.
    pub fn default_profile() -> DeviceProfile {
        DeviceProfile {
            name: "default".into(),
            matcher: Matcher::default(),
            quirks: Quirks::default(),
            notes: String::new(),
        }
    }
}

const BUILTINS: &[&str] = &[include_str!("../../../profiles/devices/smartbox.toml")];

/// The built-in device profiles.
pub fn builtin_device_profiles() -> Vec<DeviceProfile> {
    BUILTINS
        .iter()
        .map(|s| toml::from_str(s).expect("built-in device profiles are valid"))
        .collect()
}

/// The first profile matching `d`, or the default profile.
pub fn profile_for(d: &DeviceSummary, profiles: &[DeviceProfile]) -> DeviceProfile {
    profiles
        .iter()
        .find(|p| p.matcher.matches(d))
        .cloned()
        .unwrap_or_else(DeviceProfile::default_profile)
}
