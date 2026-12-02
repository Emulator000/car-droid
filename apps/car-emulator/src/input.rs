//! Keyboard and mouse → car keys and touches.

use cardroid_headunit::events::{HuCommand, TouchAction};
use sdl3::keyboard::Keycode;

/// Host keys the emulator cares about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum HostKey {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Backspace,
    Home,
    Space,
    N,
    P,
    V,
    F1,
    F2,
    F3,
    Escape,
    Other,
}

/// What a key does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAction {
    /// Send this Android keycode to the phone.
    Car(u32),
    /// Show or hide the stats overlay.
    ToggleOverlay,
    /// Switch between parked and driving.
    ToggleDriving,
    /// Switch between day and night.
    ToggleNight,
    /// End the session.
    Quit,
}

/// SDL keycode → [`HostKey`].
pub fn host_key(k: Keycode) -> HostKey {
    match k {
        Keycode::Up => HostKey::Up,
        Keycode::Down => HostKey::Down,
        Keycode::Left => HostKey::Left,
        Keycode::Right => HostKey::Right,
        Keycode::Return | Keycode::KpEnter => HostKey::Enter,
        Keycode::Backspace => HostKey::Backspace,
        Keycode::Home => HostKey::Home,
        Keycode::Space => HostKey::Space,
        Keycode::N => HostKey::N,
        Keycode::P => HostKey::P,
        Keycode::V => HostKey::V,
        Keycode::F1 => HostKey::F1,
        Keycode::F2 => HostKey::F2,
        Keycode::F3 => HostKey::F3,
        Keycode::Escape => HostKey::Escape,
        _ => HostKey::Other,
    }
}

/// The key bindings (Android keycodes: HOME 3, BACK 4, DPAD 19-23, SEARCH 84,
/// MEDIA_PLAY_PAUSE 85, MEDIA_NEXT 87, MEDIA_PREVIOUS 88).
pub fn map_key(k: HostKey) -> Option<KeyAction> {
    Some(match k {
        HostKey::Up => KeyAction::Car(19),
        HostKey::Down => KeyAction::Car(20),
        HostKey::Left => KeyAction::Car(21),
        HostKey::Right => KeyAction::Car(22),
        HostKey::Enter => KeyAction::Car(23),
        HostKey::Backspace => KeyAction::Car(4),
        HostKey::Home => KeyAction::Car(3),
        HostKey::Space => KeyAction::Car(85),
        HostKey::N => KeyAction::Car(87),
        HostKey::P => KeyAction::Car(88),
        HostKey::V => KeyAction::Car(84),
        HostKey::F1 => KeyAction::ToggleOverlay,
        HostKey::F2 => KeyAction::ToggleDriving,
        HostKey::F3 => KeyAction::ToggleNight,
        HostKey::Escape => KeyAction::Quit,
        HostKey::Other => return None,
    })
}

/// Turns left-button mouse state into single-finger touches.
#[derive(Debug, Default)]
pub struct TouchTracker {
    pressed: bool,
    touching: bool,
    last: (u32, u32),
}

impl TouchTracker {
    /// Feeds the button state and the pointer position in video pixels (`None` outside the
    /// picture); returns the touch to send, if any.
    pub fn on_mouse(&mut self, button_down: bool, pos: Option<(u32, u32)>) -> Option<HuCommand> {
        let touch = |action, (x, y): (u32, u32)| Some(HuCommand::Touch { action, x, y });
        match (button_down, self.pressed) {
            (true, false) => {
                self.pressed = true;
                let p = pos?;
                self.touching = true;
                self.last = p;
                touch(TouchAction::Down, p)
            }
            (true, true) => match pos {
                Some(p) if self.touching && p != self.last => {
                    self.last = p;
                    touch(TouchAction::Move, p)
                }
                _ => None,
            },
            (false, true) => {
                self.pressed = false;
                if std::mem::take(&mut self.touching) {
                    touch(TouchAction::Up, self.last)
                } else {
                    None
                }
            }
            (false, false) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cardroid_headunit::events::{HuCommand, TouchAction};

    #[test]
    fn key_table() {
        let rows = [
            (HostKey::Up, Some(KeyAction::Car(19))),
            (HostKey::Down, Some(KeyAction::Car(20))),
            (HostKey::Left, Some(KeyAction::Car(21))),
            (HostKey::Right, Some(KeyAction::Car(22))),
            (HostKey::Enter, Some(KeyAction::Car(23))),
            (HostKey::Backspace, Some(KeyAction::Car(4))),
            (HostKey::Home, Some(KeyAction::Car(3))),
            (HostKey::Space, Some(KeyAction::Car(85))),
            (HostKey::N, Some(KeyAction::Car(87))),
            (HostKey::P, Some(KeyAction::Car(88))),
            (HostKey::V, Some(KeyAction::Car(84))),
            (HostKey::F1, Some(KeyAction::ToggleOverlay)),
            (HostKey::F2, Some(KeyAction::ToggleDriving)),
            (HostKey::F3, Some(KeyAction::ToggleNight)),
            (HostKey::Escape, Some(KeyAction::Quit)),
            (HostKey::Other, None),
        ];
        for (k, want) in rows {
            assert_eq!(map_key(k), want, "{k:?}");
        }
    }

    fn touch(action: TouchAction, x: u32, y: u32) -> Option<HuCommand> {
        Some(HuCommand::Touch { action, x, y })
    }

    #[test]
    fn touch_down_move_up() {
        let mut t = TouchTracker::default();
        assert_eq!(
            t.on_mouse(true, Some((10, 20))),
            touch(TouchAction::Down, 10, 20)
        );
        assert_eq!(
            t.on_mouse(true, Some((15, 25))),
            touch(TouchAction::Move, 15, 25)
        );
        assert_eq!(
            t.on_mouse(false, Some((15, 25))),
            touch(TouchAction::Up, 15, 25)
        );
        assert_eq!(t.on_mouse(false, Some((15, 25))), None);
    }

    #[test]
    fn no_move_without_position_change() {
        let mut t = TouchTracker::default();
        t.on_mouse(true, Some((10, 20)));
        assert_eq!(t.on_mouse(true, Some((10, 20))), None);
    }

    #[test]
    fn press_outside_picture_is_ignored() {
        let mut t = TouchTracker::default();
        assert_eq!(t.on_mouse(true, None), None);
        assert_eq!(
            t.on_mouse(true, Some((5, 5))),
            None,
            "no touch starts mid-press"
        );
        assert_eq!(t.on_mouse(false, Some((5, 5))), None);
    }

    #[test]
    fn release_outside_uses_last_inside_position() {
        let mut t = TouchTracker::default();
        t.on_mouse(true, Some((100, 100)));
        t.on_mouse(true, Some((120, 110)));
        assert_eq!(t.on_mouse(true, None), None);
        assert_eq!(t.on_mouse(false, None), touch(TouchAction::Up, 120, 110));
    }
}
