//! Android Open Accessory: probe, identify, start, wait.

use std::time::Duration;

use nusb::transfer::{ControlIn, ControlOut, ControlType, Recipient};

use crate::candidate::{DeviceSummary, is_accessory};
use crate::error::UsbError;

const GET_PROTOCOL: u8 = 51;
const SEND_STRING: u8 = 52;
const START: u8 = 53;
const TIMEOUT: Duration = Duration::from_secs(1);

/// The six identity strings a car sends before `START`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(missing_docs)]
pub struct AoaIdentity {
    pub manufacturer: String,
    pub model: String,
    pub description: String,
    pub version: String,
    pub uri: String,
    pub serial: String,
}

impl Default for AoaIdentity {
    fn default() -> Self {
        AoaIdentity {
            manufacturer: "Android".into(),
            model: "Android Auto".into(),
            description: "Android Auto".into(),
            version: "2.0.1".into(),
            uri: "https://github.com/Emulator000/car-droid".into(),
            serial: "HU-AAAAAA001".into(),
        }
    }
}

/// UTF-8 bytes plus the trailing NUL the AOA spec expects.
pub fn encode_aoa_string(s: &str) -> Vec<u8> {
    let mut v = s.as_bytes().to_vec();
    v.push(0);
    v
}

/// What sends control requests to the whole device. Linux and macOS send them on the device;
/// WinUSB only through an interface it serves (`Recipient::Device` still reaches the device),
/// so on Windows the first interface that WinUSB lets us claim carries them.
struct DeviceControl {
    #[cfg(not(windows))]
    dev: nusb::Device,
    #[cfg(windows)]
    intf: nusb::Interface,
}

impl DeviceControl {
    #[cfg(not(windows))]
    async fn open(info: &nusb::DeviceInfo) -> Result<Self, UsbError> {
        Ok(Self {
            dev: info.open().await?,
        })
    }

    #[cfg(windows)]
    async fn open(info: &nusb::DeviceInfo) -> Result<Self, UsbError> {
        const WHAT: &str = "phone or key";
        let dev = info.open().await.map_err(|e| UsbError::claim(e, WHAT))?;
        let mut numbers: Vec<u8> = info.interfaces().map(|i| i.interface_number()).collect();
        numbers.dedup();
        for n in numbers {
            if let Ok(intf) = dev.claim_interface(n).await {
                return Ok(Self { intf });
            }
        }
        Err(UsbError::NeedsWinUsb { what: WHAT })
    }

    async fn control_in(
        &self,
        data: ControlIn,
        timeout: Duration,
    ) -> Result<Vec<u8>, nusb::transfer::TransferError> {
        #[cfg(not(windows))]
        return self.dev.control_in(data, timeout).await;
        #[cfg(windows)]
        return self.intf.control_in(data, timeout).await;
    }

    async fn control_out(
        &self,
        data: ControlOut<'_>,
        timeout: Duration,
    ) -> Result<(), nusb::transfer::TransferError> {
        #[cfg(not(windows))]
        return self.dev.control_out(data, timeout).await;
        #[cfg(windows)]
        return self.intf.control_out(data, timeout).await;
    }
}

/// Asks the device for its AOA protocol version (0 = not supported).
///
/// # Errors
/// [`UsbError`] when the device cannot be opened or the request fails.
pub async fn probe_aoa(info: &nusb::DeviceInfo) -> Result<u16, UsbError> {
    let dev = DeviceControl::open(info).await?;
    let data = dev
        .control_in(
            ControlIn {
                control_type: ControlType::Vendor,
                recipient: Recipient::Device,
                request: GET_PROTOCOL,
                value: 0,
                index: 0,
                length: 2,
            },
            TIMEOUT,
        )
        .await
        .map_err(|e| UsbError::Transfer(format!("GET_PROTOCOL: {e}")))?;
    Ok(match data.as_slice() {
        [lo, hi, ..] => u16::from_le_bytes([*lo, *hi]),
        _ => 0,
    })
}

/// Sends the identity strings and `START`. The device then re-enumerates.
///
/// # Errors
/// [`UsbError`] when a request fails.
pub async fn switch_to_accessory(
    info: &nusb::DeviceInfo,
    id: &AoaIdentity,
) -> Result<(), UsbError> {
    let dev = DeviceControl::open(info).await?;
    let strings = [
        &id.manufacturer,
        &id.model,
        &id.description,
        &id.version,
        &id.uri,
        &id.serial,
    ];
    for (index, s) in strings.into_iter().enumerate() {
        let data = encode_aoa_string(s);
        dev.control_out(
            ControlOut {
                control_type: ControlType::Vendor,
                recipient: Recipient::Device,
                request: SEND_STRING,
                value: 0,
                index: index as u16,
                data: &data,
            },
            TIMEOUT,
        )
        .await
        .map_err(|e| UsbError::Transfer(format!("SEND_STRING {index}: {e}")))?;
    }
    dev.control_out(
        ControlOut {
            control_type: ControlType::Vendor,
            recipient: Recipient::Device,
            request: START,
            value: 0,
            index: 0,
            data: &[],
        },
        TIMEOUT,
    )
    .await
    .map_err(|e| UsbError::Transfer(format!("START: {e}")))?;
    Ok(())
}

/// Waits for an accessory-mode device on the same path as `near`.
///
/// # Errors
/// [`UsbError::Timeout`] when none shows up in time.
pub async fn wait_for_accessory(
    near: &DeviceSummary,
    timeout: Duration,
) -> Result<nusb::DeviceInfo, UsbError> {
    let deadline = tokio::time::Instant::now() + timeout;
    let path = near.path();
    loop {
        if let Ok(list) = nusb::list_devices().await {
            for info in list {
                if is_accessory(info.vendor_id(), info.product_id())
                    && DeviceSummary::from_info(&info).path() == path
                {
                    return Ok(info);
                }
            }
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(UsbError::Timeout);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}
