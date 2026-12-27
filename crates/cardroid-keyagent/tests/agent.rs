mod common;

use std::sync::OnceLock;
use std::time::Duration;

use cardroid_headunit::channels::{ch, service_discovery_response};
use cardroid_headunit::profile::CarProfile;
use cardroid_keyagent::agent::{Action, Agent, AgentEvent, Peer};
use cardroid_keyagent::screens::{Screen, ScreenKind, ScreenSet};
use cardroid_keyagent::side::{ControlCode, Pointer, SideMsg, StreamOffer, TouchKind};
use cardroid_keyagent::{AgentConfig, Mode};
use cardroid_protocol::aap::{self, PointerAction};
use cardroid_protocol::ids::*;
use cardroid_protocol::message::{MediaPayload, Message};
use common::*;

/// The side's codec configuration and frames, distinct from the phone's.
const SIDE_CONFIG: &[u8] = &[
    0, 0, 0, 1, 0x67, 0x64, 0x00, 0x28, 0, 0, 0, 1, 0x68, 0xee, 0x3c,
];
const SIDE_IDR: &[u8] = &[0, 0, 0, 1, 0x65, 0xb8, 0x40];
const SIDE_P: &[u8] = &[0, 0, 0, 1, 0x41, 0xe2, 0x01];
/// Markers that tell the screens apart.
const WAITING: u8 = b'W';
const PAUSED: u8 = b'P';
const STARTING: u8 = b'S';
const T0: Duration = Duration::ZERO;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// The synthetic 1280x720 still (codec configuration, IDR), encoded once.
fn clip() -> &'static (Vec<u8>, Vec<u8>) {
    static CLIP: OnceLock<(Vec<u8>, Vec<u8>)> = OnceLock::new();
    CLIP.get_or_init(|| {
        let clip = cardroid_fakephone::synthetic_clip(1280, 720, 1);
        (clip[0].clone(), clip[1].clone())
    })
}

fn still_frame() -> Vec<u8> {
    clip().1.clone()
}

/// A still for the generic car; a filler NAL unit (decoders skip it) carries `marker`.
fn screen(marker: u8) -> Screen {
    let (config, idr) = clip();
    let mut codec_config = config.clone();
    codec_config.extend_from_slice(&[0, 0, 0, 1, 0x0c, marker, 0xff, 0x80]);
    Screen {
        fps: 10,
        codec_config,
        frames: vec![idr.clone()],
    }
}

fn screen_config(marker: u8) -> Vec<u8> {
    screen(marker).codec_config
}

fn screens() -> ScreenSet {
    let mut set = ScreenSet::new();
    set.insert(ScreenKind::Waiting, 1280, 720, false, screen(WAITING));
    set.insert(ScreenKind::Paused, 1280, 720, false, screen(PAUSED));
    set.insert(ScreenKind::Starting, 1280, 720, false, screen(STARTING));
    set
}

fn config() -> AgentConfig {
    AgentConfig {
        phone_name: "Test Phone".into(),
        ..AgentConfig::default()
    }
}

fn passenger() -> AgentConfig {
    AgentConfig {
        video_while_driving: true,
        ..config()
    }
}

fn new_agent() -> Agent {
    Agent::new(config(), screens())
}

fn to_car(actions: &[Action]) -> Vec<&Message> {
    actions
        .iter()
        .filter_map(|a| match a {
            Action::ToCar(m) => Some(m),
            _ => None,
        })
        .collect()
}

fn to_phone(actions: &[Action]) -> Vec<&Message> {
    actions
        .iter()
        .filter_map(|a| match a {
            Action::ToPhone(m) => Some(m),
            _ => None,
        })
        .collect()
}

fn to_side(actions: &[Action]) -> Vec<&SideMsg> {
    actions
        .iter()
        .filter_map(|a| match a {
            Action::ToSide(m) => Some(m),
            _ => None,
        })
        .collect()
}

fn events(actions: &[Action]) -> Vec<&AgentEvent> {
    actions
        .iter()
        .filter_map(|a| match a {
            Action::Event(e) => Some(e),
            _ => None,
        })
        .collect()
}

fn errors(actions: &[Action]) -> Vec<(Peer, u8, u16)> {
    events(actions)
        .into_iter()
        .filter_map(|e| match e {
            AgentEvent::Error {
                from, channel, id, ..
            } => Some((*from, *channel, *id)),
            _ => None,
        })
        .collect()
}

/// Media the car receives on `channel`, in order: `(codec config, data)`.
fn car_media(actions: &[Action], channel: u8) -> Vec<(bool, Vec<u8>)> {
    to_car(actions)
        .into_iter()
        .filter(|m| m.channel == channel && matches!(m.id, MEDIA_CODEC_CONFIG | MEDIA_DATA))
        .map(|m| {
            let payload = MediaPayload::parse(m.id, &m.body).expect("media body");
            (m.id == MEDIA_CODEC_CONFIG, payload.data)
        })
        .collect()
}

fn car_video(actions: &[Action]) -> Vec<(bool, Vec<u8>)> {
    car_media(actions, ch::VIDEO)
}

fn car_audio(actions: &[Action]) -> Vec<Vec<u8>> {
    car_media(actions, ch::AUDIO_MEDIA)
        .into_iter()
        .map(|(_, data)| data)
        .collect()
}

/// Ids of the messages the car receives on `channel`.
fn car_ids(actions: &[Action], channel: u8) -> Vec<u16> {
    to_car(actions)
        .into_iter()
        .filter(|m| m.channel == channel)
        .map(|m| m.id)
        .collect()
}

/// The video focus modes sent to the phone.
fn phone_focus(actions: &[Action]) -> Vec<i32> {
    to_phone(actions)
        .into_iter()
        .filter(|m| m.id == VIDEO_FOCUS_NOTIFICATION)
        .map(|m| {
            m.decode::<aap::VideoFocusNotification>()
                .unwrap()
                .focus
                .unwrap()
        })
        .collect()
}

fn acks_to_phone(actions: &[Action]) -> usize {
    to_phone(actions)
        .iter()
        .filter(|m| m.id == MEDIA_ACK)
        .count()
}

/// The car authenticates and sends its discovery response.
fn car_discovered(agent: &mut Agent, sdr: &aap::ServiceDiscoveryResponse) -> Vec<Action> {
    let mut out = agent.on_car_authenticated(T0);
    out.extend(agent.on_car_message(sdr_message(sdr), T0));
    out
}

/// The car opens its channels and starts its video with a deep window.
fn car_video_starts(agent: &mut Agent) -> Vec<Action> {
    car_video_starts_with(agent, &[0])
}

/// The same, with the car accepting the video configurations `accepted`.
fn car_video_starts_with(agent: &mut Agent, accepted: &[u32]) -> Vec<Action> {
    let mut out = Vec::new();
    for c in [
        ch::SENSOR,
        ch::VIDEO,
        ch::INPUT,
        ch::AUDIO_MEDIA,
        ch::AUDIO_GUIDANCE,
        ch::AUDIO_SYSTEM,
    ] {
        out.extend(agent.on_car_message(open_ok(c), T0));
    }
    for c in [ch::AUDIO_MEDIA, ch::AUDIO_GUIDANCE, ch::AUDIO_SYSTEM] {
        out.extend(agent.on_car_message(car_config(c, 10, 0), T0));
    }
    let video = aap::Config {
        status: aap::config::Status::Ready as i32,
        max_unacked: Some(32),
        configuration_indices: accepted.to_vec(),
    };
    out.extend(agent.on_car_message(Message::proto(ch::VIDEO, MEDIA_CONFIG, &video), T0));
    out.extend(agent.on_car_message(focus(PROJECTED), T0));
    out
}

fn car_ready(agent: &mut Agent) -> Vec<Action> {
    let mut out = car_discovered(agent, &car_sdr());
    out.extend(car_video_starts(agent));
    out
}

/// A phone connects, is answered and starts its video (no frames yet).
fn phone_joins(agent: &mut Agent, now: Duration) -> Vec<Action> {
    let mut out = agent.on_phone_authenticated(now);
    for m in [
        discovery_request(),
        open(ch::VIDEO),
        setup(ch::VIDEO, H264),
        start(ch::VIDEO, 1),
    ] {
        out.extend(agent.on_phone_message(m, now));
    }
    out
}

fn phone_config(agent: &mut Agent, now: Duration) -> Vec<Action> {
    let m = Message::raw(ch::VIDEO, MEDIA_CODEC_CONFIG, SPS_PPS.to_vec());
    agent.on_phone_message(m, now)
}

fn phone_frame(agent: &mut Agent, bytes: &[u8], now: Duration) -> Vec<Action> {
    agent.on_phone_message(data(ch::VIDEO, 0, bytes), now)
}

/// The phone opens the media audio channel and starts it.
fn phone_media_audio(agent: &mut Agent) -> Vec<Action> {
    let mut out = Vec::new();
    for m in [
        open(ch::AUDIO_MEDIA),
        setup(ch::AUDIO_MEDIA, PCM),
        start(ch::AUDIO_MEDIA, 2),
    ] {
        out.extend(agent.on_phone_message(m, T0));
    }
    out
}

fn side_video(codec_config: bool, keyframe: bool, data: &[u8]) -> SideMsg {
    SideMsg::Video {
        timestamp_us: 0,
        keyframe,
        codec_config,
        data: data.to_vec(),
    }
}

fn control(code: ControlCode) -> SideMsg {
    SideMsg::Control(code)
}

fn sensors(batch: &aap::SensorBatch) -> Message {
    Message::proto(ch::SENSOR, SENSOR_BATCH, batch)
}

fn status_batch(status: i32) -> aap::SensorBatch {
    aap::SensorBatch {
        driving_status_data: vec![aap::DrivingStatusData { status }],
        ..Default::default()
    }
}

fn night_batch(night: bool) -> aap::SensorBatch {
    aap::SensorBatch {
        night_mode_data: vec![aap::NightModeData {
            night_mode: Some(night),
        }],
        ..Default::default()
    }
}

fn driving_status(status: i32) -> Message {
    sensors(&status_batch(status))
}

/// Car ready and parked, the phone streaming, the side connected: Normal mode.
fn normal_with_side(agent: &mut Agent) -> Vec<Action> {
    let mut out = car_ready(agent);
    out.extend(agent.on_car_message(driving_status(0), T0));
    out.extend(phone_joins(agent, T0));
    out.extend(phone_config(agent, T0));
    out.extend(phone_frame(agent, IDR, T0));
    out.extend(agent.on_side_connected(T0));
    out
}

