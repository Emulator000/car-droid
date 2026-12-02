//! Reserved car gestures: a finger held in a screen corner, and the Home key
//! held down. They let the driver leave mirror from the car alone. The agent
//! reserves them only when they can mean something (a companion is there, or
//! the car is not showing plain Android Auto); otherwise they pass through.
//!
//! The detector holds back the touches and Home presses that might become a
//! gesture. If they turn out to be ordinary, they are delivered late but
//! whole, with their original timestamps; if the gesture fires, they are
//! swallowed. Pure: time is passed in.

use std::time::Duration;

use cardroid_protocol::aap::{self, PointerAction};

use crate::config::{Corner, GestureConfig};

/// Android `KEYCODE_HOME`.
const KEYCODE_HOME: u32 = 3;

/// A reserved gesture performed on the car.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gesture {
    /// A finger held in the configured corner.
    CornerHold,
    /// The Home key held down.
    HomeHold,
}

#[derive(Debug)]
enum Hold {
    Idle,
    /// The first report is held back since `since`.
    Held {
        report: aap::InputReport,
        since: Duration,
    },
    /// The gesture fired: the rest of the press is swallowed.
    Swallowing,
}

/// Watches the car's input reports for the reserved gestures.
#[derive(Debug)]
pub struct GestureDetector {
    cfg: GestureConfig,
    size: Option<(u32, u32)>,
    /// Corner presses may become a gesture; otherwise they pass straight through.
    corner_reserved: bool,
    /// Home presses may become a gesture; otherwise they pass straight through.
    home_reserved: bool,
    touch: Hold,
    home: Hold,
}

impl GestureDetector {
    /// A detector with no touch size yet and neither the corner nor Home
    /// reserved: nothing is held back until
    /// [`set_corner_reserved`](Self::set_corner_reserved) (with
    /// [`set_touch_size`](Self::set_touch_size)) or
    /// [`set_home_reserved`](Self::set_home_reserved).
    pub fn new(cfg: GestureConfig) -> Self {
        GestureDetector {
            cfg,
            size: None,
            corner_reserved: false,
            home_reserved: false,
            touch: Hold::Idle,
            home: Hold::Idle,
        }
    }

    /// Set the touch coordinate space of the car.
    pub fn set_touch_size(&mut self, w: u32, h: u32) {
        self.size = Some((w, h));
    }

    /// Whether a finger held in the corner is a gesture. A press already held
    /// back when this turns off is delivered whole with the next report.
    pub fn set_corner_reserved(&mut self, reserved: bool) {
        self.corner_reserved = reserved;
    }

    /// Whether a held Home key is a gesture. A press already held back when
    /// this turns off is delivered late but whole on release.
    pub fn set_home_reserved(&mut self, reserved: bool) {
        self.home_reserved = reserved;
    }

    /// Process one report from the car. Returns the reports to deliver now
    /// and a gesture, if one fired.
    pub fn on_input(
        &mut self,
        report: aap::InputReport,
        now: Duration,
    ) -> (Vec<aap::InputReport>, Option<Gesture>) {
        if report.touch_event.is_some() {
            return self.on_touch(report, now);
        }
        if let Some(down) = home_key(&report)
            && (self.home_reserved || !matches!(self.home, Hold::Idle))
        {
            return self.on_home(report, down, now);
        }
        (vec![report], None)
    }

    /// Check the pending holds against the clock.
    pub fn on_tick(&mut self, now: Duration) -> Option<Gesture> {
        if self.corner_reserved && expired(&self.touch, now, self.hold(Gesture::CornerHold)) {
            self.touch = Hold::Swallowing;
            return Some(Gesture::CornerHold);
        }
        if self.home_reserved && expired(&self.home, now, self.hold(Gesture::HomeHold)) {
            self.home = Hold::Swallowing;
            return Some(Gesture::HomeHold);
        }
        None
    }

    fn hold(&self, gesture: Gesture) -> Duration {
        let ms = match gesture {
            Gesture::CornerHold => self.cfg.hold_ms,
            Gesture::HomeHold => self.cfg.home_hold_ms,
        };
        Duration::from_millis(u64::from(ms))
    }

