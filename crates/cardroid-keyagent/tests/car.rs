mod common;

use std::collections::BTreeSet;

use cardroid_headunit::channels::ch;
use cardroid_headunit::profile::CarProfile;
use cardroid_keyagent::AgentConfig;
use cardroid_keyagent::car::{CarEvent, CarSide, ChannelRole, VideoParams, classify};
use cardroid_keyagent::pipe::{PushOutcome, Unit};
use cardroid_protocol::aap;
use cardroid_protocol::ids::*;
use cardroid_protocol::message::{MediaPayload, Message};
use common::*;

fn profile() -> CarProfile {
    CarProfile::builtin("generic-1280x720").expect("built-in profile")
}

fn config() -> AgentConfig {
    AgentConfig {
        phone_name: "Test Phone".into(),
        ..AgentConfig::default()
    }
}

fn sends(events: &[CarEvent]) -> Vec<&Message> {
    events
        .iter()
        .filter_map(|e| match e {
            CarEvent::Send(m) => Some(m),
            _ => None,
        })
        .collect()
}

fn for_phone(events: &[CarEvent]) -> Vec<&Message> {
    events
        .iter()
        .filter_map(|e| match e {
            CarEvent::ForPhone(m) => Some(m),
            _ => None,
        })
        .collect()
}

fn errors(events: &[CarEvent]) -> Vec<(u8, u16)> {
    events
        .iter()
        .filter_map(|e| match e {
            CarEvent::Error { channel, id, .. } => Some((*channel, *id)),
            _ => None,
        })
        .collect()
}

fn unit(data: &[u8], keyframe: bool, codec_config: bool) -> Unit {
    Unit {
        data: data.to_vec(),
        keyframe,
        codec_config,
    }
}

/// A car side that has received the generic car's discovery response.
fn discovered_with(sdr: &aap::ServiceDiscoveryResponse) -> CarSide {
    let mut car = CarSide::new(&config());
    car.on_authenticated();
    car.on_message(sdr_message(sdr));
    car
}

fn discovered() -> CarSide {
    discovered_with(&car_sdr())
}

/// A car side whose video stream has started with window `max_unacked`.
fn video_started(max_unacked: u32) -> CarSide {
    let mut car = discovered();
    car.on_message(open_ok(ch::VIDEO));
    car.on_message(car_config(ch::VIDEO, max_unacked, 0));
    let ev = car.on_message(focus(PROJECTED));
    assert!(ev.iter().any(|e| matches!(e, CarEvent::VideoReady(_))));
    car
}

fn starts(events: &[CarEvent]) -> Vec<aap::Start> {
    sends(events)
        .into_iter()
        .filter(|m| m.id == MEDIA_START)
        .map(|m| m.decode().expect("START body"))
        .collect()
}

#[test]
fn sends_discovery_request_with_phone_name() {
    let mut car = CarSide::new(&config());
    let ev = car.on_authenticated();
    let out = sends(&ev);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].channel, 0);
    assert_eq!(out[0].id, SERVICE_DISCOVERY_REQUEST);
    let req: aap::ServiceDiscoveryRequest = out[0].decode().unwrap();
    assert_eq!(req.device_name.as_deref(), Some("Test Phone"));
    assert_eq!(req.label_text.as_deref(), Some("Test Phone"));
}

#[test]
fn classify_assigns_roles() {
    let roles = classify(&car_sdr());
    let media = aap::AudioStreamType::AudioStreamMedia as i32;
    let guidance = aap::AudioStreamType::AudioStreamGuidance as i32;
    let system = aap::AudioStreamType::AudioStreamSystemAudio as i32;
    assert_eq!(roles.get(&ch::SENSOR), Some(&ChannelRole::Sensor));
    assert_eq!(roles.get(&ch::VIDEO), Some(&ChannelRole::Video));
    assert_eq!(roles.get(&ch::INPUT), Some(&ChannelRole::Input));
    assert_eq!(
        roles.get(&ch::AUDIO_MEDIA),
        Some(&ChannelRole::Audio(media))
    );
    assert_eq!(
        roles.get(&ch::AUDIO_GUIDANCE),
        Some(&ChannelRole::Audio(guidance))
    );
    assert_eq!(
        roles.get(&ch::AUDIO_SYSTEM),
        Some(&ChannelRole::Audio(system))
    );
    assert_eq!(roles.get(&ch::MIC), Some(&ChannelRole::Mic));
    assert_eq!(roles.get(&ch::NAV_STATUS), Some(&ChannelRole::Relay));
    assert_eq!(roles.get(&ch::MEDIA_STATUS), Some(&ChannelRole::Relay));
    assert_eq!(roles.len(), 9);
}

