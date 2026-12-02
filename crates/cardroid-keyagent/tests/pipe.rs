use std::time::Duration;

use cardroid_keyagent::pipe::{ACK_PATIENCE, MediaPipe, PushOutcome, StreamKind, Unit};

/// A fixed moment for the tests that are not about time.
const NOW: Duration = Duration::ZERO;

fn frame(tag: u8, keyframe: bool) -> Unit {
    Unit {
        data: vec![tag],
        keyframe,
        codec_config: false,
    }
}

fn config(tag: u8) -> Unit {
    Unit {
        data: vec![tag],
        keyframe: false,
        codec_config: true,
    }
}

fn drain(p: &mut MediaPipe) -> Vec<u8> {
    let mut out = Vec::new();
    p.set_window(u32::MAX);
    while let Some(u) = p.pop_ready(NOW) {
        out.push(u.data[0]);
    }
    out
}

#[test]
fn window_limits_in_flight() {
    let mut p = MediaPipe::new(StreamKind::Video, 8);
    assert_eq!(p.push(frame(1, true)), PushOutcome::Queued);
    assert!(p.pop_ready(NOW).is_none(), "window 0 means not ready");
    p.set_window(2);
    p.push(frame(2, false));
    p.push(frame(3, false));
    assert!(p.pop_ready(NOW).is_some());
    assert!(p.pop_ready(NOW).is_some());
    assert!(p.pop_ready(NOW).is_none());
    assert_eq!(p.in_flight(), 2);
    assert_eq!(p.queued(), 1);
}

#[test]
fn ack_releases_window() {
    let mut p = MediaPipe::new(StreamKind::Audio, 8);
    p.set_window(1);
    p.push(frame(1, false));
    p.push(frame(2, false));
    assert_eq!(p.pop_ready(NOW).unwrap().data, vec![1]);
    assert!(p.pop_ready(NOW).is_none());
    p.on_ack(1);
    assert_eq!(p.pop_ready(NOW).unwrap().data, vec![2]);
    p.on_ack(100);
    assert_eq!(p.in_flight(), 0);
}

#[test]
fn video_drops_until_keyframe() {
    let mut p = MediaPipe::new(StreamKind::Video, 3);
    p.push(frame(1, true));
    p.push(frame(2, false));
    p.push(frame(7, false));
    assert_eq!(p.push(frame(3, false)), PushOutcome::DroppedNeedKeyframe);
    // Space frees up but the pipe still waits for a keyframe.
    p.set_window(2);
    p.pop_ready(NOW);
    p.pop_ready(NOW);
    assert_eq!(p.push(frame(4, false)), PushOutcome::DroppedNeedKeyframe);
    assert_eq!(p.push(frame(5, true)), PushOutcome::Queued);
    assert_eq!(p.push(frame(6, false)), PushOutcome::Queued);
}

#[test]
fn keyframe_clears_backlog() {
    let mut p = MediaPipe::new(StreamKind::Video, 3);
    p.push(config(9));
    p.push(frame(1, false));
    p.push(frame(2, false));
    assert_eq!(p.push(frame(3, true)), PushOutcome::Queued);
    assert_eq!(drain(&mut p), vec![9, 3]);
}

#[test]
fn codec_config_never_dropped() {
    let mut p = MediaPipe::new(StreamKind::Video, 2);
    p.push(frame(1, true));
    p.push(frame(2, false));
    assert_eq!(p.push(config(9)), PushOutcome::Queued);
    assert_eq!(drain(&mut p), vec![9]);

    let mut p = MediaPipe::new(StreamKind::Audio, 2);
    p.push(config(7));
    p.push(frame(1, false));
    p.push(frame(2, false));
    p.push(frame(3, false));
    assert_eq!(drain(&mut p), vec![7, 3]);
}

#[test]
fn audio_drops_oldest() {
    let mut p = MediaPipe::new(StreamKind::Audio, 3);
    for i in 1..=5 {
        assert_eq!(p.push(frame(i, true)), PushOutcome::Queued);
    }
    assert_eq!(p.queued(), 3);
    assert_eq!(drain(&mut p), vec![3, 4, 5]);
}

