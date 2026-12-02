//! Mirror mode state machine: which screen the car shows, from side-channel
//! readiness, start/stop requests, car gestures and the driving policy.

use crate::gesture::Gesture;
use crate::mode::Mode;

/// An input to the [`MirrorController`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MirrorInput {
    /// The side channel to the companion app is up (`true`) or gone (`false`).
    SideReady(bool),
    /// The companion app asks to start mirroring.
    Start,
    /// The companion app asks to stop mirroring.
    Stop,
    /// A reserved gesture was performed on the car.
    Gesture(Gesture),
    /// The driving policy allows video (`true`) or not (`false`).
    Allowed(bool),
}

/// An action the agent must carry out after a transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MirrorOut {
    /// Switch the car's screen to the mirror.
    EnterMirror,
    /// Switch the car's screen back to Android Auto from the phone.
    LeaveMirror,
    /// Stop showing mirror video because the car is driving.
    Pause,
    /// Show mirror video again because the car is parked.
    Resume,
}

/// Tracks the display [`Mode`]. Pure: no I/O.
#[derive(Debug, Clone)]
pub struct MirrorController {
    mode: Mode,
    side_ready: bool,
    allowed: bool,
}

impl Default for MirrorController {
    fn default() -> Self {
        Self::new()
    }
}

impl MirrorController {
    /// A controller in `Normal` mode, side channel down, video not allowed.
    pub fn new() -> Self {
        MirrorController {
            mode: Mode::Normal,
            side_ready: false,
            allowed: false,
        }
    }

    /// The current mode.
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Feed one input; returns the actions to carry out, in order.
    pub fn on(&mut self, input: MirrorInput) -> Vec<MirrorOut> {
        match input {
            MirrorInput::SideReady(ready) => {
                self.side_ready = ready;
                if !ready {
                    return self.leave();
                }
                Vec::new()
            }
            MirrorInput::Allowed(allowed) => {
                self.allowed = allowed;
                match (self.mode, allowed) {
                    (Mode::Mirror, false) => {
                        self.mode = Mode::PausedDriving;
                        vec![MirrorOut::Pause]
                    }
                    (Mode::PausedDriving, true) => {
                        self.mode = Mode::Mirror;
                        vec![MirrorOut::Resume]
                    }
                    _ => Vec::new(),
                }
            }
            MirrorInput::Start | MirrorInput::Gesture(Gesture::CornerHold)
                if self.mode == Mode::Normal =>
            {
                self.enter()
            }
            MirrorInput::Stop | MirrorInput::Gesture(_) => self.leave(),
            MirrorInput::Start => Vec::new(),
        }
    }

    fn enter(&mut self) -> Vec<MirrorOut> {
        if !self.side_ready {
            return Vec::new();
        }
        if self.allowed {
            self.mode = Mode::Mirror;
            vec![MirrorOut::EnterMirror]
        } else {
            self.mode = Mode::PausedDriving;
            vec![MirrorOut::EnterMirror, MirrorOut::Pause]
        }
    }

    fn leave(&mut self) -> Vec<MirrorOut> {
        if self.mode == Mode::Normal {
            return Vec::new();
        }
        self.mode = Mode::Normal;
        vec![MirrorOut::LeaveMirror]
    }
}