#[test]
fn classify_relays_extra_services_and_skips_bad_ids() {
    let mut sdr = car_sdr();
    let video = sdr
        .services
        .iter()
        .find(|s| s.id == i32::from(ch::VIDEO))
        .unwrap()
        .clone();
    let input = sdr
        .services
        .iter()
        .find(|s| s.id == i32::from(ch::INPUT))
        .unwrap()
        .clone();
    // A second video sink and a second input source (say, a cluster display).
    sdr.services.push(aap::Service {
        id: 20,
        ..video.clone()
    });
    sdr.services.push(aap::Service { id: 21, ..input });
    // Ids that do not fit a channel, and the control channel itself.
    sdr.services.push(aap::Service {
        id: 300,
        ..video.clone()
    });
    sdr.services.push(aap::Service {
        id: -1,
        ..video.clone()
    });
    sdr.services.push(aap::Service { id: 0, ..video });
    let roles = classify(&sdr);
    assert_eq!(roles.get(&ch::VIDEO), Some(&ChannelRole::Video));
    assert_eq!(roles.get(&20), Some(&ChannelRole::Relay));
    assert_eq!(roles.get(&ch::INPUT), Some(&ChannelRole::Input));
    assert_eq!(roles.get(&21), Some(&ChannelRole::Relay));
    assert!(!roles.contains_key(&0));
    assert_eq!(roles.len(), 11);
}

#[test]
fn opens_core_channels_after_discovery() {
    let mut car = CarSide::new(&config());
    car.on_authenticated();
    let sdr = car_sdr();
    let ev = car.on_message(sdr_message(&sdr));
    assert!(
        ev.iter()
            .any(|e| matches!(e, CarEvent::Discovered(d) if *d == sdr))
    );
    let mut opened = BTreeSet::new();
    for m in sends(&ev) {
        assert_eq!(m.id, CHANNEL_OPEN_REQUEST);
        assert!(m.control, "channel opens carry the control flag");
        let req: aap::ChannelOpenRequest = m.decode().unwrap();
        assert_eq!(req.service_id, i32::from(m.channel));
        assert!(opened.insert(m.channel), "one open per channel");
    }
    let expected: BTreeSet<u8> = [
        ch::SENSOR,
        ch::VIDEO,
        ch::INPUT,
        ch::AUDIO_MEDIA,
        ch::AUDIO_GUIDANCE,
        ch::AUDIO_SYSTEM,
    ]
    .into();
    assert_eq!(opened, expected);
    assert_eq!(car.sdr(), Some(&sdr));
}

#[test]
fn video_starts_after_config_and_focus() {
    let mut car = discovered();
    let ev = car.on_message(open_ok(ch::VIDEO));
    assert!(for_phone(&ev).is_empty(), "own opens stay with the agent");
    let out = sends(&ev);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].id, MEDIA_SETUP);
    let setup: aap::Setup = out[0].decode().unwrap();
    assert_eq!(
        setup.r#type,
        aap::MediaCodecType::MediaCodecVideoH264Bp as i32
    );

    let ev = car.on_message(car_config(ch::VIDEO, 4, 0));
    assert!(starts(&ev).is_empty(), "START waits for the car's focus");
    assert_eq!(car.video(), None);

    let ev = car.on_message(focus(PROJECTED));
    assert_eq!(
        starts(&ev),
        vec![aap::Start {
            session_id: 1,
            configuration_index: 0
        }]
    );
    let params = VideoParams {
        width: 1280,
        height: 720,
        fps: 60,
        density: 160,
        config_index: 0,
    };
    assert!(ev.contains(&CarEvent::VideoReady(params)));
    assert_eq!(car.video(), Some(params));
}

