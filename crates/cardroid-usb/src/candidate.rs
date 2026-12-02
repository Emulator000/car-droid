//! Which USB devices may speak Android Auto. Decided by behaviour (interfaces), never by
//! a vendor/product list: wireless keys copy phone identities.

/// A plain-data snapshot of a USB device, testable without hardware.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceSummary {
    /// Bus number.
    pub bus: u8,
    /// Port chain from the root hub.
    pub ports: Vec<u8>,
    /// Vendor id.
    pub vid: u16,
    /// Product id.
    pub pid: u16,
    /// Manufacturer string.
    pub manufacturer: Option<String>,
    /// Product string.
    pub product: Option<String>,
    /// Serial number string.
    pub serial: Option<String>,
    /// `(class, subclass, protocol)` of every interface.
    pub interfaces: Vec<(u8, u8, u8)>,
}

impl DeviceSummary {
    /// Builds a summary from an enumerated device.
    pub fn from_info(info: &nusb::DeviceInfo) -> Self {
        DeviceSummary {
            bus: bus_number(info),
            ports: info.port_chain().to_vec(),
            vid: info.vendor_id(),
            pid: info.product_id(),
            manufacturer: info.manufacturer_string().map(str::to_owned),
            product: info.product_string().map(str::to_owned),
            serial: info.serial_number().map(str::to_owned),
            interfaces: info
                .interfaces()
                .map(|i| (i.class(), i.subclass(), i.protocol()))
                .collect(),
        }
    }

    /// Topological path, e.g. `"3-5"` or `"2-1.4"` (same format as sysfs).
    pub fn path(&self) -> String {
        let ports: Vec<String> = self.ports.iter().map(u8::to_string).collect();
        format!("{}-{}", self.bus, ports.join("."))
    }

    /// Stable identity used to remember a device: `"{manufacturer}|{product}|{serial}"`.
    pub fn identity_key(&self) -> String {
        format!(
            "{}|{}|{}",
            self.manufacturer.as_deref().unwrap_or(""),
            self.product.as_deref().unwrap_or(""),
            self.serial.as_deref().unwrap_or("")
        )
    }

    /// Short human-readable label for UIs and logs.
    pub fn label(&self) -> String {
        format!(
            "{} {} ({:04x}:{:04x} at {})",
            self.manufacturer.as_deref().unwrap_or("?"),
            self.product.as_deref().unwrap_or("?"),
            self.vid,
            self.pid,
            self.path()
        )
    }
}

/// The bus part of a device's path. Linux numbers its buses (as sysfs does); macOS names a bus
/// by the top byte of the IOKit location id (two hex digits); Windows by the host controller's
/// location path, which becomes a short stable number here (a hash, 1 to 255), so `--device`
/// paths stay `<bus>-<ports>` everywhere.
fn bus_number(info: &nusb::DeviceInfo) -> u8 {
    #[cfg(target_os = "linux")]
    return info.busnum();
    #[cfg(target_os = "macos")]
    return u8::from_str_radix(info.bus_id(), 16).unwrap_or(0);
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    return bus_hash(info.bus_id());
}

/// A stable number from 1 to 255 for a bus name (FNV-1a, folded).
#[cfg_attr(any(target_os = "linux", target_os = "macos"), allow(dead_code))]
fn bus_hash(name: &str) -> u8 {
    let mut h: u32 = 0x811c_9dc5;
    for b in name.bytes() {
        h = (h ^ u32::from(b)).wrapping_mul(0x0100_0193);
    }
    (h % 255) as u8 + 1
}

/// True for Android accessory-mode ids (`18d1:2d00`–`2d05`).
pub fn is_accessory(vid: u16, pid: u16) -> bool {
    vid == 0x18d1 && (0x2d00..=0x2d05).contains(&pid)
}

const MTP_PTP: (u8, u8, u8) = (0x06, 0x01, 0x01);
const ADB: (u8, u8, u8) = (0xff, 0x42, 0x01);

/// True when the device may be a phone or wireless key worth probing.
pub fn is_candidate(d: &DeviceSummary) -> bool {
    if is_accessory(d.vid, d.pid) {
        return true;
    }
    d.interfaces.iter().any(|&i| i == MTP_PTP || i == ADB)
}
