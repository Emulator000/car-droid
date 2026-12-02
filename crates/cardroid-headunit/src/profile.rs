//! Car profiles: what the emulated car tells the phone about itself.

use std::path::Path;

use serde::{Deserialize, Serialize};

/// A car as the phone will see it. Loaded from TOML (see `profiles/cars/`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CarProfile {
    /// Profile name.
    pub name: String,
    /// Identity strings reported in service discovery.
    pub identity: Identity,
    /// Steering wheel side.
    pub driver_position: DriverSide,
    /// The main display.
    pub display: Display,
    /// Touchscreen and hardware keys.
    pub input: Input,
    /// Which audio channels exist.
    pub audio: Audio,
    /// Media flow control.
    pub flow: Flow,
    /// Sensor behaviour.
    pub sensors: Sensors,
}

/// Identity strings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(missing_docs)]
pub struct Identity {
    pub make: String,
    pub model: String,
    pub year: String,
    pub vehicle_id: String,
    pub head_unit_make: String,
    pub head_unit_model: String,
    pub sw_build: String,
    pub sw_version: String,
    pub display_name: String,
}

/// Steering wheel side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DriverSide {
    /// Left-hand drive.
    Left,
    /// Right-hand drive.
    Right,
}

/// Video resolutions Android Auto can negotiate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum Resolution {
    /// 800×480.
    R800x480,
    /// 1280×720.
    R1280x720,
    /// 1920×1080.
    R1920x1080,
    /// 2560×1440.
    R2560x1440,
}

impl Resolution {
    /// Width and height in pixels.
    pub fn size(self) -> (u32, u32) {
        match self {
            Resolution::R800x480 => (800, 480),
            Resolution::R1280x720 => (1280, 720),
            Resolution::R1920x1080 => (1920, 1080),
            Resolution::R2560x1440 => (2560, 1440),
        }
    }
}

impl TryFrom<String> for Resolution {
    type Error = String;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        match s.as_str() {
            "800x480" => Ok(Resolution::R800x480),
            "1280x720" => Ok(Resolution::R1280x720),
            "1920x1080" => Ok(Resolution::R1920x1080),
            "2560x1440" => Ok(Resolution::R2560x1440),
            other => Err(format!(
                "unsupported resolution `{other}` (expected 800x480, 1280x720, 1920x1080 or 2560x1440)"
            )),
        }
    }
}

impl From<Resolution> for String {
    fn from(r: Resolution) -> String {
        let (w, h) = r.size();
        format!("{w}x{h}")
    }
}

/// The main display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Display {
    /// Video resolution: the screen's own, and the touchscreen's.
    pub resolution: Resolution,
    /// Further video resolutions the car offers after `resolution`, as many real cars do; the
    /// phone may start any of them and the video is scaled to the screen.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_resolutions: Vec<Resolution>,
    /// Frame rate, 30 or 60.
    pub fps: u8,
    /// Dots per inch.
    pub density: u32,
    /// Horizontal margin in pixels.
    pub width_margin: u32,
    /// Vertical margin in pixels.
    pub height_margin: u32,
}

impl Display {
    /// Every video resolution the car offers, in the order of its video configurations:
    /// `resolution` first.
    pub fn video_resolutions(&self) -> impl Iterator<Item = Resolution> + '_ {
        std::iter::once(self.resolution).chain(self.extra_resolutions.iter().copied())
    }

    /// The density offered with `r`: `density` scaled by the lines (the shorter side), so the
    /// phone lays out the same UI at every resolution.
    pub fn density_for(&self, r: Resolution) -> u32 {
        let lines = |r: Resolution| {
            let (w, h) = r.size();
            u64::from(w.min(h))
        };
        let scaled = (u64::from(self.density) * lines(r) + lines(self.resolution) / 2)
            / lines(self.resolution);
        u32::try_from(scaled).unwrap_or(u32::MAX)
    }
}