#[test]
fn video_uses_the_configuration_the_car_picked() {
    let mut sdr = car_sdr();
    let video = sdr
        .services
        .iter_mut()
        .find(|s| s.id == i32::from(ch::VIDEO))
        .unwrap();
    let sink = video.media_sink_service.as_mut().unwrap();
    sink.video_configs.push(aap::VideoConfiguration {
        codec_resolution: Some(aap::VideoCodecResolutionType::Video1920x1080 as i32),
        frame_rate: Some(aap::VideoFrameRateType::VideoFps30 as i32),
        density: Some(240),
        ..Default::default()
    });
    let mut car = discovered_with(&sdr);
    car.on_message(open_ok(ch::VIDEO));
    car.on_message(car_config(ch::VIDEO, 4, 1));
    let ev = car.on_message(focus(PROJECTED));
    assert_eq!(starts(&ev)[0].configuration_index, 1);
    let params = VideoParams {
        width: 1920,
        height: 1080,
        fps: 30,
        density: 240,
        config_index: 1,
    };
    assert!(ev.contains(&CarEvent::VideoReady(params)));
}

#[test]
fn unknown_configuration_index_is_an_error() {
    let mut car = discovered();
    car.on_message(open_ok(ch::VIDEO));
    car.on_message(car_config(ch::VIDEO, 4, 7));
    let ev = car.on_message(focus(PROJECTED));
    assert!(starts(&ev).is_empty());
    assert_eq!(errors(&ev), vec![(ch::VIDEO, VIDEO_FOCUS_NOTIFICATION)]);
    assert_eq!(car.video(), None);
}

/// The generic car offering 1080p, 720p and 480p at 60 fps, in that order.
fn three_resolutions() -> aap::ServiceDiscoveryResponse {
    use aap::VideoCodecResolutionType as R;
    with_video_configs(&[R::Video1920x1080, R::Video1280x720, R::Video800x480])
}

fn with_video_configs(
    resolutions: &[aap::VideoCodecResolutionType],
) -> aap::ServiceDiscoveryResponse {
    let mut sdr = car_sdr();
    let video = sdr
        .services
        .iter_mut()
        .find(|s| s.id == i32::from(ch::VIDEO))
        .unwrap();
    video.media_sink_service.as_mut().unwrap().video_configs = resolutions
        .iter()
        .map(|r| aap::VideoConfiguration {
            codec_resolution: Some(*r as i32),
            frame_rate: Some(aap::VideoFrameRateType::VideoFps60 as i32),
            density: Some(160),
            ..Default::default()
        })
        .collect();
    sdr
}

/// The configuration index the car side starts the video with, when the car accepts
/// `accepted` (in that order) of the configurations in `sdr`.
fn started_index(
    config: &AgentConfig,
    sdr: &aap::ServiceDiscoveryResponse,
    accepted: &[u32],
) -> u32 {
    let mut car = CarSide::new(config);
    car.on_authenticated();
    car.on_message(sdr_message(sdr));
    car.on_message(open_ok(ch::VIDEO));
    let cfg = aap::Config {
        status: aap::config::Status::Ready as i32,
        max_unacked: Some(4),
        configuration_indices: accepted.to_vec(),
    };
    car.on_message(Message::proto(ch::VIDEO, MEDIA_CONFIG, &cfg));
    let ev = car.on_message(focus(PROJECTED));
    let start = starts(&ev)[0].configuration_index;
    assert_eq!(car.video().map(|v| v.config_index), Some(start));
    start
}

fn limited(max_video_lines: u32) -> AgentConfig {
    AgentConfig {
        max_video_lines,
        ..config()
    }
}

#[test]
fn prefers_720p_among_the_configurations_the_car_accepts() {
    assert_eq!(config().max_video_lines, 720);
    assert_eq!(
        started_index(&config(), &three_resolutions(), &[0, 1, 2]),
        1
    );
}

