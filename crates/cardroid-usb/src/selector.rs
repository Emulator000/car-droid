//! `--device` selectors.

use crate::candidate::DeviceSummary;
use crate::error::UsbError;

/// How the user picked a device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceSelector {
    /// Topological path like `3-5` or `2-1.4`.
    Path(String),
    /// Serial number.
    Serial(String),
    /// Vendor and product id.
    VidPid(u16, u16),
}

impl DeviceSelector {
    /// Parses `3-5` / `2-1.4`, `serial:XYZ` or `04e8:6860`.
    ///
    /// # Errors
    /// [`UsbError::BadSelector`] for anything else.
    pub fn parse(s: &str) -> Result<Self, UsbError> {
        let bad = || UsbError::BadSelector(s.to_string());
        if let Some(serial) = s.strip_prefix("serial:") {
            return if serial.is_empty() {
                Err(bad())
            } else {
                Ok(Self::Serial(serial.into()))
            };
        }
        if let Some((v, p)) = s.split_once(':') {
            let vid = u16::from_str_radix(v, 16).map_err(|_| bad())?;
            let pid = u16::from_str_radix(p, 16).map_err(|_| bad())?;
            if v.len() != 4 || p.len() != 4 {
                return Err(bad());
            }
            return Ok(Self::VidPid(vid, pid));
        }
        if let Some((bus, ports)) = s.split_once('-') {
            let numeric = |x: &str| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit());
            if numeric(bus) && ports.split('.').all(numeric) {
                return Ok(Self::Path(s.into()));
            }
        }
        Err(bad())
    }

    /// True when `d` is the selected device.
    pub fn matches(&self, d: &DeviceSummary) -> bool {
        match self {
            Self::Path(p) => &d.path() == p,
            Self::Serial(s) => d.serial.as_deref() == Some(s.as_str()),
            Self::VidPid(v, p) => d.vid == *v && d.pid == *p,
        }
    }
}
