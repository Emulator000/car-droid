//! cardroid-key-agent: everything except `main`.

// Vendor mode (the agent on a key, behind the vendor service) exists only where a key runs:
// Linux. Windows and macOS builds are desk mode only.
#[cfg(target_os = "linux")]
pub mod accessory;
pub mod blackbox;
pub mod cli;
pub mod defaults;
pub mod measure;
pub mod run;
pub mod token;
pub mod usb_phone;
#[cfg(target_os = "linux")]
pub mod vendor;
pub mod vendor_cert;
pub mod vitals;