#[test]
fn takes_the_largest_configuration_within_the_limit() {
    assert_eq!(
        started_index(&limited(1080), &three_resolutions(), &[2, 1, 0]),
        0
    );
    assert_eq!(
        started_index(&limited(1000), &three_resolutions(), &[2, 0, 1]),
        1
    );
}

#[test]
fn takes_the_smallest_configuration_when_all_exceed_the_limit() {
    assert_eq!(
        started_index(&limited(360), &three_resolutions(), &[0, 1, 2]),
        2
    );
}

#[test]
fn keeps_the_only_configuration_the_car_accepts() {
    assert_eq!(started_index(&config(), &three_resolutions(), &[0]), 0);
}

#[test]
fn measures_portrait_configurations_by_their_shorter_side() {
    use aap::VideoCodecResolutionType as R;
    let sdr = with_video_configs(&[R::Video1080x1920, R::Video720x1280]);
    assert_eq!(started_index(&config(), &sdr, &[0, 1]), 1);
}

#[test]
fn ignores_accepted_indices_the_car_never_offered() {
    // Index 9 does not exist: the choice falls on the offered ones.
    assert_eq!(
        started_index(&config(), &three_resolutions(), &[9, 0, 1]),
        1
    );
}

fn focus_requests(events: &[CarEvent]) -> Vec<aap::VideoFocusRequestNotification> {
    sends(events)
        .into_iter()
        .filter(|m| m.id == VIDEO_FOCUS_REQUEST)
        .map(|m| {
            assert_eq!(m.channel, ch::VIDEO);
            assert!(!m.control, "a media message, not a control message");
            m.decode().expect("VIDEO_FOCUS_REQUEST body")
        })
        .collect()
}

#[test]
fn requests_projected_focus_after_config() {
    let mut car = discovered();
    car.on_message(open_ok(ch::VIDEO));
    let ev = car.on_message(car_config(ch::VIDEO, 4, 0));
    let requests = focus_requests(&ev);
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].mode, Some(PROJECTED));
    assert_eq!(
        requests[0].reason,
        Some(aap::VideoFocusReason::Unknown as i32)
    );
    assert!(starts(&ev).is_empty());

    // The car keeps its own screen for now: no second request.
    let ev = car.on_message(focus(NATIVE));
    assert!(focus_requests(&ev).is_empty());
    let ev = car.on_message(focus(PROJECTED));
    assert_eq!(starts(&ev).len(), 1);
    assert!(focus_requests(&ev).is_empty());
}

#[test]
fn projected_without_input_focus_counts_as_projected() {
    let no_input = aap::VideoFocusMode::VideoFocusProjectedNoInputFocus as i32;
    let mut car = discovered();
    car.on_message(open_ok(ch::VIDEO));
    car.on_message(car_config(ch::VIDEO, 4, 0));
    let ev = car.on_message(focus(no_input));
    assert_eq!(starts(&ev).len(), 1);
    assert!(ev.iter().any(|e| matches!(e, CarEvent::VideoReady(_))));
    car.on_message(focus(NATIVE));
    let ev = car.on_message(focus(no_input));
    assert_eq!(ev, vec![CarEvent::VideoFocus { projected: true }]);
}

#[test]
fn focus_before_config_starts_on_config() {
    let mut car = discovered();
    car.on_message(open_ok(ch::VIDEO));
    let ev = car.on_message(focus(PROJECTED));
    assert!(starts(&ev).is_empty());
    let ev = car.on_message(car_config(ch::VIDEO, 4, 0));
    assert_eq!(starts(&ev).len(), 1);
    assert!(ev.iter().any(|e| matches!(e, CarEvent::VideoReady(_))));
}

#[test]
fn config_wait_holds_until_ready() {
    let mut car = discovered();
    car.on_message(open_ok(ch::VIDEO));
    let wait = aap::Config {
        status: aap::config::Status::Wait as i32,
        max_unacked: Some(4),
        configuration_indices: vec![0],
    };
    car.on_message(Message::proto(ch::VIDEO, MEDIA_CONFIG, &wait));
    let ev = car.on_message(focus(PROJECTED));
    assert!(starts(&ev).is_empty(), "a waiting car is not configured");
    let ev = car.on_message(car_config(ch::VIDEO, 4, 0));
    assert_eq!(starts(&ev).len(), 1);
}

