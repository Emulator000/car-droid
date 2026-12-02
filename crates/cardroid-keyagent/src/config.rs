//! Agent configuration, loaded from TOML with safe defaults.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::sync::AvSyncConfig;

/// Which screen corner the mirror gesture uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Corner {
    /// Top-left corner.
    TopLeft,
    /// Top-right corner.
    TopRight,
    /// Bottom-left corner.
    BottomLeft,
    /// Bottom-right corner.
    BottomRight,
}

/// The touch gesture that switches between Android Auto and the mirror.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GestureConfig {
    /// Corner where the long press is recognised.
    pub corner: Corner,
    /// Side of the square corner area, as a fraction of the touch screen's shorter
    /// dimension.
    pub corner_fraction: f32,
    /// How long the corner must be held to toggle mirroring, in milliseconds.
    pub hold_ms: u32,
    /// How long the car's Home key must be held to leave mirror (or the paused screen),
    /// in milliseconds.
    pub home_hold_ms: u32,
}

impl Default for GestureConfig {
    fn default() -> Self {
        GestureConfig {
            corner: Corner::TopLeft,
            corner_fraction: 0.08,
            hold_ms: 1500,
            home_hold_ms: 1000,
        }
    }
}

/// Key agent settings. Every field has a default, so a partial file is valid.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AgentConfig {
    /// Name the agent presents to the phone.
    pub phone_name: String,
    /// Passenger mode: show mirror video even when the car reports driving.
    /// Off by default; normal Android Auto always gets the car's real status.
    pub video_while_driving: bool,
    /// TCP port of the side channel with the companion app (the default of
    /// `cardroid-key-agent --side`).
    pub side_port: u16,
    /// Unacknowledged video frames allowed in flight.
    pub video_window: u32,
    /// Unacknowledged audio frames allowed in flight.
    pub audio_window: u32,
    /// Upper bound for the mirror video bitrate, in kbit/s.
    pub max_bitrate_kbps: u32,
    /// The largest video asked of the car, in lines (the shorter side: 720 is 1280x720).
    /// Among the configurations the car accepts the agent takes the largest within this,
    /// or the smallest when all are larger. Every frame crosses the key decrypted and
    /// encrypted again, so fewer lines leave the key more time; a car that accepts only one
    /// configuration gets that one.
    pub max_video_lines: u32,
    /// Mirror gesture settings.
    pub gesture: GestureConfig,
    /// How the companion's picture is held to the phone's sound in mirror mode.
    pub av_sync: AvSyncConfig,
    /// Give the pairing token to a companion that asks for it (`PairRequest`). On for a key,
    /// whose side channel only its own Wi-Fi reaches; off by default, since a desk agent
    /// listens on a home network, where the QR code from `cardroid-key pairing-qr` pairs instead.
    pub auto_pair: bool,
    /// While a phone is connected, the car sees only the phone's stream and the companion's
    /// (one encoder, the same H.264 settings): never the key's own screens (home, starting,
    /// paused, waiting), whose other settings make the car's decoder start over at every
    /// switch. Without the paused screen, driving ends the mirror for Android Auto. Off by
    /// default; some radios drop Android Auto seconds after such switches.
    pub phone_stream_only: bool,
    /// The car talks to the phone's own session: every message crosses unchanged and the key
    /// says nothing of its own to the car; full screen replaces only the video data. On a key;
    /// off by default, where the agent runs its own session with the car (desk tools, the key's
    /// screens).
    pub relay: bool,
}

impl Default for AgentConfig {
    fn default() -> Self {
        AgentConfig {
            phone_name: "cardroid-key".to_owned(),
            video_while_driving: false,
            side_port: 5289,
            video_window: 4,
            audio_window: 10,
            max_bitrate_kbps: 8000,
            max_video_lines: 720,
            gesture: GestureConfig::default(),
            av_sync: AvSyncConfig::default(),
            auto_pair: false,
            phone_stream_only: false,
            relay: false,
        }
    }
}

/// Errors loading the agent configuration.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// The TOML is malformed or has invalid values.
    #[error("invalid agent config: {0}")]
    Toml(#[from] toml::de::Error),
    /// The file could not be read.
    #[error("cannot read agent config {path}")]
    Io {
        /// Path that failed.
        path: String,
        /// Underlying error.
        source: std::io::Error,
    },
}

impl AgentConfig {
    /// Parses a configuration from TOML.
    ///
    /// # Errors
    /// [`ConfigError::Toml`] for malformed input or unknown keys.
    pub fn from_toml_str(s: &str) -> Result<AgentConfig, ConfigError> {
        Ok(toml::from_str(s)?)
    }

    /// Loads a configuration from a TOML file.
    ///
    /// # Errors
    /// [`ConfigError::Io`] if the file cannot be read, [`ConfigError::Toml`] if it is invalid.
    pub fn load(path: &Path) -> Result<AgentConfig, ConfigError> {
        let text = std::fs::read_to_string(path).map_err(|source| ConfigError::Io {
            path: path.display().to_string(),
            source,
        })?;
        Self::from_toml_str(&text)
    }
}
