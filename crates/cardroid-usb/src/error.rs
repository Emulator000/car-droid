/// Errors from the USB layer.
#[derive(Debug, thiserror::Error)]
pub enum UsbError {
    /// nusb reported an error.
    #[error("USB error: {0}")]
    Nusb(#[from] nusb::Error),
    /// A control or bulk transfer failed.
    #[error("USB transfer failed: {0}")]
    Transfer(String),
    /// The device did not come back in accessory mode.
    #[error("device is not in accessory mode")]
    NotAccessory,
    /// Waiting for the device timed out.
    #[error("timed out waiting for the device")]
    Timeout,
    /// A `--device` selector could not be parsed.
    #[error(
        "invalid device selector `{0}` (use a path like 3-5, serial:XYZ or vid:pid like 04e8:6860)"
    )]
    BadSelector(String),
    /// The accessory interface has no bulk endpoint pair.
    #[error("accessory interface has no bulk IN/OUT endpoints")]
    NoBulkEndpoints,
    /// Windows: no interface of the device is served by the WinUSB driver, so nothing can talk
    /// to it (`what` names the device's mode).
    #[error(
        "Windows has no WinUSB driver for this device ({what}): install WinUSB for it once with \
         Zadig (https://zadig.akeo.ie: Options > List All Devices, pick the device, WinUSB, \
         Install Driver), then plug it in again. See docs/development.md."
    )]
    NeedsWinUsb {
        /// The device's mode, as the user sees it (`"phone or key"`, `"accessory mode"`).
        what: &'static str,
    },
}

impl UsbError {
    /// Maps an error opening a device or claiming an interface: on Windows, a driver other than
    /// WinUSB says what to install instead of the raw OS error.
    #[cfg_attr(not(windows), allow(unused_variables))]
    pub(crate) fn claim(e: nusb::Error, what: &'static str) -> Self {
        #[cfg(windows)]
        if matches!(
            e.kind(),
            nusb::ErrorKind::Unsupported | nusb::ErrorKind::NotFound
        ) {
            return Self::NeedsWinUsb { what };
        }
        Self::Nusb(e)
    }
}