#[test]
fn focus_changes_after_start_do_not_restart_video() {
    let mut car = video_started(4);
    let ev = car.on_message(focus(NATIVE));
    assert_eq!(ev, vec![CarEvent::VideoFocus { projected: false }]);
    let ev = car.on_message(focus(PROJECTED));
    assert_eq!(ev, vec![CarEvent::VideoFocus { projected: true }]);
    assert_eq!(car.video().map(|v| v.width), Some(1280));

    // A new CONFIG is a new negotiation: the next projected focus starts again.
    let ev = car.on_message(car_config(ch::VIDEO, 2, 0));
    let ev2 = car.on_message(focus(PROJECTED));
    let all: Vec<CarEvent> = ev.into_iter().chain(ev2).collect();
    assert_eq!(starts(&all).len(), 1);
    assert_eq!(
        all.iter()
            .filter(|e| matches!(e, CarEvent::VideoReady(_)))
            .count(),
        1
    );
}

#[test]
fn acks_release_video_window() {
    let mut car = video_started(1);
    assert_eq!(
        car.push_media(ch::VIDEO, unit(&[0, 0, 0, 1, 0x67], false, true)),
        PushOutcome::Queued
    );
    assert_eq!(
        car.push_media(ch::VIDEO, unit(&[0, 0, 0, 1, 0x65], true, false)),
        PushOutcome::Queued
    );
    let out = car.drain(1_000);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].channel, ch::VIDEO);
    assert_eq!(out[0].id, MEDIA_CODEC_CONFIG);
    assert_eq!(out[0].body, vec![0, 0, 0, 1, 0x67]);
    assert!(car.drain(2_000).is_empty(), "window 1: wait for the ACK");

    assert!(car.on_message(ack(ch::VIDEO, 1)).is_empty());
    let out = car.drain(3_000);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].id, MEDIA_DATA);
    let payload = MediaPayload::parse(out[0].id, &out[0].body).unwrap();
    assert_eq!(payload.timestamp_us, Some(3_000));
    assert_eq!(payload.data, vec![0, 0, 0, 1, 0x65]);
}

#[test]
fn reset_video_drops_queued_units() {
    let mut car = video_started(1);
    car.push_media(ch::VIDEO, unit(&[1], true, false));
    car.push_media(ch::VIDEO, unit(&[2], false, false));
    assert_eq!(car.drain(0).len(), 1);
    car.reset_video();
    car.on_message(ack(ch::VIDEO, 1));
    assert!(car.drain(0).is_empty());
}

#[test]
fn units_for_unstarted_or_unknown_channels_are_dropped() {
    let mut car = discovered();
    car.on_message(open_ok(ch::VIDEO));
    car.on_message(car_config(ch::VIDEO, 4, 0));
    assert_eq!(
        car.push_media(ch::VIDEO, unit(&[1], true, false)),
        PushOutcome::Dropped
    );
    assert_eq!(
        car.push_media(200, unit(&[1], true, false)),
        PushOutcome::Dropped
    );
    assert_eq!(
        car.push_media(ch::INPUT, unit(&[1], true, false)),
        PushOutcome::Dropped
    );
    assert!(car.drain(0).is_empty());
}

