use cardroid_keyagent::Mode;
use cardroid_keyagent::gesture::Gesture;
use cardroid_keyagent::mirror::{MirrorController, MirrorInput as In, MirrorOut as Out};

fn ready(allowed: bool) -> MirrorController {
    let mut c = MirrorController::new();
    c.on(In::SideReady(true));
    c.on(In::Allowed(allowed));
    c
}

#[test]
fn start_without_side_does_nothing() {
    let mut c = MirrorController::new();
    c.on(In::Allowed(true));
    assert!(c.on(In::Start).is_empty());
    assert!(c.on(In::Gesture(Gesture::CornerHold)).is_empty());
    assert_eq!(c.mode(), Mode::Normal);
}

#[test]
fn start_enters_mirror_when_allowed() {
    let mut c = ready(true);
    assert_eq!(c.on(In::Start), vec![Out::EnterMirror]);
    assert_eq!(c.mode(), Mode::Mirror);
    assert!(c.on(In::Start).is_empty());
}

#[test]
fn corner_hold_enters_mirror_from_normal() {
    let mut c = ready(true);
    assert_eq!(
        c.on(In::Gesture(Gesture::CornerHold)),
        vec![Out::EnterMirror]
    );
    assert_eq!(c.mode(), Mode::Mirror);
}

#[test]
fn start_while_driving_enters_paused() {
    let mut c = MirrorController::new();
    c.on(In::SideReady(true));
    assert_eq!(c.on(In::Start), vec![Out::EnterMirror, Out::Pause]);
    assert_eq!(c.mode(), Mode::PausedDriving);
}

#[test]
fn driving_pauses_and_parking_resumes() {
    let mut c = ready(true);
    c.on(In::Start);
    assert_eq!(c.on(In::Allowed(false)), vec![Out::Pause]);
    assert_eq!(c.mode(), Mode::PausedDriving);
    assert!(c.on(In::Allowed(false)).is_empty());
    assert_eq!(c.on(In::Allowed(true)), vec![Out::Resume]);
    assert_eq!(c.mode(), Mode::Mirror);
}

#[test]
fn allowed_in_normal_is_only_recorded() {
    let mut c = ready(false);
    assert!(c.on(In::Allowed(true)).is_empty());
    assert_eq!(c.on(In::Start), vec![Out::EnterMirror]);
}

#[test]
fn car_can_always_leave_mirror() {
    for gesture in [Gesture::CornerHold, Gesture::HomeHold] {
        for allowed in [true, false] {
            let mut c = ready(allowed);
            c.on(In::Start);
            assert_eq!(c.on(In::Gesture(gesture)), vec![Out::LeaveMirror]);
            assert_eq!(c.mode(), Mode::Normal);
        }
    }
}

#[test]
fn home_hold_in_normal_does_nothing() {
    let mut c = ready(true);
    assert!(c.on(In::Gesture(Gesture::HomeHold)).is_empty());
    assert_eq!(c.mode(), Mode::Normal);
}

#[test]
fn stop_leaves_mirror() {
    let mut c = ready(true);
    c.on(In::Start);
    assert_eq!(c.on(In::Stop), vec![Out::LeaveMirror]);
    assert!(c.on(In::Stop).is_empty());
}

#[test]
fn side_loss_returns_to_normal() {
    for allowed in [true, false] {
        let mut c = ready(allowed);
        c.on(In::Start);
        assert_eq!(c.on(In::SideReady(false)), vec![Out::LeaveMirror]);
        assert_eq!(c.mode(), Mode::Normal);
        assert!(c.on(In::Start).is_empty());
    }
}
