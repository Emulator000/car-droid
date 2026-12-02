//! Which device to connect to, honouring consent.

use crate::candidate::DeviceSummary;
use crate::known::KnownDevices;
use crate::selector::DeviceSelector;

/// The decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    /// Connect to this device now.
    Connect(DeviceSummary),
    /// Show these devices and let the user pick.
    AskUser(Vec<DeviceSummary>),
    /// Nothing to do.
    Nothing,
}

/// A `--device` selector wins; otherwise the first remembered candidate; otherwise ask.
/// Unknown devices are never connected without the user's choice.
pub fn choose(
    candidates: &[DeviceSummary],
    selector: Option<&DeviceSelector>,
    known: &KnownDevices,
) -> Choice {
    if candidates.is_empty() {
        return Choice::Nothing;
    }
    if let Some(sel) = selector {
        return match candidates.iter().find(|d| sel.matches(d)) {
            Some(d) => Choice::Connect(d.clone()),
            None => Choice::AskUser(candidates.to_vec()),
        };
    }
    if let Some(d) = candidates
        .iter()
        .find(|d| known.is_known(&d.identity_key()))
    {
        return Choice::Connect(d.clone());
    }
    Choice::AskUser(candidates.to_vec())
}

/// [`choose`], but devices in `excluded` (identity keys) are never connected automatically,
/// not even through a selector: they are only offered to the user. Used after the user ended
/// a session, until they pick the device again.
pub fn choose_excluding(
    candidates: &[DeviceSummary],
    selector: Option<&DeviceSelector>,
    known: &KnownDevices,
    excluded: &[String],
) -> Choice {
    let allowed: Vec<DeviceSummary> = candidates
        .iter()
        .filter(|d| !excluded.contains(&d.identity_key()))
        .cloned()
        .collect();
    match choose(&allowed, selector, known) {
        Choice::Connect(d) => Choice::Connect(d),
        _ if candidates.is_empty() => Choice::Nothing,
        _ => Choice::AskUser(candidates.to_vec()),
    }
}
