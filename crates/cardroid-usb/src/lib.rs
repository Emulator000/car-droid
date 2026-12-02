//! USB side of the car emulator: find candidates, switch them to Android accessory mode
//! and expose the bulk endpoints as an async byte stream.

pub mod aoa;
pub mod audit;
pub mod candidate;
pub mod choose;
mod error;
pub mod known;
pub mod profile;
pub mod selector;
pub mod transport;

pub use error::UsbError;

/// Candidate devices currently plugged in.
pub async fn list_candidates() -> Vec<candidate::DeviceSummary> {
    match nusb::list_devices().await {
        Ok(list) => list
            .map(|i| candidate::DeviceSummary::from_info(&i))
            .filter(candidate::is_candidate)
            .collect(),
        Err(e) => {
            tracing::warn!(error = %e, "cannot list USB devices");
            Vec::new()
        }
    }
}
