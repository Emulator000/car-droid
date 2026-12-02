use std::time::Duration;

use cardroid_keyagent::gesture::{Gesture, GestureDetector};
use cardroid_keyagent::{Corner, GestureConfig};
use cardroid_protocol::aap::{self, PointerAction};

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn touch(action: PointerAction, x: u32, y: u32, ts: u64) -> aap::InputReport {
    aap::InputReport {
        timestamp: ts,
        touch_event: Some(aap::TouchEvent {
            pointer_data: vec![aap::touch_event::Pointer {
                x,
                y,
                pointer_id: 0,
            }],
            action_index: Some(0),
            action: Some(action as i32),
        }),
        ..Default::default()
    }
}

fn key(keycode: u32, down: bool, ts: u64) -> aap::InputReport {
    aap::InputReport {
        timestamp: ts,
        key_event: Some(aap::KeyEvent {
            keys: vec![aap::key_event::Key {
                keycode,
                down,
                metastate: 0,
                longpress: None,
            }],
        }),
        ..Default::default()
    }
}

/// 1000x500 screen: the square is 0.08 * 500 = 40 px, top-left; the corner and Home are
/// reserved.
fn detector() -> GestureDetector {
    let mut d = GestureDetector::new(GestureConfig {
        corner: Corner::TopLeft,
        ..GestureConfig::default()
    });
    d.set_touch_size(1000, 500);
    d.set_corner_reserved(true);
    d.set_home_reserved(true);
    d
}

#[test]
fn corner_passes_through_unless_reserved() {
    let mut d = GestureDetector::new(GestureConfig::default());
    d.set_touch_size(1000, 500);
    let down = touch(PointerAction::ActionDown, 5, 5, 1);
    let up = touch(PointerAction::ActionUp, 5, 5, 2);
    assert_eq!(d.on_input(down.clone(), ms(0)), (vec![down.clone()], None));
    assert_eq!(d.on_tick(ms(5000)), None, "a long press reaches the phone");
    assert_eq!(d.on_input(up.clone(), ms(5000)), (vec![up.clone()], None));

    // A press held back when the corner stops being reserved is delivered whole with the
    // next report, and never fires.
    d.set_corner_reserved(true);
    assert_eq!(d.on_input(down.clone(), ms(6000)), (vec![], None));
    d.set_corner_reserved(false);
    assert_eq!(d.on_tick(ms(9000)), None);
    assert_eq!(d.on_input(up.clone(), ms(9000)), (vec![down, up], None));
}

#[test]
fn home_passes_through_unless_reserved() {
    let mut d = GestureDetector::new(GestureConfig::default());
    d.set_touch_size(1000, 500);
    let down = key(3, true, 1);
    let up = key(3, false, 2);
    assert_eq!(d.on_input(down.clone(), ms(0)), (vec![down.clone()], None));
    assert_eq!(d.on_tick(ms(5000)), None, "a long press reaches the phone");
    assert_eq!(d.on_input(up.clone(), ms(5000)), (vec![up.clone()], None));

    d.set_home_reserved(true);
    assert_eq!(d.on_input(down.clone(), ms(6000)), (vec![], None));
    // Unreserved while held: the press is delivered late but whole, never a gesture.
    d.set_home_reserved(false);
    assert_eq!(d.on_tick(ms(8000)), None);
    assert_eq!(d.on_input(up.clone(), ms(8000)), (vec![down, up], None));

    // The corner is reserved on its own, whatever Home is.
    d.set_corner_reserved(true);
    let corner = touch(PointerAction::ActionDown, 10, 10, 3);
    assert_eq!(d.on_input(corner, ms(9000)), (vec![], None));
    assert_eq!(d.on_tick(ms(10_500)), Some(Gesture::CornerHold));
}

#[test]
fn short_corner_tap_is_delivered_late_but_whole() {
    let mut d = detector();
    let down = touch(PointerAction::ActionDown, 10, 10, 1);
    let up = touch(PointerAction::ActionUp, 10, 10, 2);
    assert_eq!(d.on_input(down.clone(), ms(0)), (vec![], None));
    assert_eq!(d.on_input(up.clone(), ms(300)), (vec![down, up], None));
    assert_eq!(d.on_tick(ms(5000)), None);
}

#[test]
fn corner_hold_fires_and_swallows_touch() {
    let mut d = detector();
    let down = touch(PointerAction::ActionDown, 10, 10, 1);
    assert_eq!(d.on_input(down, ms(0)), (vec![], None));
    assert_eq!(d.on_tick(ms(1499)), None);
    assert_eq!(d.on_tick(ms(1500)), Some(Gesture::CornerHold));
    assert_eq!(d.on_tick(ms(1600)), None);
    let mv = touch(PointerAction::ActionMoved, 12, 12, 3);
    assert_eq!(d.on_input(mv, ms(1700)), (vec![], None));
    let up = touch(PointerAction::ActionUp, 12, 12, 4);
    assert_eq!(d.on_input(up, ms(1800)), (vec![], None));
    // The next touch is normal again.
    let other = touch(PointerAction::ActionDown, 500, 250, 5);
    assert_eq!(d.on_input(other.clone(), ms(2000)), (vec![other], None));
}