#[test]
fn reset_clears_queue_keeps_in_flight() {
    let mut p = MediaPipe::new(StreamKind::Video, 1);
    p.set_window(4);
    p.push(frame(1, true));
    p.pop_ready(NOW);
    p.push(frame(2, true));
    assert_eq!(p.push(frame(3, false)), PushOutcome::DroppedNeedKeyframe);
    p.reset();
    assert_eq!(p.queued(), 0);
    assert_eq!(p.in_flight(), 1);
    assert_eq!(p.push(frame(4, false)), PushOutcome::Queued);
}

#[test]
fn video_config_restarts_the_queue() {
    let mut p = MediaPipe::new(StreamKind::Video, 8);
    p.push(config(1));
    p.push(frame(10, false));
    assert_eq!(p.push(config(2)), PushOutcome::Queued);
    assert_eq!(p.queued(), 1);
    assert_eq!(p.push(frame(11, false)), PushOutcome::DroppedNeedKeyframe);
    assert_eq!(p.push(frame(12, true)), PushOutcome::Queued);
    assert_eq!(drain(&mut p), vec![2, 12]);
}

#[test]
fn audio_config_replaced_in_place() {
    let mut p = MediaPipe::new(StreamKind::Audio, 8);
    p.push(config(1));
    p.push(frame(10, false));
    assert_eq!(p.push(config(2)), PushOutcome::Queued);
    assert_eq!(p.queued(), 2);
    assert_eq!(drain(&mut p), vec![2, 10]);
}

#[test]
fn config_flood_stays_bounded() {
    for kind in [StreamKind::Video, StreamKind::Audio] {
        let mut p = MediaPipe::new(kind, 8);
        for i in 0..100 {
            p.push(config(i));
            assert!(p.queued() <= 8);
        }
    }
}

#[test]
fn config_when_video_full_waits_for_keyframe() {
    let mut p = MediaPipe::new(StreamKind::Video, 2);
    p.push(frame(1, true));
    p.push(frame(2, false));
    assert_eq!(p.push(config(9)), PushOutcome::Queued);
    assert_eq!(p.queued(), 1);
    assert_eq!(p.push(frame(3, false)), PushOutcome::DroppedNeedKeyframe);
    assert_eq!(p.push(frame(4, true)), PushOutcome::Queued);
    assert_eq!(drain(&mut p), vec![9, 4]);
}

#[test]
fn a_message_the_car_never_acknowledges_stops_holding_its_window() {
    // Some radios acknowledge frames but not codec configurations: counted for good, each
    // configuration would take a slot of the window, and after a few the picture would freeze.
    let mut p = MediaPipe::new(StreamKind::Video, 8);
    p.set_window(1);
    p.push(config(1));
    p.push(frame(2, true));
    assert_eq!(p.pop_ready(NOW).unwrap().data, vec![1]);
    assert!(
        p.pop_ready(NOW).is_none(),
        "the configuration holds the only slot"
    );
    let almost = NOW + ACK_PATIENCE - Duration::from_millis(1);
    assert!(
        p.pop_ready(almost).is_none(),
        "its acknowledgement may still come"
    );
    assert_eq!(p.pop_ready(NOW + ACK_PATIENCE).unwrap().data, vec![2]);
}

#[test]
fn prompt_acknowledgements_keep_the_window_exact() {
    // A car that acknowledges within milliseconds never meets the patience: the window holds.
    let mut p = MediaPipe::new(StreamKind::Video, 8);
    p.set_window(2);
    for tag in 1..=4 {
        p.push(frame(tag, tag == 1));
    }
    let t = Duration::from_secs(5);
    assert!(p.pop_ready(t).is_some());
    assert!(p.pop_ready(t).is_some());
    assert!(p.pop_ready(t + Duration::from_millis(20)).is_none());
    p.on_ack(1);
    assert!(p.pop_ready(t + Duration::from_millis(20)).is_some());
    assert!(p.pop_ready(t + Duration::from_millis(40)).is_none());
    assert_eq!(p.in_flight(), 2);
}