    fn on_touch(
        &mut self,
        report: aap::InputReport,
        now: Duration,
    ) -> (Vec<aap::InputReport>, Option<Gesture>) {
        let action = touch_action(&report);
        match std::mem::replace(&mut self.touch, Hold::Idle) {
            // The corner stopped being reserved while a press was held back: it is an
            // ordinary touch.
            Hold::Held { report: down, .. } if !self.corner_reserved => (vec![down, report], None),
            Hold::Idle => {
                if self.corner_reserved
                    && action == Some(PointerAction::ActionDown)
                    && self.starts_in_corner(&report)
                {
                    self.touch = Hold::Held { report, since: now };
                    return (Vec::new(), None);
                }
                (vec![report], None)
            }
            Hold::Held {
                report: down,
                since,
            } => {
                if now.saturating_sub(since) >= self.hold(Gesture::CornerHold) {
                    self.touch = Hold::Swallowing;
                    return (Vec::new(), Some(Gesture::CornerHold));
                }
                match action {
                    Some(PointerAction::ActionMoved) if self.all_in_corner(&report) => {
                        self.touch = Hold::Held {
                            report: down,
                            since,
                        };
                        (Vec::new(), None)
                    }
                    Some(PointerAction::ActionUp) => (vec![down, report], None),
                    // Left the square, a second pointer, or anything odd:
                    // the touch is ordinary, deliver it and pass the rest.
                    _ => (vec![down, report], None),
                }
            }
            Hold::Swallowing => match action {
                Some(PointerAction::ActionUp) => (Vec::new(), None),
                // A new DOWN means the UP was lost: treat it as a new touch.
                Some(PointerAction::ActionDown) => self.on_touch(report, now),
                _ => {
                    self.touch = Hold::Swallowing;
                    (Vec::new(), None)
                }
            },
        }
    }

    fn on_home(
        &mut self,
        report: aap::InputReport,
        down: bool,
        now: Duration,
    ) -> (Vec<aap::InputReport>, Option<Gesture>) {
        match std::mem::replace(&mut self.home, Hold::Idle) {
            Hold::Idle => {
                if down {
                    self.home = Hold::Held { report, since: now };
                    return (Vec::new(), None);
                }
                (vec![report], None)
            }
            Hold::Held {
                report: held,
                since,
            } => {
                if self.home_reserved && now.saturating_sub(since) >= self.hold(Gesture::HomeHold) {
                    // The matching UP (if this is it) is swallowed.
                    self.home = if down { Hold::Swallowing } else { Hold::Idle };
                    return (Vec::new(), Some(Gesture::HomeHold));
                }
                if down {
                    // Key repeat while held.
                    self.home = Hold::Held {
                        report: held,
                        since,
                    };
                    (Vec::new(), None)
                } else {
                    (vec![held, report], None)
                }
            }
            Hold::Swallowing => {
                if down {
                    self.home = Hold::Swallowing;
                }
                (Vec::new(), None)
            }
        }
    }

    /// Side of the reserved square, in touch units.
    fn side(&self) -> Option<f64> {
        let (w, h) = self.size?;
        Some(f64::from(self.cfg.corner_fraction) * f64::from(w.min(h)))
    }

    fn in_corner(&self, x: u32, y: u32) -> bool {
        let (Some(side), Some((w, h))) = (self.side(), self.size) else {
            return false;
        };
        let (x, y) = (f64::from(x), f64::from(y));
        let x_ok = match self.cfg.corner {
            Corner::TopLeft | Corner::BottomLeft => x < side,
            Corner::TopRight | Corner::BottomRight => x >= f64::from(w) - side,
        };
        let y_ok = match self.cfg.corner {
            Corner::TopLeft | Corner::TopRight => y < side,
            Corner::BottomLeft | Corner::BottomRight => y >= f64::from(h) - side,
        };
        x_ok && y_ok
    }

    fn starts_in_corner(&self, report: &aap::InputReport) -> bool {
        match report
            .touch_event
            .as_ref()
            .map(|t| t.pointer_data.as_slice())
        {
            Some([p]) => self.in_corner(p.x, p.y),
            _ => false,
        }
    }

    fn all_in_corner(&self, report: &aap::InputReport) -> bool {
        match report.touch_event.as_ref() {
            Some(t) if !t.pointer_data.is_empty() => {
                t.pointer_data.iter().all(|p| self.in_corner(p.x, p.y))
            }
            _ => false,
        }
    }
}

fn expired(hold: &Hold, now: Duration, limit: Duration) -> bool {
    matches!(hold, Hold::Held { since, .. } if now.saturating_sub(*since) >= limit)
}

fn touch_action(report: &aap::InputReport) -> Option<PointerAction> {
    report
        .touch_event
        .as_ref()
        .and_then(|t| t.action)
        .and_then(|a| PointerAction::try_from(a).ok())
}

/// `Some(down)` when the report is exactly one Home key event.
fn home_key(report: &aap::InputReport) -> Option<bool> {
    match report.key_event.as_ref().map(|k| k.keys.as_slice()) {
        Some([k]) if k.keycode == KEYCODE_HOME => Some(k.down),
        _ => None,
    }
}