#[test]
fn corner_hold_fires_from_a_late_input_report() {
    let mut d = detector();
    d.on_input(touch(PointerAction::ActionDown, 10, 10, 1), ms(0));
    let mv = touch(PointerAction::ActionMoved, 11, 11, 2);
    assert_eq!(
        d.on_input(mv, ms(1600)),
        (vec![], Some(Gesture::CornerHold))
    );
}

#[test]
fn moving_out_of_corner_cancels_and_delivers() {
    let mut d = detector();
    let down = touch(PointerAction::ActionDown, 10, 10, 1);
    let inside = touch(PointerAction::ActionMoved, 20, 20, 2);
    let outside = touch(PointerAction::ActionMoved, 200, 200, 3);
    let up = touch(PointerAction::ActionUp, 200, 200, 4);
    assert_eq!(d.on_input(down.clone(), ms(0)), (vec![], None));
    assert_eq!(d.on_input(inside, ms(100)), (vec![], None));
    assert_eq!(
        d.on_input(outside.clone(), ms(200)),
        (vec![down, outside], None)
    );
    assert_eq!(d.on_input(up.clone(), ms(300)), (vec![up], None));
    assert_eq!(d.on_tick(ms(5000)), None);
}

#[test]
fn second_pointer_cancels_the_hold() {
    let mut d = detector();
    let down = touch(PointerAction::ActionDown, 10, 10, 1);
    let second = touch(PointerAction::ActionPointerDown, 500, 250, 2);
    d.on_input(down.clone(), ms(0));
    assert_eq!(
        d.on_input(second.clone(), ms(100)),
        (vec![down, second], None)
    );
    assert_eq!(d.on_tick(ms(5000)), None);
}

#[test]
fn home_hold_fires() {
    let mut d = detector();
    assert_eq!(d.on_input(key(3, true, 1), ms(0)), (vec![], None));
    assert_eq!(d.on_tick(ms(999)), None);
    assert_eq!(d.on_tick(ms(1000)), Some(Gesture::HomeHold));
    assert_eq!(d.on_input(key(3, false, 2), ms(1200)), (vec![], None));
    let again = key(3, true, 3);
    assert_eq!(d.on_input(again, ms(2000)), (vec![], None));
}

#[test]
fn short_home_press_delivered() {
    let mut d = detector();
    let down = key(3, true, 1);
    let up = key(3, false, 2);
    assert_eq!(d.on_input(down.clone(), ms(0)), (vec![], None));
    assert_eq!(d.on_input(up.clone(), ms(200)), (vec![down, up], None));
}

#[test]
fn touches_elsewhere_pass_through() {
    let mut d = detector();
    for r in [
        touch(PointerAction::ActionDown, 500, 250, 1),
        touch(PointerAction::ActionMoved, 10, 10, 2),
        touch(PointerAction::ActionUp, 10, 10, 3),
        key(4, true, 4),
        key(4, false, 5),
        aap::InputReport::default(),
    ] {
        assert_eq!(d.on_input(r.clone(), ms(0)), (vec![r], None));
    }
}

#[test]
fn nothing_is_reserved_before_a_touch_size_is_set() {
    let mut d = GestureDetector::new(GestureConfig::default());
    let down = touch(PointerAction::ActionDown, 0, 0, 1);
    assert_eq!(d.on_input(down.clone(), ms(0)), (vec![down], None));
}

#[test]
fn malformed_reports_do_not_panic() {
    let mut d = detector();
    let empty = aap::InputReport {
        touch_event: Some(aap::TouchEvent::default()),
        ..Default::default()
    };
    d.on_input(empty, ms(0));
    d.on_input(touch(PointerAction::ActionDown, 5, 5, 1), ms(0));
    let mut weird = touch(PointerAction::ActionMoved, u32::MAX, u32::MAX, 2);
    weird.touch_event.as_mut().unwrap().pointer_data.clear();
    d.on_input(weird, ms(10));
    let no_keys = aap::InputReport {
        key_event: Some(aap::KeyEvent::default()),
        ..Default::default()
    };
    d.on_input(no_keys, ms(20));
}

#[test]
fn bottom_right_corner_is_recognised() {
    let mut d = GestureDetector::new(GestureConfig {
        corner: Corner::BottomRight,
        ..GestureConfig::default()
    });
    d.set_touch_size(1000, 500);
    d.set_corner_reserved(true);
    let corner = touch(PointerAction::ActionDown, 990, 490, 1);
    assert_eq!(d.on_input(corner, ms(0)), (vec![], None));
    assert_eq!(d.on_tick(ms(1500)), Some(Gesture::CornerHold));
}