#[test]
fn audio_starts_only_when_asked() {
    let mut car = discovered();
    let ev = car.on_message(open_ok(ch::AUDIO_MEDIA));
    let setup: aap::Setup = sends(&ev)[0].decode().unwrap();
    assert_eq!(setup.r#type, aap::MediaCodecType::MediaCodecAudioPcm as i32);

    let ev = car.on_message(car_config(ch::AUDIO_MEDIA, 2, 0));
    assert_eq!(
        ev,
        vec![CarEvent::AudioReady {
            channel: ch::AUDIO_MEDIA
        }]
    );
    assert_eq!(
        car.push_media(ch::AUDIO_MEDIA, unit(&[9; 4], false, false)),
        PushOutcome::Dropped
    );

    let out = car.start_audio(ch::AUDIO_MEDIA);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].id, MEDIA_START);
    let start: aap::Start = out[0].decode().unwrap();
    assert_eq!(start.session_id, 1);
    assert_eq!(start.configuration_index, 0);
    assert!(
        car.start_audio(ch::AUDIO_MEDIA).is_empty(),
        "already started"
    );

    car.push_media(ch::AUDIO_MEDIA, unit(&[9; 4], false, false));
    let out = car.drain(42);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].channel, ch::AUDIO_MEDIA);
    assert_eq!(out[0].body, MediaPayload::encode_data(42, &[9; 4]));

    let out = car.stop_audio(ch::AUDIO_MEDIA);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].id, MEDIA_STOP);
    assert!(
        car.stop_audio(ch::AUDIO_MEDIA).is_empty(),
        "already stopped"
    );
    assert!(
        car.start_audio(ch::VIDEO).is_empty(),
        "not an audio channel"
    );
}

#[test]
fn start_audio_before_config_does_nothing() {
    let mut car = discovered();
    car.on_message(open_ok(ch::AUDIO_GUIDANCE));
    assert!(car.start_audio(ch::AUDIO_GUIDANCE).is_empty());
}

#[test]
fn requests_every_offered_sensor() {
    let mut car = discovered();
    let ev = car.on_message(open_ok(ch::SENSOR));
    let requested: BTreeSet<i32> = sends(&ev)
        .into_iter()
        .map(|m| {
            assert_eq!((m.channel, m.id), (ch::SENSOR, SENSOR_REQUEST));
            m.decode::<aap::SensorRequest>().unwrap().r#type
        })
        .collect();
    let offered: BTreeSet<i32> = [
        aap::SensorType::SensorDrivingStatusData as i32,
        aap::SensorType::SensorNightMode as i32,
    ]
    .into();
    assert_eq!(requested, offered);
    assert_eq!(sends(&ev).len(), 2);
}

#[test]
fn binds_car_keys() {
    let mut car = discovered();
    let ev = car.on_message(open_ok(ch::INPUT));
    let out = sends(&ev);
    assert_eq!(out.len(), 1);
    assert_eq!(
        (out[0].channel, out[0].id),
        (ch::INPUT, KEY_BINDING_REQUEST)
    );
    let req: aap::KeyBindingRequest = out[0].decode().unwrap();
    let expected: Vec<i32> = profile().input.keycodes.iter().map(|&k| k as i32).collect();
    assert_eq!(req.keycodes, expected);
    assert_eq!(car.touch_size(), Some((1280, 720)));
}

#[test]
fn sensor_batches_and_input_reports_become_events() {
    let mut car = discovered();
    let batch = aap::SensorBatch {
        night_mode_data: vec![aap::NightModeData {
            night_mode: Some(true),
        }],
        ..Default::default()
    };
    let ev = car.on_message(Message::proto(ch::SENSOR, SENSOR_BATCH, &batch));
    assert_eq!(ev, vec![CarEvent::Sensors(batch)]);

    let report = aap::InputReport {
        timestamp: 5,
        key_event: Some(aap::KeyEvent {
            keys: vec![aap::key_event::Key {
                keycode: 3,
                down: true,
                metastate: 0,
                longpress: None,
            }],
        }),
        ..Default::default()
    };
    let ev = car.on_message(Message::proto(ch::INPUT, INPUT_REPORT, &report));
    assert_eq!(ev, vec![CarEvent::Input(report)]);
}

#[test]
fn answers_car_ping() {
    let mut car = discovered();
    let req = aap::PingRequest {
        timestamp: 123_456,
        bug_report: None,
        data: None,
    };
    let ev = car.on_message(Message::proto(0, PING_REQUEST, &req));
    let out = sends(&ev);
    assert_eq!(out.len(), 1);
    assert_eq!((out[0].channel, out[0].id), (0, PING_RESPONSE));
    let resp: aap::PingResponse = out[0].decode().unwrap();
    assert_eq!(resp.timestamp, 123_456);
}

