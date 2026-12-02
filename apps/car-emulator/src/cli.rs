//! Command line.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use clap::Parser;

/// cardroid-car: a desktop Android Auto head unit.
#[derive(Debug, Clone, Parser)]
#[command(name = "cardroid-car", version, about)]
pub struct Args {
    /// Car profile: a built-in name (generic-1280x720, compact-800x480, fhd-1920x1080,
    /// aftermarket-800x480) or a TOML file.
    #[arg(long)]
    pub car: Option<String>,
    /// Connect to this device without asking: bus/port path (3-5), serial:XYZ or vid:pid (04e8:6860).
    #[arg(long)]
    pub device: Option<String>,
    /// Connect to a head-unit-facing TCP endpoint (the key agent in desk mode) instead of
    /// USB; reconnects every 2 seconds. No USB scanning or consent UI.
    #[arg(long, value_name = "HOST:PORT", conflicts_with = "device")]
    pub tcp: Option<String>,
    /// Directory with hu_cert.pem and hu_key.pem [default: $XDG_CONFIG_HOME/cardroid/certs].
    #[arg(long)]
    pub certs: Option<PathBuf>,
    /// Log every protocol message (target cardroid::wire).
    #[arg(long)]
    pub trace: bool,
    /// Save video and a message log; without a value: captures/<YYYYmmdd-HHMMSS>.
    #[arg(long, num_args = 0..=1)]
    pub capture: Option<Option<PathBuf>>,
    /// Read car touches, keys and states from this named pipe (`mkfifo`), one per line:
    /// `tap X Y`, `down|move|up X Y`, `key CODE`, `drive on|off`, `night on|off`, `camera on|off`.
    #[arg(long)]
    pub control: Option<PathBuf>,
    /// Read the key no faster than this many kilobits per second, as a car radio's USB port
    /// may (a full-speed port carries about 8000); without it the PC reads at its own speed.
    #[arg(long, value_name = "KBPS")]
    pub link_kbps: Option<u32>,
    /// Wait this long after opening the key's link before starting Android Auto's handshake, as
    /// a slow radio does: the phone then reaches the key before the car.
    #[arg(long, value_name = "MS")]
    pub handshake_delay_ms: Option<u64>,
    /// Drop the session at the first USB transfer from the device that is not one whole Android
    /// Auto frame, as a strict car radio does (every transfer is checked and reported anyway).
    #[arg(long)]
    pub strict_usb: bool,
}

impl Args {
    /// Where TLS material is read from.
    pub fn certs_dir(&self) -> PathBuf {
        self.certs
            .clone()
            .unwrap_or_else(|| cardroid_usb::known::config_dir().join("certs"))
    }

    /// Capture directory, if capturing.
    pub fn capture_dir(&self) -> Option<PathBuf> {
        match self.capture.as_ref()? {
            Some(dir) => Some(dir.clone()),
            None => Some(PathBuf::from(format!(
                "captures/{}",
                timestamp(SystemTime::now())
            ))),
        }
    }
}

/// `YYYYmmdd-HHMMSS` in UTC.
fn timestamp(t: SystemTime) -> String {
    let secs = t
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (days, rem) = (secs / 86_400, secs % 86_400);
    // Civil-from-days (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}{month:02}{day:02}-{:02}{:02}{:02}",
        rem / 3600,
        (rem / 60) % 60,
        rem % 60
    )
}
