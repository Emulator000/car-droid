use cardroid_keyagent::sync::{AvSyncConfig, SyncClock};
use cardroid_keyagent::{AgentConfig, Corner};

#[test]
fn defaults_are_safe() {
    let c = AgentConfig::default();
    assert!(!c.video_while_driving);
    assert_eq!(c.side_port, 5289);
    assert_eq!(c.video_window, 4);
    assert_eq!(c.audio_window, 10);
    assert_eq!(c.phone_name, "cardroid-key");
    assert_eq!(c.max_bitrate_kbps, 8000);
    assert_eq!(c.gesture.corner, Corner::TopLeft);
    assert_eq!(c.gesture.hold_ms, 1500);
    assert_eq!(c.gesture.home_hold_ms, 1000);
}

#[test]
fn partial_toml_keeps_defaults() {
    let c = AgentConfig::from_toml_str("video_while_driving = true\n").unwrap();
    assert!(c.video_while_driving);
    assert_eq!(c.side_port, 5289);
    assert_eq!(c.gesture, AgentConfig::default().gesture);
}

#[test]
fn gesture_overrides_and_errors() {
    let c = AgentConfig::from_toml_str("[gesture]\ncorner = \"bottom_right\"\n").unwrap();
    assert_eq!(c.gesture.corner, Corner::BottomRight);
    assert_eq!(c.gesture.hold_ms, 1500);
    assert!(AgentConfig::from_toml_str("bogus = 1").is_err());
    assert!(AgentConfig::load(std::path::Path::new("/nonexistent/cardroid.toml")).is_err());
}

#[test]
fn av_sync_defaults_to_the_shared_clock() {
    assert_eq!(
        AgentConfig::default().av_sync,
        AvSyncConfig {
            clock: SyncClock::Shared,
            extra_delay_ms: 0,
            fallback_delay_ms: 300,
        }
    );
}

#[test]
fn av_sync_reads_from_toml() {
    let c = AgentConfig::from_toml_str("[av_sync]\nclock = \"separate\"\nextra_delay_ms = 120\n")
        .unwrap();
    assert_eq!(c.av_sync.clock, SyncClock::Separate);
    assert_eq!(c.av_sync.extra_delay_ms, 120);
    let c = AgentConfig::from_toml_str("[av_sync]\nfallback_delay_ms = 450\n").unwrap();
    assert_eq!(c.av_sync.fallback_delay_ms, 450);
    assert!(AgentConfig::from_toml_str("[av_sync]\nclock = \"atomic\"\n").is_err());
}

#[test]
fn auto_pair_defaults_off_and_reads_from_toml() {
    assert!(!AgentConfig::default().auto_pair);
    assert!(
        AgentConfig::from_toml_str("auto_pair = true\n")
            .unwrap()
            .auto_pair
    );
}