#[test]
fn ping_builds_a_request() {
    let mut car = discovered();
    let m = car.ping(987_654);
    assert_eq!((m.channel, m.id, m.control), (0, PING_REQUEST, false));
    let req: aap::PingRequest = m.decode().unwrap();
    assert_eq!(req.timestamp, 987_654);
}

#[test]
fn car_ping_response_is_silent() {
    let mut car = discovered();
    let resp = aap::PingResponse {
        timestamp: 987_654,
        data: None,
    };
    assert!(
        car.on_message(Message::proto(0, PING_RESPONSE, &resp))
            .is_empty()
    );
    // Not even a malformed answer is worth an error.
    assert!(
        car.on_message(Message::raw(0, PING_RESPONSE, vec![0xff]))
            .is_empty()
    );
}

#[test]
fn car_byebye_is_answered() {
    let mut car = discovered();
    let req = aap::ByeByeRequest {
        reason: aap::ByeByeReason::UserSelection as i32,
    };
    let ev = car.on_message(Message::proto(0, BYEBYE_REQUEST, &req));
    assert_eq!(sends(&ev).len(), 1);
    assert_eq!(sends(&ev)[0].id, BYEBYE_RESPONSE);
    assert!(ev.contains(&CarEvent::ByeBye));
    let resp = Message::proto(0, BYEBYE_RESPONSE, &aap::ByeByeResponse::default());
    assert_eq!(car.on_message(resp), vec![CarEvent::ByeBye]);
}

#[test]
fn car_answers_to_bindings_and_sensors_stay_with_the_agent() {
    let mut car = discovered();
    let ok_keys = aap::KeyBindingResponse { status: 0 };
    let ok_sensor = aap::SensorResponse {
        status: aap::MessageStatus::StatusSuccess as i32,
    };
    assert!(
        car.on_message(Message::proto(ch::INPUT, KEY_BINDING_RESPONSE, &ok_keys))
            .is_empty()
    );
    assert!(
        car.on_message(Message::proto(ch::SENSOR, SENSOR_RESPONSE, &ok_sensor))
            .is_empty()
    );

    let bad_keys = aap::KeyBindingResponse { status: -1 };
    let ev = car.on_message(Message::proto(ch::INPUT, KEY_BINDING_RESPONSE, &bad_keys));
    assert_eq!(errors(&ev), vec![(ch::INPUT, KEY_BINDING_RESPONSE)]);
    let bad_sensor = aap::SensorResponse {
        status: aap::MessageStatus::StatusInvalidSensor as i32,
    };
    let ev = car.on_message(Message::proto(ch::SENSOR, SENSOR_RESPONSE, &bad_sensor));
    assert_eq!(errors(&ev), vec![(ch::SENSOR, SENSOR_RESPONSE)]);
}

#[test]
fn relay_messages_go_to_phone_unchanged() {
    let mut car = discovered();
    let unknown = Message::raw(200, 0x1234, vec![0xde, 0xad, 0xbe, 0xef]).control();
    assert_eq!(
        car.on_message(unknown.clone()),
        vec![CarEvent::ForPhone(unknown)]
    );
    let mic = Message::raw(ch::MIC, MIC_RESPONSE, vec![8, 0, 16, 1]);
    assert_eq!(car.on_message(mic.clone()), vec![CarEvent::ForPhone(mic)]);
    let nav = Message::raw(ch::NAV_STATUS, 0x8001, vec![1, 2, 3]);
    assert_eq!(car.on_message(nav.clone()), vec![CarEvent::ForPhone(nav)]);
    for id in [
        AUDIO_FOCUS_NOTIFICATION,
        NAV_FOCUS_NOTIFICATION,
        VOICE_SESSION_NOTIFICATION,
        0x7777,
    ] {
        let m = Message::raw(0, id, vec![8, 1]);
        assert_eq!(car.on_message(m.clone()), vec![CarEvent::ForPhone(m)]);
    }
    // Unknown messages on the agent's own channels are relayed too.
    let odd = Message::raw(ch::VIDEO, 0x8042, vec![5]);
    assert_eq!(car.on_message(odd.clone()), vec![CarEvent::ForPhone(odd)]);
}

