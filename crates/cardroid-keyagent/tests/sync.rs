// SPDX-License-Identifier: GPL-3.0-or-later
//! Holding the companion's video to the phone's sound.

use std::time::Duration;

use cardroid_keyagent::pipe::Unit;
use cardroid_keyagent::sync::{AvSync, AvSyncConfig, MAX_HOLD, SOUND_GAP, SyncClock};

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn frame(marker: u8) -> Unit {
    Unit {
        data: vec![marker],
        keyframe: false,
        codec_config: false,
    }
}

fn config_unit() -> Unit {
    Unit {
        data: vec![0xcc],
        keyframe: false,
        codec_config: true,
    }
}

fn shared() -> AvSync {
    AvSync::new(AvSyncConfig {
        clock: SyncClock::Shared,
        extra_delay_ms: 0,
        fallback_delay_ms: 300,
    })
}

const T0: Duration = Duration::from_secs(100);

#[test]
fn video_passes_at_once_without_sound() {
    let mut sync = shared();
    sync.video(frame(1), 1_000, T0);
    assert_eq!(sync.ready(T0), vec![frame(1)]);
}

#[test]
fn video_waits_for_the_sound_to_reach_its_moment() {
    let mut sync = shared();
    sync.audio(Some(1_000_000), T0);
    sync.video(frame(1), 1_200_000, T0);
    assert!(sync.ready(T0).is_empty());
    sync.audio(Some(1_100_000), T0 + ms(100));
    assert!(sync.ready(T0 + ms(100)).is_empty());
    sync.audio(Some(1_200_000), T0 + ms(200));
    assert_eq!(sync.ready(T0 + ms(200)), vec![frame(1)]);
}

#[test]
fn codec_configuration_never_waits() {
    let mut sync = shared();
    sync.audio(Some(1_000_000), T0);
    sync.video(frame(1), 1_200_000, T0);
    sync.video(config_unit(), 1_200_000, T0);
    assert_eq!(sync.ready(T0), vec![config_unit()]);
}

#[test]
fn video_flows_again_when_the_sound_stops() {
    let mut sync = shared();
    sync.audio(Some(1_000_000), T0);
    sync.video(frame(1), 1_200_000, T0);
    assert!(sync.ready(T0 + SOUND_GAP - ms(1)).is_empty());
    assert_eq!(sync.ready(T0 + SOUND_GAP), vec![frame(1)]);
}

#[test]
fn nothing_waits_longer_than_max_hold() {
    let mut sync = shared();
    sync.video(frame(1), 1_200_000, T0);
    // The sound keeps coming but its timestamps never reach the frame's.
    let mut t = T0;
    while t < T0 + MAX_HOLD {
        sync.audio(Some(1_000_000), t);
        if t > T0 {
            assert!(sync.ready(t).is_empty(), "left early at {t:?}");
        }
        t += ms(50);
    }
    sync.audio(Some(1_000_000), T0 + MAX_HOLD);
    assert_eq!(sync.ready(T0 + MAX_HOLD), vec![frame(1)]);
}

#[test]
fn far_apart_clocks_fall_back_to_a_fixed_delay() {
    // Sound restamped on the way (another clock than the picture's): the timestamps cannot be
    // compared, so while sound plays the picture waits the fallback delay instead.
    let mut sync = shared();
    sync.audio(Some(5_000_000), T0);
    sync.video(frame(1), 2_384_370_862_121, T0);
    assert!(sync.ready(T0).is_empty());
    sync.audio(Some(5_200_000), T0 + ms(200));
    assert!(sync.ready(T0 + ms(200)).is_empty());
    sync.audio(Some(5_300_000), T0 + ms(300));
    assert_eq!(sync.ready(T0 + ms(300)), vec![frame(1)]);
    assert_eq!(sync.clocks(), Some(false));
}

#[test]
fn sound_without_timestamps_falls_back_to_a_fixed_delay() {
    // The sound reaches the agent without timestamps (a vendor service in between may drop
    // them): while it plays, the picture waits the fallback delay instead of going out at once.
    let mut sync = shared();
    sync.audio(None, T0);
    sync.video(frame(1), 2_384_370_862_121, T0);
    assert!(sync.ready(T0).is_empty());
    sync.audio(None, T0 + ms(200));
    assert!(sync.ready(T0 + ms(200)).is_empty());
    sync.audio(None, T0 + ms(300));
    assert_eq!(sync.ready(T0 + ms(300)), vec![frame(1)]);
    assert_eq!(sync.clocks(), None, "no timestamps, nothing to compare");
}

#[test]
fn comparable_clocks_are_reported() {
    let mut sync = shared();
    assert_eq!(sync.clocks(), None, "nothing seen yet");
    sync.audio(Some(1_000_000), T0);
    sync.video(frame(1), 1_100_000, T0);
    assert_eq!(sync.clocks(), Some(true));
}

#[test]
fn separate_clocks_delay_by_the_setting() {
    let mut sync = AvSync::new(AvSyncConfig {
        clock: SyncClock::Separate,
        extra_delay_ms: 300,
        ..AvSyncConfig::default()
    });
    sync.audio(None, T0);
    sync.video(frame(1), 5, T0);
    sync.audio(None, T0 + ms(200));
    assert!(sync.ready(T0 + ms(200)).is_empty());
    sync.audio(None, T0 + ms(300));
    assert_eq!(sync.ready(T0 + ms(300)), vec![frame(1)]);
}

#[test]
fn shared_clocks_add_the_extra_delay() {
    let mut sync = AvSync::new(AvSyncConfig {
        clock: SyncClock::Shared,
        extra_delay_ms: 100,
        ..AvSyncConfig::default()
    });
    sync.audio(Some(1_000_000), T0);
    sync.video(frame(1), 1_000_000, T0);
    assert!(sync.ready(T0).is_empty());
    sync.audio(Some(1_100_000), T0 + ms(100));
    assert_eq!(sync.ready(T0 + ms(100)), vec![frame(1)]);
}

#[test]
fn order_is_kept() {
    let mut sync = shared();
    sync.audio(Some(1_000_000), T0);
    for (i, ts) in [1_100_000, 1_133_000, 1_166_000].into_iter().enumerate() {
        sync.video(frame(i as u8), ts, T0);
    }
    sync.audio(Some(1_140_000), T0 + ms(140));
    assert_eq!(sync.ready(T0 + ms(140)), vec![frame(0), frame(1)]);
    sync.audio(Some(1_200_000), T0 + ms(200));
    assert_eq!(sync.ready(T0 + ms(200)), vec![frame(2)]);
}

#[test]
fn clear_drops_what_waits() {
    let mut sync = shared();
    sync.audio(Some(1_000_000), T0);
    sync.video(frame(1), 1_200_000, T0);
    sync.clear();
    assert!(sync.ready(T0 + MAX_HOLD).is_empty());
}