#[test]
fn a_companion_that_asks_learns_the_part_of_the_video_the_car_shows() {
    let mut agent = new_agent();
    let out = normal_with_side(&mut agent);
    let area = |out: &[Action]| {
        out.iter()
            .filter_map(|a| match a {
                Action::ToSide(SideMsg::VideoArea {
                    left,
                    top,
                    right,
                    bottom,
                }) => Some([*left, *top, *right, *bottom]),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert!(area(&out).is_empty(), "only to a companion that asks");
    let out = agent.on_side_message(SideMsg::AreaRequest, T0);
    let video = agent.offer().expect("welcomed");
    let (w, h) = (
        u16::try_from(video.width).unwrap(),
        u16::try_from(video.height).unwrap(),
    );
    assert_eq!(
        area(&out),
        vec![[0, 0, w, h]],
        "the whole video: the car has no margins"
    );
}

/// Then the side mirrors: StartMirror, its codec configuration and a keyframe.
fn mirroring(agent: &mut Agent) -> Vec<Action> {
    let mut out = normal_with_side(agent);
    out.extend(agent.on_side_message(control(ControlCode::StartMirror), T0));
    out.extend(agent.on_side_message(side_video(true, false, SIDE_CONFIG), T0));
    out.extend(agent.on_side_message(side_video(false, true, SIDE_IDR), T0));
    assert_eq!(agent.mode(), Mode::Mirror);
    out
}

fn pointer(id: u32, x: u32, y: u32) -> aap::touch_event::Pointer {
    aap::touch_event::Pointer {
        x,
        y,
        pointer_id: id,
    }
}

fn touch(action: PointerAction, x: u32, y: u32, ts: u64) -> aap::InputReport {
    aap::InputReport {
        timestamp: ts,
        touch_event: Some(aap::TouchEvent {
            pointer_data: vec![pointer(0, x, y)],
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

fn input(report: &aap::InputReport) -> Message {
    Message::proto(ch::INPUT, INPUT_REPORT, report)
}

fn input_reports_to_phone(actions: &[Action]) -> Vec<aap::InputReport> {
    to_phone(actions)
        .into_iter()
        .filter(|m| m.id == INPUT_REPORT)
        .map(|m| {
            assert_eq!(m.channel, ch::INPUT);
            m.decode().unwrap()
        })
        .collect()
}

#[test]
fn waiting_screen_after_car_ready() {
    let mut agent = new_agent();
    let out = car_ready(&mut agent);
    assert!(events(&out).contains(&&AgentEvent::CarReady {
        width: 1280,
        height: 720,
        fps: 60
    }));
    assert_eq!(
        car_video(&out),
        vec![(true, screen_config(WAITING)), (false, still_frame())]
    );

    // A still is sent again once per second, stamped with the agent clock.
    assert!(car_video(&agent.on_tick(ms(500))).is_empty());
    assert!(car_video(&agent.on_tick(ms(980))).is_empty());
    let out = agent.on_tick(ms(1000));
    assert_eq!(car_video(&out), vec![(false, still_frame())]);
    let frame = to_car(&out)
        .into_iter()
        .find(|m| m.id == MEDIA_DATA)
        .unwrap();
    let payload = MediaPayload::parse(frame.id, &frame.body).unwrap();
    assert_eq!(payload.timestamp_us, Some(1_000_000));
    assert!(car_video(&agent.on_tick(ms(1020))).is_empty());
    assert_eq!(
        car_video(&agent.on_tick(ms(2000))),
        vec![(false, still_frame())]
    );
}

#[test]
fn animated_screen_is_paced_at_its_fps() {
    let animation = Screen {
        fps: 10,
        codec_config: SPS_PPS.to_vec(),
        frames: vec![IDR.to_vec(), P_SLICE.to_vec(), vec![0, 0, 0, 1, 0x41, 7]],
    };
    let mut set = ScreenSet::new();
    set.insert(ScreenKind::Waiting, 1280, 720, false, animation.clone());
    let mut agent = Agent::new(config(), set);
    let out = car_ready(&mut agent);
    assert_eq!(
        car_video(&out),
        vec![(true, SPS_PPS.to_vec()), (false, IDR.to_vec())]
    );
    assert!(car_video(&agent.on_tick(ms(60))).is_empty());
    let mut shown = Vec::new();
    for t in [100, 120, 200, 220, 300] {
        shown.extend(car_video(&agent.on_tick(ms(t))));
    }
    // Frame by frame at 10 fps, then the loop starts over with the keyframe.
    let frames: Vec<(bool, Vec<u8>)> = [1, 2, 0]
        .into_iter()
        .map(|i| (false, animation.frames[i].clone()))
        .collect();
    assert_eq!(shown, frames);
}

#[test]
fn phone_video_replaces_screen_with_config_first() {
    let mut agent = new_agent();
    car_ready(&mut agent);
    let out = phone_joins(&mut agent, T0);
    assert!(events(&out).contains(&&AgentEvent::PhoneConnected {
        device_name: "Pixel Test".into()
    }));
    assert!(
        car_video(&out).is_empty(),
        "no switch before the phone's codec configuration"
    );

    let out = phone_config(&mut agent, ms(100));
    assert_eq!(acks_to_phone(&out), 1);
    assert!(
        car_video(&out).is_empty(),
        "the configuration waits for its keyframe"
    );
    let out = phone_frame(&mut agent, IDR, ms(120));
    assert_eq!(
        car_video(&out),
        vec![(true, SPS_PPS.to_vec()), (false, IDR.to_vec())]
    );
    let out = phone_frame(&mut agent, P_SLICE, ms(140));
    assert_eq!(car_video(&out), vec![(false, P_SLICE.to_vec())]);
    // The screen is gone.
    assert!(car_video(&agent.on_tick(ms(3000))).is_empty());
}

#[test]
fn phone_discovery_held_until_car_answers() {
    let mut agent = new_agent();
    let mut out = agent.on_phone_authenticated(T0);
    out.extend(agent.on_phone_message(discovery_request(), T0));
    assert!(to_phone(&out).is_empty());

    // The car's discovery alone is not enough: the phone also needs the video
    // configuration the car picks.
    let out = car_discovered(&mut agent, &car_sdr());
    assert!(to_phone(&out).is_empty());

    let out = car_video_starts(&mut agent);
    let answers: Vec<&Message> = to_phone(&out)
        .into_iter()
        .filter(|m| m.id == SERVICE_DISCOVERY_RESPONSE)
        .collect();
    assert_eq!(answers.len(), 1);
    assert_eq!(answers[0].channel, 0);
    assert_eq!(
        answers[0]
            .decode::<aap::ServiceDiscoveryResponse>()
            .unwrap(),
        with_navigation_key(car_sdr())
    );
}

#[test]
fn touch_goes_to_phone_in_normal() {
    let mut agent = new_agent();
    car_ready(&mut agent);
    phone_joins(&mut agent, T0);
    let report = touch(PointerAction::ActionDown, 640, 360, 77);
    let out = agent.on_car_message(input(&report), ms(10));
    assert_eq!(input_reports_to_phone(&out), vec![report]);
    assert!(to_side(&out).is_empty());

    // In Normal a long Home press reaches the phone (the assistant), whole.
    let down = key(3, true, 78);
    let up = key(3, false, 79);
    let out = agent.on_car_message(input(&down), ms(20));
    assert_eq!(input_reports_to_phone(&out), vec![down]);
    agent.on_tick(ms(3000));
    let out = agent.on_car_message(input(&up), ms(3000));
    assert_eq!(input_reports_to_phone(&out), vec![up]);
    assert_eq!(agent.mode(), Mode::Normal);
}

#[test]
fn start_mirror_switches_to_side_after_codec_config() {
    let mut agent = new_agent();
    let out = normal_with_side(&mut agent);
    let offer = StreamOffer {
        width: 1280,
        height: 720,
        fps: 60,
        density: 160,
        profile_idc: 66,
        level_idc: 32,
        max_bitrate_kbps: 8000,
        audio_sample_rate: 48_000,
        audio_channels: 2,
    };
    assert!(to_side(&out).contains(&&SideMsg::Welcome {
        offer: offer.clone()
    }));
    assert_eq!(agent.offer(), Some(offer));

    let out = agent.on_side_message(control(ControlCode::StartMirror), ms(10));
    assert_eq!(agent.mode(), Mode::Mirror);
    assert!(events(&out).contains(&&AgentEvent::Mode(Mode::Mirror)));
    assert_eq!(phone_focus(&out), vec![NATIVE]);
    assert!(to_side(&out).contains(&&control(ControlCode::RequestKeyframe)));
    assert_eq!(
        car_video(&out),
        vec![(true, screen_config(STARTING)), (false, still_frame())],
        "no side picture yet: the starting screen"
    );

    // The phone's video is acknowledged but no longer shown.
    let out = phone_frame(&mut agent, IDR, ms(20));
    assert_eq!(acks_to_phone(&out), 1);
    assert!(car_video(&out).is_empty());

    let out = agent.on_side_message(side_video(true, false, SIDE_CONFIG), ms(30));
    assert!(car_video(&out).is_empty());
    let out = agent.on_side_message(side_video(false, true, SIDE_IDR), ms(40));
    assert_eq!(
        car_video(&out),
        vec![(true, SIDE_CONFIG.to_vec()), (false, SIDE_IDR.to_vec())]
    );
    let out = agent.on_side_message(side_video(false, false, SIDE_P), ms(50));
    assert_eq!(car_video(&out), vec![(false, SIDE_P.to_vec())]);
}

#[test]
fn side_video_before_codec_config_is_dropped() {
    // Before StartMirror nothing reaches the car, not even a codec configuration.
    let mut agent = new_agent();
    normal_with_side(&mut agent);
    for msg in [
        side_video(false, true, SIDE_IDR),
        side_video(true, false, SIDE_CONFIG),
        side_video(false, true, SIDE_IDR),
    ] {
        assert!(car_video(&agent.on_side_message(msg, ms(10))).is_empty());
    }
    assert_eq!(agent.mode(), Mode::Normal);
    // Mirror starts on the starting screen, then that configuration with the next keyframe.
    let out = agent.on_side_message(control(ControlCode::StartMirror), ms(20));
    assert_eq!(
        car_video(&out),
        vec![(true, screen_config(STARTING)), (false, still_frame())]
    );
    let out = agent.on_side_message(side_video(false, true, SIDE_IDR), ms(30));
    assert_eq!(
        car_video(&out),
        vec![(true, SIDE_CONFIG.to_vec()), (false, SIDE_IDR.to_vec())]
    );

    // In Mirror without a codec configuration the car keeps the starting screen.
    let mut agent = new_agent();
    normal_with_side(&mut agent);
    agent.on_side_message(control(ControlCode::StartMirror), ms(10));
    for msg in [
        side_video(false, true, SIDE_IDR),
        side_video(false, false, SIDE_P),
    ] {
        assert!(car_video(&agent.on_side_message(msg, ms(20))).is_empty());
    }
    assert_eq!(
        car_video(&agent.on_tick(ms(2000))),
        vec![(false, still_frame())],
        "the starting screen's still, repeated"
    );
    let out = agent.on_side_message(side_video(true, false, SIDE_CONFIG), ms(2100));
    assert!(car_video(&out).is_empty());
    let out = agent.on_side_message(side_video(false, true, SIDE_IDR), ms(2120));
    assert_eq!(
        car_video(&out),
        vec![(true, SIDE_CONFIG.to_vec()), (false, SIDE_IDR.to_vec())]
    );
}

/// Every codec configuration the car gets comes right before a frame: never two in a row.
fn assert_no_configs_in_a_row(units: &[(bool, Vec<u8>)]) {
    for (i, pair) in units.windows(2).enumerate() {
        assert!(
            !(pair[0].0 && pair[1].0),
            "codec configurations {i} and {} in a row, no frame between",
            i + 1
        );
    }
}

#[test]
fn the_mirror_starts_on_the_starting_screen_until_the_companions_picture() {
    // The mirror may start while the companion has nothing to stream (its helper down): the
    // car must still get a picture from the key meanwhile.
    let mut agent = new_agent();
    normal_with_side(&mut agent);
    let out = agent.on_side_message(control(ControlCode::StartMirror), ms(10));
    assert_eq!(agent.mode(), Mode::Mirror);
    assert_eq!(
        car_video(&out),
        vec![(true, screen_config(STARTING)), (false, still_frame())]
    );
    // The companion's configuration alone is no picture yet.
    let out = agent.on_side_message(side_video(true, false, SIDE_CONFIG), ms(30));
    assert!(car_video(&out).is_empty());
    let out = agent.on_side_message(side_video(false, true, SIDE_IDR), ms(40));
    assert_eq!(
        car_video(&out),
        vec![(true, SIDE_CONFIG.to_vec()), (false, SIDE_IDR.to_vec())]
    );
    let out = agent.on_side_message(side_video(false, false, SIDE_P), ms(50));
    assert_eq!(car_video(&out), vec![(false, SIDE_P.to_vec())]);
}

#[test]
fn a_mirror_with_no_picture_goes_back_to_android_auto() {
    let mut agent = new_agent();
    normal_with_side(&mut agent);
    agent.on_side_message(control(ControlCode::StartMirror), ms(10));
    let out = agent.on_tick(ms(4_990));
    assert_eq!(agent.mode(), Mode::Mirror);
    assert!(
        !events(&out)
            .iter()
            .any(|e| matches!(e, AgentEvent::Mode(_)))
    );

    let out = agent.on_tick(ms(5_010));
    assert_eq!(agent.mode(), Mode::Normal);
    assert!(events(&out).contains(&&AgentEvent::Mode(Mode::Normal)));
    assert_eq!(phone_focus(&out), vec![PROJECTED]);
    // Android Auto's picture comes back, its configuration right before its frame.
    let out = phone_frame(&mut agent, IDR, ms(5_050));
    assert_eq!(
        car_video(&out),
        vec![(true, SPS_PPS.to_vec()), (false, IDR.to_vec())]
    );
}

#[test]
fn a_mirror_with_its_picture_stays() {
    let mut agent = new_agent();
    mirroring(&mut agent);
    agent.on_side_message(side_video(false, false, SIDE_P), ms(100));
    agent.on_tick(ms(10_000));
    assert_eq!(agent.mode(), Mode::Mirror);
}

#[test]
fn a_mirror_started_again_waits_for_a_fresh_keyframe() {
    // The companion's configuration from the last mirror is no picture: its stream may be gone.
    let mut agent = new_agent();
    mirroring(&mut agent);
    agent.on_side_message(control(ControlCode::StopMirror), ms(100));
    let out = agent.on_side_message(control(ControlCode::StartMirror), ms(200));
    assert_eq!(
        car_video(&out),
        vec![(true, screen_config(STARTING)), (false, still_frame())]
    );
    let out = agent.on_side_message(side_video(false, false, SIDE_P), ms(210));
    assert!(car_video(&out).is_empty(), "no frame before a keyframe");
    let out = agent.on_side_message(side_video(false, true, SIDE_IDR), ms(220));
    assert_eq!(
        car_video(&out),
        vec![(true, SIDE_CONFIG.to_vec()), (false, SIDE_IDR.to_vec())]
    );
}

#[test]
fn the_car_never_gets_two_codec_configurations_in_a_row() {
    // At switches the agent could send the switch's stored configuration, then the source's own
    // a few milliseconds later, or a configuration for a source left before its first frame. The
    // vendor's firmware never does that, and some radios drop the key right after it.
    let mut agent = new_agent();
    let mut all = normal_with_side(&mut agent);
    all.extend(agent.on_side_message(control(ControlCode::StartMirror), ms(10)));
    all.extend(agent.on_side_message(side_video(true, false, SIDE_CONFIG), ms(20)));
    all.extend(agent.on_side_message(side_video(true, false, SIDE_CONFIG), ms(25)));
    all.extend(agent.on_side_message(side_video(false, true, SIDE_IDR), ms(30)));
    // The companion restarts its encoder: a configuration, then a keyframe.
    all.extend(agent.on_side_message(side_video(true, false, SIDE_CONFIG), ms(40)));
    all.extend(agent.on_side_message(side_video(false, true, SIDE_IDR), ms(50)));
    // Back to Android Auto, whose new configuration comes before its frame.
    all.extend(agent.on_side_message(control(ControlCode::StopMirror), ms(60)));
    all.extend(phone_config(&mut agent, ms(70)));
    all.extend(phone_frame(&mut agent, IDR, ms(80)));
    // To the mirror and straight back, before any frame.
    all.extend(agent.on_side_message(control(ControlCode::StartMirror), ms(90)));
    all.extend(agent.on_side_message(control(ControlCode::StopMirror), ms(95)));
    all.extend(phone_frame(&mut agent, IDR, ms(100)));
    let units = car_video(&all);
    assert_no_configs_in_a_row(&units);
    assert_eq!(units.last(), Some(&(false, IDR.to_vec())));
}

fn car_video_reports(actions: &[Action]) -> Vec<&AgentEvent> {
    events(actions)
        .into_iter()
        .filter(|e| matches!(e, AgentEvent::CarVideo { .. }))
        .collect()
}

#[test]
fn the_mirror_reports_the_cars_video_every_second_for_30_s() {
    // For the black box: when a car drops the key right after the mirror starts, the reports
    // say what the car was getting.
    let mut agent = new_agent();
    mirroring(&mut agent);
    agent.on_side_message(side_video(false, false, SIDE_P), ms(500));
    let out = agent.on_tick(ms(1_000));
    let still = still_frame().len();
    // Android Auto's keyframe of the same second counts too: its stream started the reports.
    assert_eq!(
        car_video_reports(&out),
        vec![&AgentEvent::CarVideo {
            frames: 4,
            bytes: (IDR.len() + still + SIDE_IDR.len() + SIDE_P.len()) as u64,
            largest: still as u32,
            dropped: 0,
        }]
    );
    // Nothing more within the second; then every second, quiet ones included.
    assert!(car_video_reports(&agent.on_tick(ms(1_500))).is_empty());
    let out = agent.on_tick(ms(2_000));
    assert_eq!(
        car_video_reports(&out),
        vec![&AgentEvent::CarVideo {
            frames: 0,
            bytes: 0,
            largest: 0,
            dropped: 0,
        }]
    );
    let mut reports = 2;
    for t in 3..=40 {
        reports += car_video_reports(&agent.on_tick(ms(t * 1_000))).len();
    }
    assert_eq!(reports, 30, "one a second for the first 30 s");
}

/// The car shows its own screen (`projected` false) or the projection again.
fn car_focus(projected: bool) -> Message {
    use aap::VideoFocusMode as F;
    let mode = if projected {
        F::VideoFocusProjected
    } else {
        F::VideoFocusNative
    };
    let n = aap::VideoFocusNotification {
        focus: Some(mode as i32),
        unsolicited: Some(true),
    };
    Message::proto(ch::VIDEO, VIDEO_FOCUS_NOTIFICATION, &n)
}

fn reports_until(agent: &mut Agent, from_s: u64, to_s: u64) -> usize {
    (from_s..=to_s)
        .map(|t| car_video_reports(&agent.on_tick(ms(t * 1_000))).len())
        .sum()
}

#[test]
fn android_auto_reports_the_cars_video_after_its_stream_starts_and_each_focus_change() {
    // A radio can leave Car Droid inside Android Auto too: the reports must run then as well,
    // not only after a switch to the mirror.
    let mut agent = new_agent();
    normal_with_side(&mut agent);
    assert_eq!(
        reports_until(&mut agent, 1, 40),
        30,
        "after the phone's stream started"
    );
    assert_eq!(
        reports_until(&mut agent, 41, 80),
        0,
        "quiet when nothing changes"
    );
    agent.on_car_message(car_focus(false), ms(80_500));
    assert_eq!(
        reports_until(&mut agent, 81, 120),
        30,
        "after the car's own screen"
    );
    agent.on_car_message(car_focus(true), ms(120_500));
    assert_eq!(
        reports_until(&mut agent, 121, 160),
        30,
        "after the projection again"
    );
}

#[test]
fn a_change_within_the_reports_extends_them() {
    let mut agent = new_agent();
    normal_with_side(&mut agent);
    assert_eq!(reports_until(&mut agent, 1, 20), 20);
    agent.on_car_message(car_focus(false), ms(20_500));
    // 30 s from the change, not from the stream's start.
    assert_eq!(reports_until(&mut agent, 21, 60), 30);
}

#[test]
fn the_reports_count_the_keys_own_screens() {
    // The starting screen repeats its still once a second until the companion's picture: a
    // report of zero frames then read as a car without a picture.
    let mut agent = new_agent();
    normal_with_side(&mut agent);
    agent.on_side_message(control(ControlCode::StartMirror), ms(500));
    agent.on_tick(ms(1_000));
    for t in 2..=5 {
        let out = agent.on_tick(ms(t * 1_000));
        let frames: u32 = car_video_reports(&out)
            .iter()
            .map(|e| match e {
                AgentEvent::CarVideo { frames, .. } => *frames,
                _ => 0,
            })
            .sum();
        let sent = car_video(&out).iter().filter(|(config, _)| !config).count();
        assert!(sent >= 1, "the still goes out at {t} s");
        // A tick reports the second before it, then sends what is due.
        if t >= 3 {
            assert!(frames >= 1, "and is counted in the next report ({t} s)");
        }
    }
}

#[test]
fn the_reports_count_the_frames_the_car_could_not_take() {
    // A radio slower than the phone: the pipe drops frames until the next keyframe.
    let mut agent = new_agent();
    normal_with_side(&mut agent);
    agent.on_tick(ms(1_000));
    let mut dropped_seen = 0;
    for i in 0..200u64 {
        agent.on_phone_message(
            data(ch::VIDEO, 0, &[0, 0, 0, 1, 0x41, 1, 2, 3]),
            ms(1_000 + i),
        );
    }
    for e in car_video_reports(&agent.on_tick(ms(2_000))) {
        if let AgentEvent::CarVideo { dropped, .. } = e {
            dropped_seen += dropped;
        }
    }
    assert!(dropped_seen > 0, "a car that takes nothing must show drops");
}

#[test]
fn a_very_large_frame_for_the_car_is_reported() {
    // A companion's keyframes can reach 135-185 KB at 800x480 (Android Auto's stay near 80 KB),
    // and a radio may leave the projection right after such frames.
    let mut agent = new_agent();
    mirroring(&mut agent);
    let mut big = SIDE_IDR.to_vec();
    big.resize(140_000, 0x55);
    let out = agent.on_side_message(side_video(false, true, &big), ms(100));
    assert!(events(&out).contains(&&AgentEvent::LargeFrame { bytes: 140_000 }));
    // At most one report every 10 s.
    let out = agent.on_side_message(side_video(false, true, &big), ms(5_000));
    assert!(
        !events(&out)
            .iter()
            .any(|e| matches!(e, AgentEvent::LargeFrame { .. }))
    );
    let out = agent.on_side_message(side_video(false, true, &big), ms(10_200));
    assert!(events(&out).contains(&&AgentEvent::LargeFrame { bytes: 140_000 }));
    // An ordinary frame says nothing.
    let mut ok = SIDE_IDR.to_vec();
    ok.resize(80_000, 0x55);
    let out = agent.on_side_message(side_video(false, true, &ok), ms(30_000));
    assert!(
        !events(&out)
            .iter()
            .any(|e| matches!(e, AgentEvent::LargeFrame { .. }))
    );
}

#[test]
fn touch_goes_to_side_in_mirror() {
    let mut agent = new_agent();
    mirroring(&mut agent);
    let report = aap::InputReport {
        timestamp: 4242,
        touch_event: Some(aap::TouchEvent {
            pointer_data: vec![pointer(0, 100, 200), pointer(1, 300, 400)],
            action_index: Some(1),
            action: Some(PointerAction::ActionPointerDown as i32),
        }),
        ..Default::default()
    };
    let out = agent.on_car_message(input(&report), ms(100));
    assert!(input_reports_to_phone(&out).is_empty());
    let touch_msg = SideMsg::Touch {
        timestamp_us: 4242,
        kind: TouchKind::PointerDown,
        action_index: 1,
        pointers: vec![
            Pointer {
                id: 0,
                x: 100,
                y: 200,
            },
            Pointer {
                id: 1,
                x: 300,
                y: 400,
            },
        ],
    };
    assert_eq!(to_side(&out), vec![&touch_msg]);

    let out = agent.on_car_message(input(&key(4, true, 4243)), ms(110));
    let key_msg = SideMsg::Key {
        keycode: 4,
        down: true,
        longpress: false,
    };
    assert_eq!(to_side(&out), vec![&key_msg]);

    // A touch without a usable action is dropped.
    let mut odd = touch(PointerAction::ActionDown, 500, 300, 1);
    odd.touch_event.as_mut().unwrap().action = Some(42);
    let out = agent.on_car_message(input(&odd), ms(120));
    assert!(to_side(&out).is_empty());
    assert!(input_reports_to_phone(&out).is_empty());
}

#[test]
fn driving_shows_paused_screen_unless_passenger_mode() {
    let mut agent = new_agent();
    mirroring(&mut agent);
    let out = agent.on_car_message(driving_status(1), ms(100));
    assert_eq!(agent.mode(), Mode::PausedDriving);
    assert!(events(&out).contains(&&AgentEvent::Mode(Mode::PausedDriving)));
    assert_eq!(
        car_video(&out),
        vec![(true, screen_config(PAUSED)), (false, still_frame())]
    );
    let paused = SideMsg::Status {
        mode: Mode::PausedDriving,
        mirror_allowed: false,
        driving: true,
        night: false,
    };
    assert!(to_side(&out).contains(&&paused));
    // Side video stays off the car and car input goes nowhere.
    let out = agent.on_side_message(side_video(false, true, SIDE_IDR), ms(110));
    assert!(car_video(&out).is_empty());
    let report = touch(PointerAction::ActionDown, 640, 360, 5);
    let out = agent.on_car_message(input(&report), ms(120));
    assert!(to_side(&out).is_empty());
    assert!(input_reports_to_phone(&out).is_empty());

    // Parked again: back to the mirror from its next keyframe, the starting screen until then.
    let out = agent.on_car_message(driving_status(0), ms(200));
    assert_eq!(agent.mode(), Mode::Mirror);
    assert_eq!(
        car_video(&out),
        vec![(true, screen_config(STARTING)), (false, still_frame())]
    );
    assert!(to_side(&out).contains(&&control(ControlCode::RequestKeyframe)));
    let out = agent.on_side_message(side_video(false, true, SIDE_IDR), ms(210));
    assert_eq!(
        car_video(&out),
        vec![(true, SIDE_CONFIG.to_vec()), (false, SIDE_IDR.to_vec())]
    );

    // Passenger mode: the mirror goes on, the status still says driving.
    let mut agent = Agent::new(passenger(), screens());
    mirroring(&mut agent);
    let out = agent.on_car_message(driving_status(1), ms(100));
    assert_eq!(agent.mode(), Mode::Mirror);
    assert!(car_video(&out).is_empty());
    let status = SideMsg::Status {
        mode: Mode::Mirror,
        mirror_allowed: true,
        driving: true,
        night: false,
    };
    assert!(to_side(&out).contains(&&status));
    let out = agent.on_side_message(side_video(false, false, SIDE_P), ms(110));
    assert_eq!(car_video(&out), vec![(false, SIDE_P.to_vec())]);
}

#[test]
fn leaving_mirror_restores_phone_focus() {
    let mut agent = new_agent();
    mirroring(&mut agent);
    let out = agent.on_side_message(control(ControlCode::StopMirror), ms(100));
    assert_eq!(agent.mode(), Mode::Normal);
    assert!(events(&out).contains(&&AgentEvent::Mode(Mode::Normal)));
    assert_eq!(phone_focus(&out), vec![PROJECTED]);
    assert!(car_video(&out).is_empty());
    // The phone's frames flow again from its next keyframe, its configuration with it.
    assert!(car_video(&phone_frame(&mut agent, P_SLICE, ms(105))).is_empty());
    let out = phone_frame(&mut agent, IDR, ms(110));
    assert_eq!(
        car_video(&out),
        vec![(true, SPS_PPS.to_vec()), (false, IDR.to_vec())]
    );

    // From the car alone: a long Home press leaves the mirror and reaches nobody.
    let mut agent = new_agent();
    mirroring(&mut agent);
    let out = agent.on_car_message(input(&key(3, true, 1)), ms(100));
    assert!(to_side(&out).is_empty());
    assert!(input_reports_to_phone(&out).is_empty());
    let out = agent.on_tick(ms(1100));
    assert_eq!(agent.mode(), Mode::Normal);
    assert_eq!(phone_focus(&out), vec![PROJECTED]);
    let out = agent.on_car_message(input(&key(3, false, 2)), ms(1200));
    assert!(
        input_reports_to_phone(&out).is_empty(),
        "the press is swallowed"
    );
}

#[test]
fn the_companion_can_keep_android_auto_drawing_during_the_mirror() {
    let mut agent = new_agent();
    mirroring(&mut agent);
    // Kept drawing (Android Auto's map in the companion's launcher): the phone gets its focus
    // back, and its video goes nowhere while the car shows the companion.
    let out = agent.on_side_message(control(ControlCode::KeepAndroidAuto), ms(100));
    assert_eq!(phone_focus(&out), vec![PROJECTED]);
    let out = phone_frame(&mut agent, IDR, ms(110));
    assert!(
        car_video(&out).is_empty(),
        "the car keeps showing the companion"
    );
    // Back to Android Auto: the focus goes and comes back, so the phone starts from a keyframe.
    let out = agent.on_side_message(control(ControlCode::StopMirror), ms(200));
    assert_eq!(agent.mode(), Mode::Normal);
    assert_eq!(phone_focus(&out), vec![NATIVE, PROJECTED]);
}

#[test]
fn releasing_android_auto_drops_its_focus_in_the_mirror() {
    let mut agent = new_agent();
    mirroring(&mut agent);
    agent.on_side_message(control(ControlCode::KeepAndroidAuto), ms(100));
    let out = agent.on_side_message(control(ControlCode::ReleaseAndroidAuto), ms(200));
    assert_eq!(phone_focus(&out), vec![NATIVE]);
    // A companion that leaves releases it too: the next one's mirror takes the phone's focus.
    let mut agent = new_agent();
    mirroring(&mut agent);
    agent.on_side_message(control(ControlCode::KeepAndroidAuto), ms(100));
    agent.on_side_disconnected(ms(200));
    assert_eq!(agent.mode(), Mode::Normal);
    agent.on_side_connected(ms(300));
    let out = agent.on_side_message(control(ControlCode::StartMirror), ms(310));
    assert_eq!(agent.mode(), Mode::Mirror);
    assert_eq!(phone_focus(&out), vec![NATIVE]);
}

#[test]
fn side_loss_returns_to_phone_video() {
    let mut agent = new_agent();
    mirroring(&mut agent);
    let out = agent.on_side_disconnected(ms(100));
    assert_eq!(agent.mode(), Mode::Normal);
    assert!(events(&out).contains(&&AgentEvent::Mode(Mode::Normal)));
    assert_eq!(phone_focus(&out), vec![PROJECTED]);
    assert!(car_video(&out).is_empty());
    assert!(to_side(&out).is_empty());
    let out = phone_frame(&mut agent, IDR, ms(110));
    assert_eq!(
        car_video(&out),
        vec![(true, SPS_PPS.to_vec()), (false, IDR.to_vec())]
    );
    // Late side traffic goes nowhere.
    let out = agent.on_side_message(side_video(false, true, SIDE_IDR), ms(120));
    assert!(car_video(&out).is_empty());
    assert!(to_side(&out).is_empty());
}

#[test]
fn phone_loss_shows_waiting_screen() {
    let mut agent = new_agent();
    car_ready(&mut agent);
    phone_joins(&mut agent, T0);
    phone_config(&mut agent, T0);
    phone_frame(&mut agent, IDR, T0);
    let out = agent.on_phone_disconnected(ms(500));
    assert!(events(&out).contains(&&AgentEvent::PhoneDisconnected));
    assert_eq!(
        car_video(&out),
        vec![(true, screen_config(WAITING)), (false, still_frame())]
    );
    assert!(to_phone(&out).is_empty());
    assert!(agent.on_phone_disconnected(ms(600)).is_empty());

    // A new phone is answered at once and takes over the screen.
    let out = phone_joins(&mut agent, ms(700));
    let answers = to_phone(&out)
        .into_iter()
        .filter(|m| m.id == SERVICE_DISCOVERY_RESPONSE)
        .count();
    assert_eq!(answers, 1);
    let out = phone_config(&mut agent, ms(800));
    assert!(car_video(&out).is_empty());
    let out = phone_frame(&mut agent, IDR, ms(810));
    assert_eq!(
        car_video(&out),
        vec![(true, SPS_PPS.to_vec()), (false, IDR.to_vec())]
    );
}

#[test]
fn missing_screen_size_reports_once() {
    let mut set = ScreenSet::new();
    set.insert(ScreenKind::Waiting, 800, 480, false, screen(WAITING));
    let mut agent = Agent::new(config(), set);
    let out = car_ready(&mut agent);
    assert!(car_video(&out).is_empty());
    assert_eq!(errors(&out), vec![(Peer::Car, ch::VIDEO, MEDIA_CONFIG)]);

    // Relaying goes on (the phone's video reaches the car) and coming back to the
    // missing screen reports nothing new.
    let mut later = Vec::new();
    for t in [1000, 2000, 3000] {
        later.extend(agent.on_tick(ms(t)));
    }
    later.extend(phone_joins(&mut agent, ms(3500)));
    later.extend(phone_config(&mut agent, ms(3550)));
    later.extend(phone_frame(&mut agent, IDR, ms(3560)));
    later.extend(agent.on_phone_disconnected(ms(3600)));
    later.extend(agent.on_tick(ms(5000)));
    assert_eq!(
        car_video(&later),
        vec![(true, SPS_PPS.to_vec()), (false, IDR.to_vec())]
    );
    assert!(errors(&later).is_empty());
}

#[test]
fn phone_always_gets_real_driving_status() {
    let mut agent = Agent::new(passenger(), screens());
    car_ready(&mut agent);
    phone_joins(&mut agent, T0);
    agent.on_phone_message(open(ch::SENSOR), T0);
    agent.on_phone_message(sensor_request(DRIVING), T0);
    let out = agent.on_car_message(driving_status(1), ms(100));
    let batches: Vec<&Message> = to_phone(&out)
        .into_iter()
        .filter(|m| m.id == SENSOR_BATCH)
        .collect();
    assert_eq!(batches.len(), 1);
    assert_eq!(batches[0].channel, ch::SENSOR);
    assert_eq!(
        batches[0].decode::<aap::SensorBatch>().unwrap(),
        status_batch(1)
    );
}

#[test]
fn sensors_wanted_get_the_latest_cached_values() {
    let mut agent = new_agent();
    car_ready(&mut agent);
    for batch in [status_batch(0), night_batch(true), status_batch(1)] {
        agent.on_car_message(sensors(&batch), ms(10));
    }
    phone_joins(&mut agent, ms(20));
    agent.on_phone_message(open(ch::SENSOR), ms(20));
    let sent = |out: &[Action]| -> Vec<aap::SensorBatch> {
        to_phone(out)
            .into_iter()
            .filter(|m| m.id == SENSOR_BATCH)
            .map(|m| m.decode().unwrap())
            .collect()
    };
    let out = agent.on_phone_message(sensor_request(DRIVING), ms(30));
    assert_eq!(sent(&out), vec![status_batch(1)]);
    let out = agent.on_phone_message(sensor_request(NIGHT), ms(40));
    assert_eq!(sent(&out), vec![night_batch(true)]);
    let gear = aap::SensorType::SensorGear as i32;
    assert!(sent(&agent.on_phone_message(sensor_request(gear), ms(50))).is_empty());
}

#[test]
fn side_status_follows_night_mode() {
    let mut agent = new_agent();
    normal_with_side(&mut agent);
    let out = agent.on_car_message(sensors(&night_batch(true)), ms(10));
    let night = SideMsg::Status {
        mode: Mode::Normal,
        mirror_allowed: true,
        driving: false,
        night: true,
    };
    assert_eq!(to_side(&out), vec![&night]);
    // No change, no status.
    let out = agent.on_car_message(sensors(&night_batch(true)), ms(20));
    assert!(to_side(&out).is_empty());
}

#[test]
fn car_focus_pauses_video_and_phone_focus() {
    let mut agent = new_agent();
    car_ready(&mut agent);
    phone_joins(&mut agent, T0);
    phone_config(&mut agent, T0);
    phone_frame(&mut agent, IDR, T0);

    // The car shows its own screen: no video for it, the phone loses focus.
    let out = agent.on_car_message(focus(NATIVE), ms(100));
    assert_eq!(phone_focus(&out), vec![NATIVE]);
    assert!(car_video(&phone_frame(&mut agent, IDR, ms(110))).is_empty());
    assert!(car_video(&agent.on_tick(ms(2000))).is_empty());

    // Back to projection: focus again, configuration with the next keyframe.
    let out = agent.on_car_message(focus(PROJECTED), ms(2100));
    assert_eq!(phone_focus(&out), vec![PROJECTED]);
    assert!(car_video(&out).is_empty());
    let out = phone_frame(&mut agent, IDR, ms(2110));
    assert_eq!(
        car_video(&out),
        vec![(true, SPS_PPS.to_vec()), (false, IDR.to_vec())]
    );

    // In Mirror the projection's return asks the side for a keyframe.
    let mut agent = new_agent();
    mirroring(&mut agent);
    agent.on_car_message(focus(NATIVE), ms(100));
    let out = agent.on_car_message(focus(PROJECTED), ms(200));
    assert!(phone_focus(&out).is_empty());
    assert!(to_side(&out).contains(&&control(ControlCode::RequestKeyframe)));
    assert!(car_video(&out).is_empty());
    let out = agent.on_side_message(side_video(false, false, SIDE_P), ms(210));
    assert!(car_video(&out).is_empty(), "no frame before the keyframe");
    let out = agent.on_side_message(side_video(false, true, SIDE_IDR), ms(220));
    assert_eq!(
        car_video(&out),
        vec![(true, SIDE_CONFIG.to_vec()), (false, SIDE_IDR.to_vec())]
    );
}

#[test]
fn side_audio_replaces_phone_media_audio_in_mirror() {
    let mut agent = new_agent();
    normal_with_side(&mut agent);
    let out = phone_media_audio(&mut agent);
    assert_eq!(car_ids(&out, ch::AUDIO_MEDIA), vec![MEDIA_START]);
    let out = agent.on_phone_message(data(ch::AUDIO_MEDIA, 0, &[1; 8]), T0);
    assert_eq!(car_audio(&out), vec![vec![1; 8]]);
    let pcm = SideMsg::Audio { pcm: vec![2; 8] };
    assert!(car_audio(&agent.on_side_message(pcm.clone(), T0)).is_empty());

    agent.on_side_message(control(ControlCode::StartMirror), T0);
    let out = agent.on_side_message(pcm.clone(), ms(10));
    assert_eq!(car_audio(&out), vec![vec![2; 8]]);
    // The phone's media audio is acknowledged and dropped while side audio flows.
    let out = agent.on_phone_message(data(ch::AUDIO_MEDIA, 0, &[1; 8]), ms(20));
    assert_eq!(acks_to_phone(&out), 1);
    assert!(car_audio(&out).is_empty());
    // Back in Normal the channel is the phone's again, still started.
    let out = agent.on_side_message(control(ControlCode::StopMirror), ms(30));
    assert!(car_ids(&out, ch::AUDIO_MEDIA).is_empty());
    let out = agent.on_phone_message(data(ch::AUDIO_MEDIA, 0, &[1; 8]), ms(40));
    assert_eq!(car_audio(&out), vec![vec![1; 8]]);

    // Without phone audio the side starts the stream and leaving mirror stops it.
    let mut agent = new_agent();
    mirroring(&mut agent);
    let out = agent.on_side_message(pcm, ms(10));
    assert_eq!(
        car_ids(&out, ch::AUDIO_MEDIA),
        vec![MEDIA_START, MEDIA_DATA]
    );
    let out = agent.on_side_message(control(ControlCode::StopMirror), ms(20));
    assert_eq!(car_ids(&out, ch::AUDIO_MEDIA), vec![MEDIA_STOP]);
}

#[test]
fn mirror_video_waits_for_phone_sound() {
    let mut agent = new_agent();
    mirroring(&mut agent);
    phone_media_audio(&mut agent);
    agent.on_phone_message(data(ch::AUDIO_MEDIA, 1_000_000, &[1; 8]), ms(10));
    let held = SideMsg::Video {
        timestamp_us: 1_400_000,
        keyframe: true,
        codec_config: false,
        data: SIDE_IDR.to_vec(),
    };
    let out = agent.on_side_message(held, ms(20));
    assert!(
        car_video(&out).is_empty(),
        "the frame went out before its sound"
    );
    let out = agent.on_phone_message(data(ch::AUDIO_MEDIA, 1_200_000, &[1; 8]), ms(220));
    assert!(car_video(&out).is_empty());
    let out = agent.on_phone_message(data(ch::AUDIO_MEDIA, 1_400_000, &[1; 8]), ms(420));
    assert_eq!(car_video(&out), vec![(false, SIDE_IDR.to_vec())]);
}

#[test]
fn car_gets_a_ping_every_second() {
    let mut agent = new_agent();
    let pings = |out: &[Action]| -> Vec<i64> {
        to_car(out)
            .into_iter()
            .filter(|m| m.id == PING_REQUEST)
            .map(|m| m.decode::<aap::PingRequest>().unwrap().timestamp)
            .collect()
    };
    assert!(
        pings(&agent.on_tick(ms(5000))).is_empty(),
        "not before authentication"
    );
    agent.on_car_authenticated(ms(5000));
    assert!(pings(&agent.on_tick(ms(5500))).is_empty());
    assert_eq!(pings(&agent.on_tick(ms(6000))), vec![6_000_000]);
    assert!(pings(&agent.on_tick(ms(6980))).is_empty());
    assert_eq!(pings(&agent.on_tick(ms(7000))), vec![7_000_000]);
}

#[test]
fn phone_exit_request_reaches_the_car() {
    let request = |mode: i32| {
        let req = aap::VideoFocusRequestNotification {
            mode: Some(mode),
            reason: Some(aap::VideoFocusReason::LaunchNative as i32),
            ..Default::default()
        };
        Message::proto(ch::VIDEO, VIDEO_FOCUS_REQUEST, &req)
    };
    let car_requests = |out: &[Action]| -> Vec<i32> {
        to_car(out)
            .into_iter()
            .filter(|m| (m.channel, m.id) == (ch::VIDEO, VIDEO_FOCUS_REQUEST))
            .map(|m| {
                m.decode::<aap::VideoFocusRequestNotification>()
                    .unwrap()
                    .mode
                    .unwrap()
            })
            .collect()
    };
    let mut agent = new_agent();
    car_ready(&mut agent);
    phone_joins(&mut agent, T0);
    phone_config(&mut agent, T0);
    phone_frame(&mut agent, IDR, T0);

    // The user taps "exit" on the phone's Android Auto: the car is asked for its own screen.
    let out = agent.on_phone_message(request(NATIVE), ms(100));
    assert_eq!(car_requests(&out), vec![NATIVE]);
    assert!(
        phone_focus(&out).is_empty(),
        "the car answers, not the agent"
    );
    // The car's answer comes back to the phone, and no more video goes to the car.
    let out = agent.on_car_message(focus(NATIVE), ms(110));
    assert_eq!(phone_focus(&out), vec![NATIVE]);
    assert!(car_video(&phone_frame(&mut agent, IDR, ms(120))).is_empty());

    // Back to Android Auto from the phone: that request goes to the car too.
    let out = agent.on_phone_message(request(PROJECTED), ms(200));
    assert_eq!(car_requests(&out), vec![PROJECTED]);
    let out = agent.on_car_message(focus(PROJECTED), ms(210));
    assert_eq!(phone_focus(&out), vec![PROJECTED]);

    // In Mirror the phone's screen is not on the car: the agent answers itself.
    let mut agent = new_agent();
    mirroring(&mut agent);
    let out = agent.on_phone_message(request(PROJECTED), ms(100));
    assert!(car_requests(&out).is_empty());
    assert_eq!(phone_focus(&out), vec![NATIVE]);
}

#[test]
fn missing_paused_screen_leaves_mirror_while_driving() {
    let mut set = ScreenSet::new();
    set.insert(ScreenKind::Waiting, 1280, 720, false, screen(WAITING));
    let mut agent = Agent::new(config(), set);
    mirroring(&mut agent);
    let out = agent.on_car_message(driving_status(1), ms(100));
    // The mirror's last frame must not stay on the car while driving: without a paused
    // screen the car goes back to the phone's Android Auto, which applies its own limits.
    assert_eq!(agent.mode(), Mode::Normal);
    assert!(events(&out).contains(&&AgentEvent::Mode(Mode::Normal)));
    assert_eq!(errors(&out), vec![(Peer::Car, ch::VIDEO, MEDIA_CONFIG)]);
    assert!(car_video(&out).is_empty());
    assert_eq!(phone_focus(&out), vec![PROJECTED]);
    let out = phone_frame(&mut agent, IDR, ms(150));
    assert_eq!(
        car_video(&out),
        vec![(true, SPS_PPS.to_vec()), (false, IDR.to_vec())]
    );
    // Asking for the mirror again while driving ends the same way, reported once.
    let out = agent.on_side_message(control(ControlCode::StartMirror), ms(200));
    assert_eq!(agent.mode(), Mode::Normal);
    assert!(errors(&out).is_empty());
}

#[test]
fn corner_passes_through_without_a_side() {
    let mut agent = new_agent();
    car_ready(&mut agent);
    phone_joins(&mut agent, T0);
    // Plain Android Auto: a long press in the corner reaches the phone at once and whole.
    let down = touch(PointerAction::ActionDown, 5, 5, 1);
    let up = touch(PointerAction::ActionUp, 5, 5, 2);
    let out = agent.on_car_message(input(&down), ms(10));
    assert_eq!(input_reports_to_phone(&out), vec![down]);
    agent.on_tick(ms(3000));
    let out = agent.on_car_message(input(&up), ms(3000));
    assert_eq!(input_reports_to_phone(&out), vec![up]);
    assert_eq!(agent.mode(), Mode::Normal);

    // Once a companion is welcomed the corner is reserved: the press is held back.
    agent.on_side_connected(ms(3100));
    let down = touch(PointerAction::ActionDown, 5, 5, 3);
    let out = agent.on_car_message(input(&down), ms(3200));
    assert!(input_reports_to_phone(&out).is_empty());
    // And it is free again when the companion leaves.
    let up = touch(PointerAction::ActionUp, 5, 5, 4);
    agent.on_side_disconnected(ms(3300));
    let out = agent.on_car_message(input(&up), ms(3400));
    assert_eq!(input_reports_to_phone(&out), vec![down, up]);
}

#[test]
fn agent_pings_the_phone() {
    let mut agent = new_agent();
    car_ready(&mut agent);
    let pings = |out: &[Action]| -> Vec<i64> {
        to_phone(out)
            .into_iter()
            .filter(|m| (m.channel, m.id) == (0, PING_REQUEST))
            .map(|m| m.decode::<aap::PingRequest>().unwrap().timestamp)
            .collect()
    };
    assert!(pings(&agent.on_tick(ms(1000))).is_empty(), "no phone yet");
    agent.on_phone_authenticated(ms(1500));
    assert!(pings(&agent.on_tick(ms(2000))).is_empty());
    assert_eq!(pings(&agent.on_tick(ms(2500))), vec![2_500_000]);
    assert!(pings(&agent.on_tick(ms(3480))).is_empty());
    assert_eq!(pings(&agent.on_tick(ms(3500))), vec![3_500_000]);

    // The phone's answer is accepted silently.
    let resp = aap::PingResponse {
        timestamp: 3_500_000,
        data: None,
    };
    let out = agent.on_phone_message(Message::proto(0, PING_RESPONSE, &resp), ms(3510));
    assert!(errors(&out).is_empty());
    assert!(to_car(&out).is_empty() && to_phone(&out).is_empty());

    // No phone, no pings.
    agent.on_phone_disconnected(ms(3600));
    assert!(pings(&agent.on_tick(ms(5000))).is_empty());
}

#[test]
fn phone_traffic_on_agent_channels_stays_off_the_car() {
    let mut agent = new_agent();
    car_ready(&mut agent);
    phone_joins(&mut agent, T0);
    // A message on a channel the agent serves toward the car is not forwarded.
    let odd = Message::raw(ch::VIDEO, 0x8042, vec![5]);
    assert!(to_car(&agent.on_phone_message(odd, T0)).is_empty());
    // Control-channel and relayed traffic is, byte for byte.
    let focus_req = Message::raw(0, AUDIO_FOCUS_REQUEST, vec![8, 1]);
    let out = agent.on_phone_message(focus_req.clone(), T0);
    assert_eq!(to_car(&out), vec![&focus_req]);
    let nav = Message::raw(ch::NAV_STATUS, 0x8001, vec![1, 2, 3]);
    let out = agent.on_phone_message(nav.clone(), T0);
    assert_eq!(to_car(&out), vec![&nav]);
    // A relayed channel opens on the car and the car's answer goes back unchanged.
    let out = agent.on_phone_message(open(ch::MIC), T0);
    assert_eq!(car_ids(&out, ch::MIC), vec![CHANNEL_OPEN_REQUEST]);
    let answer = open_ok(ch::MIC);
    let out = agent.on_car_message(answer.clone(), T0);
    assert_eq!(to_phone(&out), vec![&answer]);
}

#[test]
fn byebye_both_ways() {
    // The phone says goodbye: it is answered and let go, the car gets the waiting screen.
    let mut agent = new_agent();
    car_ready(&mut agent);
    phone_joins(&mut agent, T0);
    phone_config(&mut agent, T0);
    let req = aap::ByeByeRequest {
        reason: aap::ByeByeReason::UserSelection as i32,
    };
    let out = agent.on_phone_message(Message::proto(0, BYEBYE_REQUEST, &req), ms(10));
    assert_eq!(to_phone(&out)[0].id, BYEBYE_RESPONSE);
    assert!(out.contains(&Action::EndPhone));
    assert!(events(&out).contains(&&AgentEvent::PhoneDisconnected));
    assert_eq!(car_video(&out)[0], (true, screen_config(WAITING)));
    assert!(!agent.car_ended());

    // The car says goodbye: the phone is asked to end too.
    let mut agent = new_agent();
    car_ready(&mut agent);
    phone_joins(&mut agent, T0);
    let out = agent.on_car_message(Message::proto(0, BYEBYE_REQUEST, &req), ms(10));
    assert_eq!(car_ids(&out, 0), vec![BYEBYE_RESPONSE]);
    let to_phone_ids: Vec<u16> = to_phone(&out).iter().map(|m| m.id).collect();
    assert_eq!(to_phone_ids, vec![BYEBYE_REQUEST]);
    assert!(agent.car_ended());
}

#[test]
fn non_h264_car_gets_no_screens_and_no_mirror() {
    let mut sdr = car_sdr();
    let video = sdr
        .services
        .iter_mut()
        .find(|s| s.id == i32::from(ch::VIDEO))
        .unwrap();
    video.media_sink_service.as_mut().unwrap().available_type =
        Some(aap::MediaCodecType::MediaCodecVideoH265 as i32);
    let mut agent = new_agent();
    let mut out = car_discovered(&mut agent, &sdr);
    out.extend(car_video_starts(&mut agent));
    assert_eq!(
        errors(&out),
        vec![(Peer::Car, 0, SERVICE_DISCOVERY_RESPONSE)]
    );
    assert!(car_video(&out).is_empty());
    assert_eq!(agent.offer(), None);
    let out = agent.on_side_connected(ms(10));
    assert!(matches!(to_side(&out).as_slice(), [SideMsg::Reject { .. }]));
    agent.on_side_message(control(ControlCode::StartMirror), ms(20));
    assert_eq!(agent.mode(), Mode::Normal);

    // The phone's video is still relayed; its keyframes cannot be told apart, so none
    // is waited for.
    phone_joins(&mut agent, ms(30));
    let out = phone_config(&mut agent, ms(40));
    assert!(car_video(&out).is_empty());
    let out = phone_frame(&mut agent, P_SLICE, ms(50));
    assert_eq!(
        car_video(&out),
        vec![(true, SPS_PPS.to_vec()), (false, P_SLICE.to_vec())]
    );
    assert!(errors(&agent.on_tick(ms(2000))).is_empty());
}

#[test]
fn night_mode_picks_the_night_screen() {
    const NIGHT_MARK: u8 = b'N';
    let mut set = screens();
    set.insert(ScreenKind::Waiting, 1280, 720, true, screen(NIGHT_MARK));
    let mut agent = Agent::new(config(), set);
    let out = car_ready(&mut agent);
    assert_eq!(car_video(&out)[0], (true, screen_config(WAITING)));

    let out = agent.on_car_message(sensors(&night_batch(true)), ms(100));
    assert_eq!(
        car_video(&out),
        vec![(true, screen_config(NIGHT_MARK)), (false, still_frame())]
    );
    let out = agent.on_car_message(sensors(&night_batch(false)), ms(200));
    assert_eq!(car_video(&out)[0], (true, screen_config(WAITING)));

    // Without a night variant the day screen stays, untouched.
    let mut agent = new_agent();
    car_ready(&mut agent);
    let out = agent.on_car_message(sensors(&night_batch(true)), ms(100));
    assert!(car_video(&out).is_empty());
}

#[test]
fn offer_level_follows_the_car_video() {
    let fps30 = aap::VideoFrameRateType::VideoFps30 as i32;
    for (profile, slow, level) in [
        ("generic-1280x720", true, 31),
        ("generic-1280x720", false, 32),
        ("fhd-1920x1080", true, 40),
        ("fhd-1920x1080", false, 42),
        ("compact-800x480", true, 31),
    ] {
        let mut sdr = service_discovery_response(&CarProfile::builtin(profile).unwrap());
        if slow {
            let video = sdr
                .services
                .iter_mut()
                .find(|s| s.id == i32::from(ch::VIDEO))
                .unwrap();
            video.media_sink_service.as_mut().unwrap().video_configs[0].frame_rate = Some(fps30);
        }
        let mut agent = new_agent();
        car_discovered(&mut agent, &sdr);
        car_video_starts(&mut agent);
        let offer = agent.offer().expect("offer");
        assert_eq!(offer.level_idc, level, "{profile}, 30 fps: {slow}");
        assert_eq!(offer.profile_idc, 66);
    }
}

#[test]
fn side_ping_is_answered_before_welcome() {
    // Authenticated before the car's video is known: no Welcome yet, but pings work.
    let mut agent = new_agent();
    let out = agent.on_side_connected(T0);
    assert!(to_side(&out).is_empty());
    let out = agent.on_side_message(SideMsg::Ping(7), ms(10));
    assert_eq!(to_side(&out), vec![&SideMsg::Pong(7)]);

    // A rejected side gets nothing, not even a Pong.
    let mut sdr = car_sdr();
    let video = sdr
        .services
        .iter_mut()
        .find(|s| s.id == i32::from(ch::VIDEO))
        .unwrap();
    video.media_sink_service.as_mut().unwrap().available_type =
        Some(aap::MediaCodecType::MediaCodecVideoH265 as i32);
    let mut agent = new_agent();
    car_discovered(&mut agent, &sdr);
    car_video_starts(&mut agent);
    agent.on_side_connected(T0);
    assert!(to_side(&agent.on_side_message(SideMsg::Ping(8), ms(10))).is_empty());
}

// A car whose touchscreen is larger than the video the agent picks.

/// The FHD car: a 1920x1080 touchscreen, video at 1920x1080 or 1280x720.
fn fhd_sdr() -> aap::ServiceDiscoveryResponse {
    service_discovery_response(&CarProfile::builtin("fhd-1920x1080").unwrap())
}

/// The FHD car accepts both of its sizes and the agent starts 1280x720.
fn fhd_ready(agent: &mut Agent) -> Vec<Action> {
    let mut out = car_discovered(agent, &fhd_sdr());
    out.extend(car_video_starts_with(agent, &[0, 1]));
    out
}

fn service_mut(sdr: &mut aap::ServiceDiscoveryResponse, channel: u8) -> &mut aap::Service {
    sdr.services
        .iter_mut()
        .find(|s| s.id == i32::from(channel))
        .unwrap()
}

#[test]
fn behind_a_smaller_video_the_phone_sees_a_car_of_that_size() {
    let mut agent = new_agent();
    agent.on_phone_authenticated(T0);
    agent.on_phone_message(discovery_request(), T0);
    let out = fhd_ready(&mut agent);
    let answers: Vec<aap::ServiceDiscoveryResponse> = to_phone(&out)
        .into_iter()
        .filter(|m| m.id == SERVICE_DISCOVERY_RESPONSE)
        .map(|m| m.decode().unwrap())
        .collect();
    assert_eq!(answers.len(), 1);

    // The car's response with one video configuration, the one the agent started, and a
    // touchscreen of its size: what a 1280x720 car would send.
    let car = fhd_sdr();
    let mut expected = car.clone();
    let sink = service_mut(&mut expected, ch::VIDEO)
        .media_sink_service
        .as_mut()
        .unwrap();
    let started = sink.video_configs[1];
    assert_eq!(
        started.codec_resolution,
        Some(aap::VideoCodecResolutionType::Video1280x720 as i32)
    );
    sink.video_configs = vec![started];
    let screen = &mut service_mut(&mut expected, ch::INPUT)
        .input_source_service
        .as_mut()
        .unwrap()
        .touchscreen[0];
    assert_eq!((screen.width, screen.height), (1920, 1080));
    (screen.width, screen.height) = (1280, 720);
    // And the navigation key, which the companion sends to open the map behind the mirror.
    let keys = &mut service_mut(&mut expected, ch::INPUT)
        .input_source_service
        .as_mut()
        .unwrap()
        .keycodes_supported;
    assert!(!keys.contains(&NAVIGATION_KEY));
    keys.push(NAVIGATION_KEY);
    assert_eq!(answers[0], expected);

    // The phone's video is answered with that one configuration.
    agent.on_phone_message(open(ch::VIDEO), T0);
    let out = agent.on_phone_message(setup(ch::VIDEO, H264), T0);
    let configs: Vec<aap::Config> = to_phone(&out)
        .into_iter()
        .filter(|m| m.id == MEDIA_CONFIG)
        .map(|m| m.decode().unwrap())
        .collect();
    assert_eq!(configs.len(), 1);
    assert_eq!(configs[0].configuration_indices, [0]);
}

#[test]
fn touches_reach_the_phone_in_the_pixels_of_the_video() {
    let mut agent = new_agent();
    fhd_ready(&mut agent);
    agent.on_car_message(driving_status(0), T0);
    phone_joins(&mut agent, T0);
    phone_config(&mut agent, T0);
    phone_frame(&mut agent, IDR, T0);
    let out = agent.on_car_message(
        input(&touch(PointerAction::ActionDown, 960, 540, 1)),
        ms(10),
    );
    assert_eq!(
        input_reports_to_phone(&out),
        vec![touch(PointerAction::ActionDown, 640, 360, 1)]
    );
    let out = agent.on_car_message(
        input(&touch(PointerAction::ActionUp, 1919, 1079, 2)),
        ms(20),
    );
    assert_eq!(
        input_reports_to_phone(&out),
        vec![touch(PointerAction::ActionUp, 1279, 719, 2)]
    );
}

#[test]
fn touches_reach_the_side_in_the_pixels_of_the_video() {
    let mut agent = new_agent();
    fhd_ready(&mut agent);
    agent.on_car_message(driving_status(0), T0);
    phone_joins(&mut agent, T0);
    phone_config(&mut agent, T0);
    phone_frame(&mut agent, IDR, T0);
    agent.on_side_connected(T0);
    agent.on_side_message(control(ControlCode::StartMirror), T0);
    agent.on_side_message(side_video(true, false, SIDE_CONFIG), T0);
    agent.on_side_message(side_video(false, true, SIDE_IDR), T0);
    assert_eq!(agent.mode(), Mode::Mirror);
    let out = agent.on_car_message(
        input(&touch(PointerAction::ActionDown, 1919, 1079, 7)),
        ms(10),
    );
    let expected = SideMsg::Touch {
        timestamp_us: 7,
        kind: TouchKind::Down,
        action_index: 0,
        pointers: vec![Pointer {
            id: 0,
            x: 1279,
            y: 719,
        }],
    };
    assert_eq!(to_side(&out), vec![&expected]);
}

// The key's home screen: Android Auto or the phone's apps, chosen on the car's touchscreen.

const HOME: u8 = b'H';
const HOME_AA_ONLY: u8 = b'A';

/// An agent with home screens (the plain `screens()` has none, so the home screen never shows).
fn home_agent(config: AgentConfig) -> Agent {
    let mut set = screens();
    set.insert(ScreenKind::Home, 1280, 720, false, screen(HOME));
    set.insert(
        ScreenKind::HomeAaOnly,
        1280,
        720,
        false,
        screen(HOME_AA_ONLY),
    );
    Agent::new(config, set)
}

/// The marker of the key screen whose configuration went to the car last, if one did.
fn last_screen(actions: &[Action]) -> Option<u8> {
    car_video(actions)
        .into_iter()
        .rev()
        .find(|(config, data)| *config && data.ends_with(&[0xff, 0x80]))
        .map(|(_, data)| data[data.len() - 3])
}

/// The phone's own picture went to the car.
/// The phone's picture is back: the car got its configuration (with its next keyframe).
fn phone_shown(actions: &[Action]) -> bool {
    car_video(actions)
        .iter()
        .any(|(config, data)| *config && data == SPS_PPS)
}

/// The phone answers the focus it gets back with a keyframe.
fn phone_keyframe(agent: &mut Agent, now: Duration) -> Vec<Action> {
    phone_frame(agent, IDR, now)
}

/// A tap (down, then up) at a fraction of the 1280x720 screen.
fn tap(agent: &mut Agent, fx: f32, fy: f32, now: Duration) -> Vec<Action> {
    let (x, y) = ((1280.0 * fx) as u32, (720.0 * fy) as u32);
    let ts = now.as_micros() as u64;
    let mut out = agent.on_car_message(input(&touch(PointerAction::ActionDown, x, y, ts)), now);
    out.extend(agent.on_car_message(
        input(&touch(PointerAction::ActionUp, x, y, ts + 50_000)),
        now + ms(50),
    ));
    out
}

const ANDROID_AUTO_TILE: (f32, f32) = (0.28, 0.6);
const PHONE_APPS_TILE: (f32, f32) = (0.72, 0.6);

#[test]
fn home_shows_once_the_companion_is_ready() {
    let mut agent = home_agent(config());
    let out = normal_with_side(&mut agent);
    assert_eq!(last_screen(&out), Some(HOME));
    assert_eq!(agent.mode(), Mode::Normal, "Android Auto runs underneath");
}

#[test]
fn a_tap_on_android_auto_closes_home() {
    let mut agent = home_agent(config());
    normal_with_side(&mut agent);
    let mut out = tap(
        &mut agent,
        ANDROID_AUTO_TILE.0,
        ANDROID_AUTO_TILE.1,
        ms(100),
    );
    assert!(!phone_shown(&out), "nothing before the phone's keyframe");
    out.extend(phone_keyframe(&mut agent, ms(110)));
    assert!(phone_shown(&out), "the phone's Android Auto is back");
    assert!(
        input_reports_to_phone(&out).is_empty(),
        "the tap was the key's, not the phone's"
    );
    assert_eq!(agent.mode(), Mode::Normal);
}

#[test]
fn a_tap_on_phone_apps_starts_the_mirror() {
    let mut agent = home_agent(config());
    normal_with_side(&mut agent);
    tap(&mut agent, PHONE_APPS_TILE.0, PHONE_APPS_TILE.1, ms(100));
    assert_eq!(agent.mode(), Mode::Mirror);
}

#[test]
fn nobody_chooses_android_auto_opens_after_10_s() {
    let mut agent = home_agent(config());
    normal_with_side(&mut agent);
    assert!(!phone_shown(&agent.on_tick(ms(9_900))));
    let mut out = agent.on_tick(ms(10_000));
    out.extend(phone_keyframe(&mut agent, ms(10_010)));
    assert!(phone_shown(&out));
}

#[test]
fn while_driving_only_android_auto_is_offered() {
    let mut agent = home_agent(config());
    let mut out = car_ready(&mut agent);
    out.extend(agent.on_car_message(driving_status(1), T0));
    out.extend(phone_joins(&mut agent, T0));
    out.extend(phone_config(&mut agent, T0));
    out.extend(phone_frame(&mut agent, IDR, T0));
    out.extend(agent.on_side_connected(T0));
    assert_eq!(last_screen(&out), Some(HOME_AA_ONLY));
    tap(&mut agent, PHONE_APPS_TILE.0, PHONE_APPS_TILE.1, ms(100));
    assert_eq!(agent.mode(), Mode::Normal, "the greyed tile ignores taps");

    // Passenger mode offers both.
    let mut agent = home_agent(passenger());
    let mut out = car_ready(&mut agent);
    out.extend(agent.on_car_message(driving_status(1), T0));
    out.extend(phone_joins(&mut agent, T0));
    out.extend(phone_config(&mut agent, T0));
    out.extend(phone_frame(&mut agent, IDR, T0));
    out.extend(agent.on_side_connected(T0));
    assert_eq!(last_screen(&out), Some(HOME));
}

#[test]
fn the_corner_opens_home_from_android_auto_and_from_the_mirror() {
    let mut agent = home_agent(config());
    normal_with_side(&mut agent);
    tap(
        &mut agent,
        ANDROID_AUTO_TILE.0,
        ANDROID_AUTO_TILE.1,
        ms(100),
    );
    let corner = |agent: &mut Agent, at: Duration| {
        let ts = at.as_micros() as u64;
        let mut out = agent.on_car_message(input(&touch(PointerAction::ActionDown, 5, 5, ts)), at);
        out.extend(agent.on_tick(at + ms(1_600)));
        out.extend(agent.on_car_message(
            input(&touch(PointerAction::ActionUp, 5, 5, ts + 1_700_000)),
            at + ms(1_700),
        ));
        out
    };
    let out = corner(&mut agent, ms(1_000));
    assert_eq!(last_screen(&out), Some(HOME), "from Android Auto");
    tap(&mut agent, PHONE_APPS_TILE.0, PHONE_APPS_TILE.1, ms(3_000));
    assert_eq!(agent.mode(), Mode::Mirror);
    let out = corner(&mut agent, ms(4_000));
    assert_eq!(
        agent.mode(),
        Mode::Normal,
        "from the mirror: the mirror ends"
    );
    assert_eq!(last_screen(&out), Some(HOME));
}

#[test]
fn home_shows_once_per_phone_session() {
    let mut agent = home_agent(config());
    normal_with_side(&mut agent);
    tap(
        &mut agent,
        ANDROID_AUTO_TILE.0,
        ANDROID_AUTO_TILE.1,
        ms(100),
    );
    // The companion reconnects: no home screen again.
    agent.on_side_disconnected(ms(200));
    let out = agent.on_side_connected(ms(300));
    assert_eq!(last_screen(&out), None);
}

#[test]
fn the_phone_pauses_its_video_under_home_and_restarts_it_after() {
    // Android Auto sends a full frame only when it gets the video focus: without it, the car
    // would wait forever for a picture it can decode after the home screen.
    let mut agent = home_agent(config());
    let out = normal_with_side(&mut agent);
    assert_eq!(
        phone_focus(&out).last(),
        Some(&(aap::VideoFocusMode::VideoFocusNative as i32)),
        "paused under home"
    );
    let out = tap(
        &mut agent,
        ANDROID_AUTO_TILE.0,
        ANDROID_AUTO_TILE.1,
        ms(100),
    );
    assert_eq!(
        phone_focus(&out),
        vec![aap::VideoFocusMode::VideoFocusProjected as i32],
        "back: a fresh picture"
    );
    // The same when nobody chooses.
    let mut agent = home_agent(config());
    normal_with_side(&mut agent);
    let out = agent.on_tick(ms(10_000));
    assert_eq!(
        phone_focus(&out),
        vec![aap::VideoFocusMode::VideoFocusProjected as i32]
    );
}

fn side_touch(kind: TouchKind, x: u32, y: u32, ts: u64) -> SideMsg {
    SideMsg::Touch {
        timestamp_us: ts,
        kind,
        action_index: 0,
        pointers: vec![Pointer { id: 0, x, y }],
    }
}

#[test]
fn a_companion_touch_reaches_android_auto_drawing_behind_the_mirror() {
    let mut agent = new_agent();
    mirroring(&mut agent);
    // Android Auto resting behind the mirror shows nothing anywhere: no touch for it.
    let out = agent.on_side_message(side_touch(TouchKind::Down, 300, 200, 5), ms(50));
    assert!(input_reports_to_phone(&out).is_empty());
    // Kept drawing (its map in the companion's launcher): the companion's touches on that map
    // reach it as the car's would, in the video's pixels, with the car's own timestamps.
    agent.on_side_message(control(ControlCode::KeepAndroidAuto), ms(100));
    let out = agent.on_side_message(side_touch(TouchKind::Down, 300, 200, 6), ms(110));
    assert_eq!(
        input_reports_to_phone(&out),
        vec![touch(PointerAction::ActionDown, 300, 200, 6)]
    );
    let out = agent.on_side_message(side_touch(TouchKind::Move, 320, 210, 7), ms(120));
    assert_eq!(
        input_reports_to_phone(&out),
        vec![touch(PointerAction::ActionMoved, 320, 210, 7)]
    );
    let out = agent.on_side_message(side_touch(TouchKind::Up, 320, 210, 8), ms(130));
    assert_eq!(
        input_reports_to_phone(&out),
        vec![touch(PointerAction::ActionUp, 320, 210, 8)]
    );
    // Nothing goes back to the companion, and the car keeps showing the mirror.
    assert!(to_side(&out).is_empty());
    assert_eq!(agent.mode(), Mode::Mirror);
}

#[test]
fn a_companion_touch_stays_inside_the_picture() {
    let mut agent = new_agent();
    mirroring(&mut agent);
    agent.on_side_message(control(ControlCode::KeepAndroidAuto), ms(100));
    let out = agent.on_side_message(side_touch(TouchKind::Down, 5000, 5000, 9), ms(110));
    assert_eq!(
        input_reports_to_phone(&out),
        vec![touch(PointerAction::ActionDown, 1279, 719, 9)]
    );
}

#[test]
fn a_companion_touch_does_not_reach_android_auto_on_show() {
    // On show, Android Auto takes the car's own touches; the companion's are stale.
    let mut agent = new_agent();
    mirroring(&mut agent);
    agent.on_side_message(control(ControlCode::KeepAndroidAuto), ms(100));
    agent.on_side_message(control(ControlCode::StopMirror), ms(200));
    assert_eq!(agent.mode(), Mode::Normal);
    let out = agent.on_side_message(side_touch(TouchKind::Down, 300, 200, 10), ms(210));
    assert!(input_reports_to_phone(&out).is_empty());
}

fn ui_configs_to_phone(actions: &[Action]) -> Vec<aap::UiConfig> {
    to_phone(actions)
        .into_iter()
        .filter(|m| m.id == UPDATE_UI_CONFIG_REQUEST)
        .map(|m| {
            assert_eq!(m.channel, ch::VIDEO);
            m.decode::<aap::UpdateUiConfigRequest>()
                .unwrap()
                .ui_config
                .unwrap_or_default()
        })
        .collect()
}

fn covered(left: u32, top: u32, right: u32, bottom: u32) -> aap::UiConfig {
    let insets = aap::Insets {
        left: Some(left),
        top: Some(top),
        right: Some(right),
        bottom: Some(bottom),
    };
    aap::UiConfig {
        content_insets: Some(insets),
        stable_content_insets: Some(insets),
        ..Default::default()
    }
}

fn map_view(right: u16) -> SideMsg {
    SideMsg::AndroidAutoView {
        left: 0,
        top: 0,
        right,
        bottom: 720,
    }
}

#[test]
fn a_narrow_map_window_keeps_android_autos_controls_in_view() {
    let mut agent = new_agent();
    mirroring(&mut agent);
    // Before Android Auto draws behind the mirror there is nothing to tell it.
    let out = agent.on_side_message(map_view(776), ms(50));
    assert!(ui_configs_to_phone(&out).is_empty());
    // Drawing behind it, with its map shown up to x = 776 of 1280: the rest counts as covered.
    let out = agent.on_side_message(control(ControlCode::KeepAndroidAuto), ms(100));
    assert_eq!(ui_configs_to_phone(&out), vec![covered(0, 0, 504, 0)]);
    // The same view again changes nothing; a wider one is told.
    assert!(ui_configs_to_phone(&agent.on_side_message(map_view(776), ms(110))).is_empty());
    let out = agent.on_side_message(map_view(1280), ms(120));
    assert_eq!(ui_configs_to_phone(&out), vec![covered(0, 0, 0, 0)]);
    let out = agent.on_side_message(map_view(776), ms(130));
    assert_eq!(ui_configs_to_phone(&out), vec![covered(0, 0, 504, 0)]);
    // Back to Android Auto on the car: its own screen, uncovered.
    let out = agent.on_side_message(control(ControlCode::StopMirror), ms(200));
    assert_eq!(ui_configs_to_phone(&out), vec![covered(0, 0, 0, 0)]);
}

#[test]
fn a_companion_that_leaves_uncovers_android_auto() {
    let mut agent = new_agent();
    mirroring(&mut agent);
    agent.on_side_message(control(ControlCode::KeepAndroidAuto), ms(100));
    agent.on_side_message(map_view(776), ms(110));
    let out = agent.on_side_disconnected(ms(200));
    assert_eq!(ui_configs_to_phone(&out), vec![covered(0, 0, 0, 0)]);
}

#[test]
fn the_phones_answer_to_the_insets_stays_with_the_key() {
    // Even with Android Auto on the car, which passes the phone's video messages on.
    let mut agent = new_agent();
    normal_with_side(&mut agent);
    let reply = aap::UpdateUiConfigReply {
        ui_config: Some(covered(0, 0, 504, 0)),
    };
    let out = agent.on_phone_message(
        Message::proto(ch::VIDEO, UPDATE_UI_CONFIG_REPLY, &reply),
        ms(100),
    );
    assert!(to_car(&out).is_empty(), "the car never asked");
}

const NAVIGATION_KEY: i32 = aap::KeyCode::KeycodeNavigation as i32;

fn keys_to_phone(actions: &[Action]) -> Vec<aap::key_event::Key> {
    input_reports_to_phone(actions)
        .into_iter()
        .flat_map(|r| r.key_event.map(|k| k.keys).unwrap_or_default())
        .collect()
}

#[test]
fn a_companion_key_reaches_android_auto_drawing_behind_the_mirror() {
    let nav = |down| SideMsg::Key {
        keycode: NAVIGATION_KEY as u32,
        down,
        longpress: false,
    };
    let mut agent = new_agent();
    mirroring(&mut agent);
    // Resting Android Auto gets nothing.
    assert!(keys_to_phone(&agent.on_side_message(nav(true), ms(50))).is_empty());
    // Drawing behind the mirror it gets the navigation key, as from the car's own button: it
    // opens its navigation app, whose map the companion then shows.
    agent.on_side_message(control(ControlCode::KeepAndroidAuto), ms(100));
    let key = |down| aap::key_event::Key {
        keycode: NAVIGATION_KEY as u32,
        down,
        metastate: 0,
        longpress: Some(false),
    };
    assert_eq!(
        keys_to_phone(&agent.on_side_message(nav(true), ms(110))),
        vec![key(true)]
    );
    assert_eq!(
        keys_to_phone(&agent.on_side_message(nav(false), ms(120))),
        vec![key(false)]
    );
    assert_eq!(agent.mode(), Mode::Mirror);
}

/// [sdr] with the navigation key the agent adds for the phone.
fn with_navigation_key(mut sdr: aap::ServiceDiscoveryResponse) -> aap::ServiceDiscoveryResponse {
    let keys = &mut service_mut(&mut sdr, ch::INPUT)
        .input_source_service
        .as_mut()
        .unwrap()
        .keycodes_supported;
    if !keys.contains(&NAVIGATION_KEY) {
        keys.push(NAVIGATION_KEY);
    }
    sdr
}

#[test]
fn back_on_android_auto_its_own_layout_comes_before_the_focus_restart() {
    let mut agent = new_agent();
    mirroring(&mut agent);
    agent.on_side_message(control(ControlCode::KeepAndroidAuto), ms(100));
    agent.on_side_message(map_view(776), ms(110));
    let out = agent.on_side_message(control(ControlCode::StopMirror), ms(200));
    // Android Auto restarts its picture on a focus change and keeps the layout it had then:
    // the car's own layout must reach it first.
    let ids: Vec<u16> = to_phone(&out).iter().map(|m| m.id).collect();
    let ui = ids
        .iter()
        .position(|&id| id == UPDATE_UI_CONFIG_REQUEST)
        .expect("the car's layout");
    let focus = ids
        .iter()
        .position(|&id| id == VIDEO_FOCUS_NOTIFICATION)
        .expect("a focus restart");
    assert!(ui < focus, "layout {ui} before focus {focus}: {ids:?}");
    assert_eq!(ui_configs_to_phone(&out), vec![covered(0, 0, 0, 0)]);
    // And once more a moment later, in case the restart lost it; not again after that.
    assert_eq!(
        ui_configs_to_phone(&agent.on_tick(ms(1300))),
        vec![covered(0, 0, 0, 0)]
    );
    assert!(ui_configs_to_phone(&agent.on_tick(ms(2500))).is_empty());
}

// One stream on the car while a phone is there (`phone_stream_only`): the key's screens are
// H.264 of other settings (level 2.2, no timing) than the phone's, which the companion's
// picture shares; each switch makes the car's decoder start over. Some radios drop Android
// Auto through a key seconds after such switches, while over a cable (one stream) they keep it.

fn one_stream_agent() -> Agent {
    home_agent(AgentConfig {
        phone_stream_only: true,
        ..config()
    })
}

/// The configurations the car got that belong to none of the phone's or companion's streams.
fn key_screen_configs(actions: &[Action]) -> Vec<Vec<u8>> {
    car_video(actions)
        .into_iter()
        .filter(|(config, data)| {
            *config && data.as_slice() != SPS_PPS && data.as_slice() != SIDE_CONFIG
        })
        .map(|(_, data)| data)
        .collect()
}

#[test]
fn one_stream_keeps_the_keys_screens_off_the_car_once_a_phone_is_there() {
    let mut agent = one_stream_agent();
    // The car projects before any phone: the waiting screen is all it can get.
    let out = car_ready(&mut agent);
    assert_eq!(last_screen(&out), Some(WAITING));
    agent.on_car_message(driving_status(0), T0);
    let mut all = phone_joins(&mut agent, T0);
    all.extend(phone_config(&mut agent, T0));
    all.extend(phone_frame(&mut agent, IDR, ms(10)));
    // The companion arrives (welcomed at once): no home screen over Android Auto.
    all.extend(agent.on_side_connected(ms(20)));
    // The mirror starts: no starting screen; the car keeps Android Auto's last picture until
    // the companion's, then goes back to the phone.
    all.extend(agent.on_side_message(control(ControlCode::StartMirror), ms(30)));
    all.extend(agent.on_tick(ms(1_000)));
    all.extend(agent.on_side_message(side_video(true, false, SIDE_CONFIG), ms(1_100)));
    all.extend(agent.on_side_message(side_video(false, true, SIDE_IDR), ms(1_110)));
    assert_eq!(agent.mode(), Mode::Mirror);
    all.extend(agent.on_side_message(control(ControlCode::StopMirror), ms(1_200)));
    all.extend(phone_keyframe(&mut agent, ms(1_300)));
    all.extend(agent.on_tick(ms(2_000)));
    assert_eq!(key_screen_configs(&all), Vec::<Vec<u8>>::new());
    let units = car_video(&all);
    assert!(
        units.contains(&(true, SIDE_CONFIG.to_vec())),
        "the companion's picture showed"
    );
    assert_eq!(
        units.last(),
        Some(&(false, IDR.to_vec())),
        "Android Auto is back"
    );
}

#[test]
fn one_stream_never_shows_the_waiting_screen_to_a_car_whose_phone_came_first() {
    let mut agent = one_stream_agent();
    // The phone is there before the car's video starts; its discovery waits for the car.
    let mut all = car_discovered(&mut agent, &car_sdr());
    all.extend(agent.on_phone_authenticated(T0));
    all.extend(car_video_starts(&mut agent));
    for m in [
        discovery_request(),
        open(ch::VIDEO),
        setup(ch::VIDEO, H264),
        start(ch::VIDEO, 1),
    ] {
        all.extend(agent.on_phone_message(m, T0));
    }
    all.extend(agent.on_tick(ms(1_000)));
    all.extend(phone_config(&mut agent, ms(1_100)));
    all.extend(phone_frame(&mut agent, IDR, ms(1_110)));
    assert_eq!(key_screen_configs(&all), Vec::<Vec<u8>>::new());
    assert_eq!(
        car_video(&all),
        vec![(true, SPS_PPS.to_vec()), (false, IDR.to_vec())]
    );
}

#[test]
fn one_stream_leaves_the_mirror_for_android_auto_when_the_car_drives() {
    // No mirror video while driving, and no paused screen: the mirror's last frame must not
    // stay on the car.
    let mut agent = one_stream_agent();
    mirroring(&mut agent);
    let out = agent.on_car_message(driving_status(1), ms(100));
    assert_eq!(agent.mode(), Mode::Normal);
    assert_eq!(key_screen_configs(&out), Vec::<Vec<u8>>::new());
    // Not a missing screen: the key has one and chose not to switch.
    assert!(errors(&out).is_empty());
    assert_eq!(phone_focus(&out), vec![PROJECTED]);
}

#[test]
fn one_stream_lets_the_corner_through_to_android_auto() {
    let mut agent = one_stream_agent();
    normal_with_side(&mut agent);
    // Without a home screen to open, a long press in the corner is Android Auto's.
    let out = agent.on_car_message(input(&touch(PointerAction::ActionDown, 5, 5, 1)), ms(10));
    assert_eq!(input_reports_to_phone(&out).len(), 1);
}
