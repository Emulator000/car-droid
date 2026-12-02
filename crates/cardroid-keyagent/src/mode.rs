//! What the car's screen is currently showing.

/// The agent's display mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Plain Android Auto, relayed untouched.
    Normal,
    /// The car's screen shows a mirror of the phone's apps.
    Mirror,
    /// Mirroring was active but is paused because the car is driving.
    PausedDriving,
}