/// Touchscreen and keys.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    /// The display is a touchscreen.
    pub touchscreen: bool,
    /// Android keycodes the car can send.
    pub keycodes: Vec<u32>,
}

/// Which audio channels the car offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(missing_docs)]
pub struct Audio {
    pub media: bool,
    pub guidance: bool,
    pub system: bool,
    pub microphone: bool,
}

/// Media flow control.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Flow {
    /// Video frames the phone may send before an ACK.
    pub video_max_unacked: u32,
    /// Audio packets the phone may send before an ACK.
    pub audio_max_unacked: u32,
    /// Acknowledge a stream's codec configuration as well as its frames. Some head units
    /// acknowledge only the frames; `false` plays such a car.
    #[serde(default = "acks_codec_config")]
    pub ack_codec_config: bool,
}

fn acks_codec_config() -> bool {
    true
}

/// Sensor behaviour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sensors {
    /// Driving status bitmask reported while driving (parked is always 0).
    pub driving_restricted_status: i32,
}

/// Errors loading a car profile.
#[derive(Debug, thiserror::Error)]
pub enum ProfileError {
    /// The TOML is malformed or has invalid values.
    #[error("invalid car profile: {0}")]
    Toml(#[from] toml::de::Error),
    /// A value parsed but is not allowed.
    #[error("invalid car profile: {field}: {reason}")]
    Invalid {
        /// Field path.
        field: &'static str,
        /// What is wrong.
        reason: String,
    },
    /// The file could not be read.
    #[error("cannot read car profile {path}: {source}")]
    Io {
        /// File path.
        path: String,
        /// Underlying error.
        source: std::io::Error,
    },
}

const BUILTINS: &[(&str, &str)] = &[
    (
        "generic-1280x720",
        include_str!("../../../profiles/cars/generic-1280x720.toml"),
    ),
    (
        "compact-800x480",
        include_str!("../../../profiles/cars/compact-800x480.toml"),
    ),
    (
        "fhd-1920x1080",
        include_str!("../../../profiles/cars/fhd-1920x1080.toml"),
    ),
    (
        "aftermarket-800x480",
        include_str!("../../../profiles/cars/aftermarket-800x480.toml"),
    ),
];

impl CarProfile {
    /// Name of the default built-in profile.
    pub const DEFAULT: &'static str = "generic-1280x720";

    /// Names of the built-in profiles.
    pub fn builtin_names() -> impl Iterator<Item = &'static str> {
        BUILTINS.iter().map(|(n, _)| *n)
    }

    /// A built-in profile by name.
    pub fn builtin(name: &str) -> Option<CarProfile> {
        BUILTINS
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, src)| Self::from_toml_str(src).expect("built-in car profiles are valid"))
    }

    /// Parses a profile from TOML.
    ///
    /// # Errors
    /// [`ProfileError`] naming the offending field.
    pub fn from_toml_str(s: &str) -> Result<CarProfile, ProfileError> {
        let p: CarProfile = toml::from_str(s)?;
        if p.display.fps != 30 && p.display.fps != 60 {
            return Err(ProfileError::Invalid {
                field: "display.fps",
                reason: format!("{} (expected 30 or 60)", p.display.fps),
            });
        }
        if p.flow.video_max_unacked == 0 || p.flow.audio_max_unacked == 0 {
            return Err(ProfileError::Invalid {
                field: "flow",
                reason: "max_unacked values must be at least 1".into(),
            });
        }
        Ok(p)
    }

    /// Loads a profile from a TOML file.
    ///
    /// # Errors
    /// [`ProfileError::Io`] or a parse error.
    pub fn load(path: &Path) -> Result<CarProfile, ProfileError> {
        let s = std::fs::read_to_string(path).map_err(|source| ProfileError::Io {
            path: path.display().to_string(),
            source,
        })?;
        Self::from_toml_str(&s)
    }
}