#[test]
fn relay_channel_opens_answer_to_phone() {
    let mut car = discovered();
    let ev = car.open_for_phone(ch::MIC);
    let out = sends(&ev);
    assert_eq!(out.len(), 1);
    assert_eq!((out[0].channel, out[0].id), (ch::MIC, CHANNEL_OPEN_REQUEST));
    assert!(out[0].control);
    let req: aap::ChannelOpenRequest = out[0].decode().unwrap();
    assert_eq!(req.service_id, i32::from(ch::MIC));

    let answer = open_ok(ch::MIC);
    assert_eq!(
        car.on_message(answer.clone()),
        vec![CarEvent::ForPhone(answer)]
    );
}

#[test]
fn open_for_phone_refuses_agent_channels() {
    let mut car = discovered();
    let ev = car.open_for_phone(ch::VIDEO);
    assert!(sends(&ev).is_empty());
    assert_eq!(errors(&ev), vec![(ch::VIDEO, CHANNEL_OPEN_REQUEST)]);
}

#[test]
fn refused_open_is_an_error() {
    let mut car = discovered();
    let resp = aap::ChannelOpenResponse {
        status: aap::MessageStatus::StatusInvalidChannel as i32,
    };
    let ev = car.on_message(Message::proto(ch::VIDEO, CHANNEL_OPEN_RESPONSE, &resp).control());
    assert!(sends(&ev).is_empty());
    assert_eq!(errors(&ev), vec![(ch::VIDEO, CHANNEL_OPEN_RESPONSE)]);
}

#[test]
fn malformed_config_is_an_error_not_a_panic() {
    let mut car = discovered();
    car.on_message(open_ok(ch::VIDEO));
    let ev = car.on_message(Message::raw(ch::VIDEO, MEDIA_CONFIG, vec![0x08]));
    assert_eq!(errors(&ev), vec![(ch::VIDEO, MEDIA_CONFIG)]);
    // The session goes on.
    car.on_message(car_config(ch::VIDEO, 4, 0));
    let ev = car.on_message(focus(PROJECTED));
    assert_eq!(starts(&ev).len(), 1);
}

#[test]
fn malformed_bodies_are_errors() {
    let garbage = vec![0xff];
    let cases = [
        (0, SERVICE_DISCOVERY_RESPONSE),
        (0, PING_REQUEST),
        (0, BYEBYE_REQUEST),
        (ch::VIDEO, CHANNEL_OPEN_RESPONSE),
        (ch::VIDEO, VIDEO_FOCUS_NOTIFICATION),
        (ch::VIDEO, MEDIA_ACK),
        (ch::AUDIO_MEDIA, MEDIA_CONFIG),
        (ch::SENSOR, SENSOR_BATCH),
        (ch::INPUT, INPUT_REPORT),
    ];
    for (channel, id) in cases {
        let mut car = if channel == 0 && id == SERVICE_DISCOVERY_RESPONSE {
            CarSide::new(&config())
        } else {
            discovered()
        };
        let ev = car.on_message(Message::raw(channel, id, garbage.clone()));
        assert_eq!(
            errors(&ev),
            vec![(channel, id)],
            "channel {channel} id {id:#x}"
        );
        assert!(sends(&ev).is_empty());
    }
}

#[test]
fn second_discovery_response_is_an_error() {
    let mut car = discovered();
    let ev = car.on_message(sdr_message(&car_sdr()));
    assert_eq!(errors(&ev), vec![(0, SERVICE_DISCOVERY_RESPONSE)]);
    assert!(sends(&ev).is_empty());
}

#[test]
fn messages_before_discovery_are_relayed() {
    let mut car = CarSide::new(&config());
    let m = Message::raw(ch::VIDEO, MEDIA_CONFIG, vec![8, 2]);
    assert_eq!(car.on_message(m.clone()), vec![CarEvent::ForPhone(m)]);
    assert_eq!(car.sdr(), None);
    assert_eq!(car.touch_size(), None);
}
