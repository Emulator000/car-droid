// SPDX-License-Identifier: GPL-3.0-or-later
//! The relay: in Android Auto mode the car gets the phone's session unchanged and the phone the
//! car's, and the key says nothing of its own.

mod common;

use std::time::Duration;

use cardroid_headunit::channels::service_discovery_response;
use cardroid_headunit::profile::CarProfile;
use cardroid_keyagent::agent::{Action, AgentEvent};
use cardroid_keyagent::car::{ChannelRole, VideoParams, classify, visible_area};
use cardroid_keyagent::config::AgentConfig;
use cardroid_keyagent::relay::Relay;
use cardroid_protocol::aap;
use cardroid_protocol::ids::*;
use cardroid_protocol::message::Message;
use common::*;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// An 800x480 aftermarket radio, as the desk car plays it.
fn radio_sdr() -> aap::ServiceDiscoveryResponse {
    service_discovery_response(&CarProfile::builtin("aftermarket-800x480").expect("profile"))
}

fn channel_of(sdr: &aap::ServiceDiscoveryResponse, role: ChannelRole) -> u8 {
    classify(sdr)
        .into_iter()
        .find_map(|(c, r)| (r == role).then_some(c))
        .expect("the radio offers it")
}

fn relay() -> Relay {
    Relay::new(AgentConfig::default())
}

fn to_car(actions: &[Action]) -> Vec<Message> {
    actions
        .iter()
        .filter_map(|a| match a {
            Action::ToCar(m) => Some(m.clone()),
            _ => None,
        })
        .collect()
}

fn to_phone(actions: &[Action]) -> Vec<Message> {
    actions
        .iter()
        .filter_map(|a| match a {
            Action::ToPhone(m) => Some(m.clone()),
            _ => None,
        })
        .collect()
}

fn events(actions: &[Action]) -> Vec<AgentEvent> {
    actions
        .iter()
        .filter_map(|a| match a {
            Action::Event(e) => Some(e.clone()),
            _ => None,
        })
        .collect()
}

/// A phone's discovery request as a real one is: name, label and its icons (some 800 bytes).
fn phone_discovery() -> Message {
    let req = aap::ServiceDiscoveryRequest {
        device_name: Some("Pixel Test".into()),
        label_text: Some("Pixel Test".into()),
        small_icon: Some(vec![0x89; 200]),
        medium_icon: Some(vec![0x50; 260]),
        large_icon: Some(vec![0x4e; 330]),
        ..Default::default()
    };
    Message::proto(CONTROL_CHANNEL, SERVICE_DISCOVERY_REQUEST, &req)
}

fn audio_focus_request(kind: i32) -> Message {
    let req = aap::AudioFocusRequestNotification { request: kind };
    Message::proto(CONTROL_CHANNEL, AUDIO_FOCUS_REQUEST, &req)
}

fn ping(id: u16, timestamp: i64) -> Message {
    let p = aap::PingRequest {
        timestamp,
        bug_report: None,
        data: None,
    };
    Message::proto(CONTROL_CHANNEL, id, &p)
}

fn start_index(channel: u8, session_id: i32, index: u32) -> Message {
    let s = aap::Start {
        session_id,
        configuration_index: index,
    };
    Message::proto(channel, MEDIA_START, &s)
}

/// The radio's video configuration answer: ready, 4096 frames unacknowledged, index 0.
fn radio_video_config(channel: u8) -> Message {
    let cfg = aap::Config {
        status: aap::config::Status::Ready as i32,
        max_unacked: Some(4096),
        configuration_indices: vec![0],
    };
    Message::proto(channel, MEDIA_CONFIG, &cfg)
}

fn radio_focus(channel: u8, mode: i32) -> Message {
    let n = aap::VideoFocusNotification {
        focus: Some(mode),
        unsolicited: Some(true),
    };
    Message::proto(channel, VIDEO_FOCUS_NOTIFICATION, &n)
}

fn batch_ack(channel: u8, count: u32) -> Message {
    let a = aap::Ack {
        session_id: 1,
        ack: Some(count),
        receive_timestamp_ns: Vec::new(),
    };
    Message::proto(channel, MEDIA_ACK, &a)
}

#[test]
fn every_message_crosses_unchanged_both_ways() {
    let sdr = radio_sdr();
    let video = channel_of(&sdr, ChannelRole::Video);
    let sensor = channel_of(&sdr, ChannelRole::Sensor);
    let mut r = relay();
    let mut out = r.on_phone_authenticated(ms(0));
    let mut phone_sent = Vec::new();
    let mut car_sent = Vec::new();
    let mut from_phone = |r: &mut Relay, m: Message, t: u64, out: &mut Vec<Action>| {
        phone_sent.push(m.clone());
        out.extend(r.on_phone_message(m, ms(t)));
    };
    from_phone(&mut r, phone_discovery(), 1, &mut out);
    out.extend(r.on_car_authenticated(ms(2)));
    let mut from_car = |r: &mut Relay, m: Message, t: u64, out: &mut Vec<Action>| {
        car_sent.push(m.clone());
        out.extend(r.on_car_message(m, ms(t)));
    };
    from_car(&mut r, sdr_message(&sdr), 3, &mut out);
    from_phone(&mut r, audio_focus_request(4), 4, &mut out);
    from_car(
        &mut r,
        Message::proto(
            CONTROL_CHANNEL,
            AUDIO_FOCUS_NOTIFICATION,
            &aap::AudioFocusNotification {
                focus_state: 3,
                unsolicited: Some(false),
            },
        ),
        5,
        &mut out,
    );
    for s in &sdr.services {
        let c = u8::try_from(s.id).unwrap();
        from_phone(&mut r, open(c), 6, &mut out);
        from_car(&mut r, open_ok(c), 7, &mut out);
    }
    from_phone(&mut r, setup(video, H264), 8, &mut out);
    from_car(&mut r, radio_video_config(video), 9, &mut out);
    from_car(&mut r, radio_focus(video, PROJECTED), 10, &mut out);
    from_phone(&mut r, sensor_request(DRIVING), 11, &mut out);
    from_phone(&mut r, start_index(video, 7, 0), 12, &mut out);
    from_phone(
        &mut r,
        Message::raw(video, MEDIA_CODEC_CONFIG, SPS_PPS.to_vec()),
        13,
        &mut out,
    );
    for n in 0..30u64 {
        let ts = 7_587_794_967 + n * 33_333;
        let frame = if n == 0 { IDR } else { P_SLICE };
        from_phone(&mut r, data(video, ts, frame), 14 + n, &mut out);
    }
    from_car(&mut r, batch_ack(video, 30), 50, &mut out);
    from_car(&mut r, ping(PING_REQUEST, 123_456), 51, &mut out);
    from_phone(&mut r, ping(PING_RESPONSE, 123_456), 52, &mut out);
    let batch = aap::SensorBatch {
        driving_status_data: vec![aap::DrivingStatusData { status: 0 }],
        ..Default::default()
    };
    from_car(
        &mut r,
        Message::proto(sensor, SENSOR_BATCH, &batch),
        53,
        &mut out,
    );
    assert_eq!(to_car(&out), phone_sent);
    assert_eq!(to_phone(&out), car_sent);
}

#[test]
fn phone_messages_wait_for_the_car_and_keep_their_order() {
    let mut r = relay();
    let mut out = r.on_phone_authenticated(ms(0));
    out.extend(r.on_phone_message(phone_discovery(), ms(1)));
    out.extend(r.on_phone_message(audio_focus_request(4), ms(2)));
    assert!(to_car(&out).is_empty(), "the car link is not ready");
    let out = r.on_car_authenticated(ms(3));
    assert_eq!(
        to_car(&out),
        vec![phone_discovery(), audio_focus_request(4)]
    );
}

/// A relayed session up to the phone's video: discovery, opens, video setup and start.
fn session(r: &mut Relay) -> (aap::ServiceDiscoveryResponse, Vec<Action>) {
    session_with(r, radio_sdr())
}

fn session_with(
    r: &mut Relay,
    sdr: aap::ServiceDiscoveryResponse,
) -> (aap::ServiceDiscoveryResponse, Vec<Action>) {
    let video = channel_of(&sdr, ChannelRole::Video);
    let mut out = r.on_phone_authenticated(ms(0));
    out.extend(r.on_phone_message(phone_discovery(), ms(1)));
    out.extend(r.on_car_authenticated(ms(2)));
    out.extend(r.on_car_message(sdr_message(&sdr), ms(3)));
    for s in &sdr.services {
        let c = u8::try_from(s.id).unwrap();
        out.extend(r.on_phone_message(open(c), ms(4)));
        out.extend(r.on_car_message(open_ok(c), ms(5)));
    }
    out.extend(r.on_phone_message(setup(video, H264), ms(6)));
    out.extend(r.on_car_message(radio_video_config(video), ms(7)));
    out.extend(r.on_car_message(radio_focus(video, PROJECTED), ms(8)));
    out.extend(r.on_phone_message(start_index(video, 7, 0), ms(9)));
    (sdr, out)
}

#[test]
fn the_relay_never_speaks_to_the_car_on_its_own() {
    let mut r = relay();
    session(&mut r);
    let mut out = Vec::new();
    for t in 1..=60 {
        out.extend(r.on_tick(Duration::from_secs(t)));
    }
    assert_eq!(to_car(&out), Vec::<Message>::new());
}

#[test]
fn the_cars_video_size_comes_from_its_discovery_and_the_phones_start() {
    let mut r = relay();
    let (_, out) = session(&mut r);
    assert_eq!(
        r.video(),
        Some(VideoParams {
            width: 800,
            height: 480,
            fps: 30,
            density: 170,
            config_index: 0,
        })
    );
    let ready: Vec<_> = events(&out)
        .into_iter()
        .filter(|e| matches!(e, AgentEvent::CarReady { .. }))
        .collect();
    assert_eq!(
        ready,
        vec![AgentEvent::CarReady {
            width: 800,
            height: 480,
            fps: 30
        }]
    );
    assert!(events(&out).contains(&AgentEvent::PhoneConnected {
        device_name: "Pixel Test".into()
    }));
}

#[test]
fn a_car_bye_bye_ends_after_the_phones_answer() {
    let mut r = relay();
    session(&mut r);
    let bye = Message::proto(
        CONTROL_CHANNEL,
        BYEBYE_REQUEST,
        &aap::ByeByeRequest { reason: 1 },
    );
    let out = r.on_car_message(bye.clone(), ms(100));
    assert_eq!(to_phone(&out), vec![bye]);
    assert!(!r.car_ended());
    let answer = Message::proto(CONTROL_CHANNEL, BYEBYE_RESPONSE, &aap::ByeByeResponse {});
    let out = r.on_phone_message(answer.clone(), ms(110));
    assert_eq!(to_car(&out), vec![answer]);
    assert!(r.car_ended());
}

// The video size cap (max_video_lines, 720): the key relays every frame decrypted and encrypted
// again, so a car offering several sizes has the phone choose among those within the cap.

#[test]
fn a_car_with_one_video_size_sees_its_discovery_unchanged() {
    let sdr = radio_sdr();
    let mut r = relay();
    r.on_phone_authenticated(ms(0));
    r.on_car_authenticated(ms(1));
    let out = r.on_car_message(sdr_message(&sdr), ms(2));
    assert_eq!(to_phone(&out), vec![sdr_message(&sdr)]);
}

fn video_config(res: aap::VideoCodecResolutionType) -> aap::VideoConfiguration {
    aap::VideoConfiguration {
        codec_resolution: Some(res as i32),
        frame_rate: Some(aap::VideoFrameRateType::VideoFps30 as i32),
        density: Some(170),
        ..Default::default()
    }
}

#[test]
fn a_car_with_several_sizes_offers_the_phone_only_those_within_the_cap() {
    use aap::VideoCodecResolutionType as R;
    let mut sdr = radio_sdr();
    let video = channel_of(&sdr, ChannelRole::Video);
    let sink = sdr
        .services
        .iter_mut()
        .find(|s| s.id == i32::from(video))
        .and_then(|s| s.media_sink_service.as_mut())
        .unwrap();
    sink.video_configs = vec![
        video_config(R::Video1920x1080),
        video_config(R::Video800x480),
        video_config(R::Video1280x720),
    ];
    let mut r = relay();
    r.on_phone_authenticated(ms(0));
    r.on_car_authenticated(ms(1));
    let out = r.on_car_message(sdr_message(&sdr), ms(2));
    let seen = to_phone(&out);
    let seen = aap::ServiceDiscoveryResponse::decode_from(&seen[0]);
    let configs = &seen
        .services
        .iter()
        .find(|s| s.id == i32::from(video))
        .and_then(|s| s.media_sink_service.as_ref())
        .unwrap()
        .video_configs;
    assert_eq!(
        configs
            .iter()
            .map(|c| c.codec_resolution)
            .collect::<Vec<_>>(),
        vec![Some(R::Video800x480 as i32), Some(R::Video1280x720 as i32)]
    );
    // The car's accepted indices, in the phone's list.
    let cfg = aap::Config {
        status: aap::config::Status::Ready as i32,
        max_unacked: Some(4),
        configuration_indices: vec![0, 1, 2],
    };
    let out = r.on_car_message(Message::proto(video, MEDIA_CONFIG, &cfg), ms(3));
    let got = aap::Config::decode_from(&to_phone(&out)[0]);
    assert_eq!(got.configuration_indices, vec![0, 1]);
    // The phone's choice, in the car's list.
    let out = r.on_phone_message(start_index(video, 7, 1), ms(4));
    let sent = aap::Start::decode_from(&to_car(&out)[0]);
    assert_eq!(sent.configuration_index, 2);
    assert_eq!(sent.session_id, 7);
    assert_eq!(r.video().map(|v| (v.width, v.height)), Some((1280, 720)));
}

#[test]
fn with_a_capped_video_the_cars_touches_reach_the_phone_in_the_videos_pixels() {
    // A 1920x1080 car offering 1080 and 720: the phone gets 720 only, and Android Auto takes a
    // touch as a pixel of the picture it draws (a tap on its settings in 1080-line pixels lands
    // half again lower, on its app launcher).
    use aap::VideoCodecResolutionType as R;
    let mut sdr = radio_sdr();
    let video = channel_of(&sdr, ChannelRole::Video);
    let input = channel_of(&sdr, ChannelRole::Input);
    for s in &mut sdr.services {
        if let Some(sink) = s
            .media_sink_service
            .as_mut()
            .filter(|_| s.id == i32::from(video))
        {
            sink.video_configs = vec![
                video_config(R::Video1920x1080),
                video_config(R::Video1280x720),
            ];
        }
        if let Some(screen) = s
            .input_source_service
            .as_mut()
            .and_then(|i| i.touchscreen.first_mut())
        {
            screen.width = 1920;
            screen.height = 1080;
        }
    }
    let mut r = relay();
    r.on_phone_authenticated(ms(0));
    r.on_car_authenticated(ms(1));
    let out = r.on_car_message(sdr_message(&sdr), ms(2));
    // The phone hears of a touchscreen of the video's size.
    let seen = aap::ServiceDiscoveryResponse::decode_from(&to_phone(&out)[0]);
    let screen = seen
        .services
        .iter()
        .find_map(|s| {
            s.input_source_service
                .as_ref()
                .and_then(|i| i.touchscreen.first())
        })
        .unwrap();
    assert_eq!((screen.width, screen.height), (1280, 720));
    r.on_phone_message(start_index(video, 7, 0), ms(3));
    assert_eq!(r.video().map(|v| (v.width, v.height)), Some((1280, 720)));
    // The settings button at 1080 lines' (60, 696) is at the picture's (40, 464).
    let out = r.on_car_message(touch_down(input, 60, 696), ms(4));
    let got = touch_reports_to_phone(&out, input);
    let p = &got[0].touch_event.as_ref().unwrap().pointer_data[0];
    assert_eq!((p.x, p.y), (40, 464));
}

/// Decoding a relayed message's body, for the tests.
trait DecodeFrom: Sized {
    fn decode_from(m: &Message) -> Self;
}

impl<T: prost::Message + Default> DecodeFrom for T {
    fn decode_from(m: &Message) -> T {
        T::decode(&m.body[..]).expect("a valid message")
    }
}

// Full screen: the companion's frames go into the phone's own stream; nothing else the car gets
// changes.

use cardroid_keyagent::mode::Mode;
use cardroid_keyagent::side::{ControlCode, SideMsg};

const SIDE_CONFIG: &[u8] = &[
    0, 0, 0, 1, 0x67, 0x42, 0x80, 0x1f, 0, 0, 0, 1, 0x68, 0xce, 0x06,
];
const SIDE_IDR: &[u8] = &[0, 0, 0, 1, 0x65, 0xaa, 0xbb];
const SIDE_P: &[u8] = &[0, 0, 0, 1, 0x41, 0xcc];
/// The phone's clock: its timestamps follow real time from this.
const PHONE_CLOCK: u64 = 7_000_000_000;

fn side_video(codec_config: bool, keyframe: bool, data: &[u8]) -> SideMsg {
    SideMsg::Video {
        timestamp_us: 0,
        keyframe,
        codec_config,
        data: data.to_vec(),
    }
}

fn to_side(actions: &[Action]) -> Vec<SideMsg> {
    actions
        .iter()
        .filter_map(|a| match a {
            Action::ToSide(m) => Some(m.clone()),
            _ => None,
        })
        .collect()
}

fn driving_batch(sensor: u8, status: i32) -> Message {
    let batch = aap::SensorBatch {
        driving_status_data: vec![aap::DrivingStatusData { status }],
        ..Default::default()
    };
    Message::proto(sensor, SENSOR_BATCH, &batch)
}

/// The test's phone and car, recording what each sent.
struct Rig {
    r: Relay,
    sdr: aap::ServiceDiscoveryResponse,
    video: u8,
    input: u8,
    sensor: u8,
    out: Vec<Action>,
    phone_sent: Vec<Message>,
    welcomed: bool,
}

impl Rig {
    fn new(config: AgentConfig) -> Rig {
        Rig::with_car(config, radio_sdr())
    }

    fn with_car(config: AgentConfig, car: aap::ServiceDiscoveryResponse) -> Rig {
        let mut r = Relay::new(config);
        let (sdr, out) = session_with(&mut r, car);
        let mut rig = Rig {
            video: channel_of(&sdr, ChannelRole::Video),
            input: channel_of(&sdr, ChannelRole::Input),
            sensor: channel_of(&sdr, ChannelRole::Sensor),
            r,
            sdr,
            out,
            phone_sent: Vec::new(),
            welcomed: false,
        };
        rig.car(driving_batch(rig.sensor, 0), 10);
        rig.phone(
            Message::raw(rig.video, MEDIA_CODEC_CONFIG, SPS_PPS.to_vec()),
            20,
        );
        for n in 0..5 {
            rig.phone_frame(30 + n * 33, if n == 0 { IDR } else { P_SLICE });
        }
        rig
    }

    fn phone(&mut self, m: Message, t: u64) {
        self.phone_sent.push(m.clone());
        let out = self.r.on_phone_message(m, ms(t));
        self.out.extend(out);
    }

    /// A phone frame stamped on its clock at `t` ms.
    fn phone_frame(&mut self, t: u64, bytes: &[u8]) {
        self.phone(data(self.video, PHONE_CLOCK + t * 1000, bytes), t);
    }

    fn car(&mut self, m: Message, t: u64) -> Vec<Action> {
        let out = self.r.on_car_message(m, ms(t));
        self.out.extend(out.clone());
        out
    }

    fn side(&mut self, m: SideMsg, t: u64) -> Vec<Action> {
        let mut out = self.r.on_side_message(m, ms(t));
        out.extend(self.r.on_tick(ms(t)));
        self.out.extend(out.clone());
        out
    }

    fn welcome(&mut self, t: u64) -> Vec<Action> {
        self.welcomed = true;
        let out = self.r.on_side_connected(ms(t));
        self.out.extend(out.clone());
        out
    }

    /// Full screen with the companion's keyframe and `frames` more frames, from `t` ms.
    fn full_screen(&mut self, t: u64, frames: u64) {
        if !self.welcomed {
            self.welcome(t);
        }
        self.side(SideMsg::Control(ControlCode::StartMirror), t + 1);
        assert_eq!(self.r.mode(), Mode::Mirror);
        self.side(side_video(true, false, SIDE_CONFIG), t + 10);
        self.side(side_video(false, true, SIDE_IDR), t + 11);
        for n in 0..frames {
            self.side(side_video(false, false, SIDE_P), t + 20 + n * 33);
        }
    }

    /// Back to Android Auto: the phone answers its focus with its configuration and keyframe.
    fn back(&mut self, t: u64, frames: u64) {
        self.side(SideMsg::Control(ControlCode::StopMirror), t);
        assert_eq!(self.r.mode(), Mode::Normal);
        self.phone(
            Message::raw(self.video, MEDIA_CODEC_CONFIG, SPS_PPS.to_vec()),
            t + 5,
        );
        for n in 0..frames {
            self.phone_frame(t + 10 + n * 33, if n == 0 { IDR } else { P_SLICE });
        }
    }

    fn video_to_car(&self) -> Vec<Message> {
        to_car(&self.out)
            .into_iter()
            .filter(|m| m.channel == self.video && m.id == MEDIA_DATA)
            .collect()
    }
}

fn timestamp(m: &Message) -> u64 {
    u64::from_be_bytes(m.body[..8].try_into().unwrap())
}

#[test]
fn a_companion_is_welcomed_with_the_cars_video() {
    let mut rig = Rig::new(AgentConfig::default());
    let out = rig.welcome(500);
    let welcome = to_side(&out)
        .into_iter()
        .find_map(|m| match m {
            SideMsg::Welcome { offer } => Some(offer),
            _ => None,
        })
        .expect("welcomed");
    assert_eq!(
        (welcome.width, welcome.height, welcome.fps, welcome.density),
        (800, 480, 30, 170)
    );
}

#[test]
fn full_screen_changes_only_the_video_data() {
    let mut rig = Rig::new(AgentConfig::default());
    rig.full_screen(1_000, 60);
    rig.back(4_000, 30);
    let car_got = to_car(&rig.out);
    let pictures =
        |m: &Message| m.channel == rig.video && (m.id == MEDIA_DATA || m.id == MEDIA_CODEC_CONFIG);
    // Everything but the pictures is the phone's, in its order.
    let other: Vec<_> = car_got.iter().filter(|m| !pictures(m)).cloned().collect();
    let phone_other: Vec<_> = rig
        .phone_sent
        .iter()
        .filter(|m| !pictures(m))
        .cloned()
        .collect();
    let session_start = to_car(&rig.out).iter().take_while(|m| !pictures(m)).count();
    assert_eq!(&other[session_start.min(other.len())..], &phone_other[..]);
    // The pictures: the phone's five, the companion's configuration and 61 frames, the phone's
    // configuration again and its 30.
    let configs: Vec<_> = car_got
        .iter()
        .filter(|m| m.channel == rig.video && m.id == MEDIA_CODEC_CONFIG)
        .map(|m| m.body.clone())
        .collect();
    assert_eq!(
        configs,
        vec![SPS_PPS.to_vec(), SIDE_CONFIG.to_vec(), SPS_PPS.to_vec()]
    );
    assert_eq!(rig.video_to_car().len(), 5 + 61 + 30);
}

#[test]
fn timestamps_keep_increasing_across_both_switches() {
    let mut rig = Rig::new(AgentConfig::default());
    rig.full_screen(1_000, 60);
    rig.back(4_000, 30);
    let ts: Vec<u64> = rig.video_to_car().iter().map(timestamp).collect();
    assert!(
        ts.windows(2).all(|w| w[1] > w[0]),
        "timestamps go back: {ts:?}"
    );
}

fn acks_to_phone(actions: &[Action], video: u8) -> Vec<u32> {
    to_phone(actions)
        .iter()
        .filter(|m| m.channel == video && m.id == MEDIA_ACK)
        .map(|m| aap::Ack::decode_from(m).ack.unwrap_or(0))
        .collect()
}

#[test]
fn the_cars_acks_reach_the_phone_only_for_its_frames() {
    let mut rig = Rig::new(AgentConfig::default());
    rig.full_screen(1_000, 9);
    // In flight: the phone's 5, the companion's 10 (its keyframe and 9).
    let out = rig.car(batch_ack(rig.video, 8), 1_500);
    assert_eq!(acks_to_phone(&out, rig.video), vec![5]);
    let out = rig.car(batch_ack(rig.video, 7), 1_600);
    assert_eq!(acks_to_phone(&out, rig.video), Vec::<u32>::new());
}

fn focus_to_phone(actions: &[Action], video: u8) -> Vec<i32> {
    to_phone(actions)
        .iter()
        .filter(|m| m.channel == video && m.id == VIDEO_FOCUS_NOTIFICATION)
        .filter_map(|m| aap::VideoFocusNotification::decode_from(m).focus)
        .collect()
}

#[test]
fn full_screen_takes_the_phones_focus_on_the_phones_link_only() {
    let mut rig = Rig::new(AgentConfig::default());
    let before = to_car(&rig.out).len();
    let from = rig.out.len();
    rig.full_screen(1_000, 0);
    assert_eq!(focus_to_phone(&rig.out[from..], rig.video), vec![NATIVE]);
    assert!(
        to_car(&rig.out)[before..]
            .iter()
            .all(|m| m.channel == rig.video && (m.id == MEDIA_DATA || m.id == MEDIA_CODEC_CONFIG)),
        "the car got only pictures"
    );
    let out = rig.side(SideMsg::Control(ControlCode::StopMirror), 2_000);
    assert_eq!(focus_to_phone(&out, rig.video), vec![PROJECTED]);
}

#[test]
fn the_cars_own_screen_during_full_screen_keeps_the_phone_out() {
    let mut rig = Rig::new(AgentConfig::default());
    rig.full_screen(1_000, 5);
    let out = rig.car(radio_focus(rig.video, NATIVE), 1_500);
    assert!(focus_to_phone(&out, rig.video).is_empty());
    // Only the stream's stop, as a phone's, no pictures.
    assert_eq!(stream_to_car(&out, rig.video), vec![None]);
    assert_eq!(to_car(&out).len(), 1);
    let out = rig.car(radio_focus(rig.video, PROJECTED), 2_000);
    assert!(focus_to_phone(&out, rig.video).is_empty());
    assert!(
        to_side(&out).contains(&SideMsg::Control(ControlCode::RequestKeyframe)),
        "the car needs a fresh picture"
    );
    assert_eq!(rig.r.mode(), Mode::Mirror);
}

/// The reverse camera during full screen: a phone sends no video while the car shows its own
/// screen, and starts its stream again, from its configuration and a keyframe, when the car
/// gives it back. The key does the same with the companion's stream.
#[test]
fn while_the_car_shows_its_own_screen_it_gets_no_pictures() {
    let mut rig = Rig::new(AgentConfig::default());
    rig.full_screen(1_000, 5);
    rig.car(radio_focus(rig.video, NATIVE), 1_500);
    let from = rig.out.len();
    for n in 0..10 {
        let key = n == 4;
        rig.side(
            side_video(false, key, if key { SIDE_IDR } else { SIDE_P }),
            1_600 + n * 33,
        );
    }
    rig.out.extend(rig.r.on_tick(ms(2_900)));
    assert!(
        to_car(&rig.out[from..]).is_empty(),
        "the car got pictures while it showed its own screen"
    );
    assert_eq!(rig.r.mode(), Mode::Mirror, "full screen stays on");

    let from = rig.out.len();
    let out = rig.car(radio_focus(rig.video, PROJECTED), 3_000);
    assert!(to_side(&out).contains(&SideMsg::Control(ControlCode::RequestKeyframe)));
    rig.side(side_video(false, false, SIDE_P), 3_010);
    rig.side(side_video(false, true, SIDE_IDR), 3_040);
    rig.side(side_video(false, false, SIDE_P), 3_073);
    let pictures: Vec<Message> = to_car(&rig.out[from..])
        .into_iter()
        .filter(|m| m.channel == rig.video)
        .collect();
    let ids: Vec<u16> = pictures.iter().map(|m| m.id).collect();
    assert_eq!(
        ids,
        vec![MEDIA_START, MEDIA_CODEC_CONFIG, MEDIA_DATA, MEDIA_DATA]
    );
    assert_eq!(pictures[1].body, SIDE_CONFIG);
    assert_eq!(&pictures[2].body[8..], SIDE_IDR);
    assert_eq!(&pictures[3].body[8..], SIDE_P);
}

fn stop(channel: u8) -> Message {
    Message::raw(channel, MEDIA_STOP, Vec::new())
}

/// The car's video stream as the car sees it: its starts (session, index) and stops, in order.
fn stream_to_car(actions: &[Action], video: u8) -> Vec<Option<(i32, u32)>> {
    to_car(actions)
        .iter()
        .filter(|m| m.channel == video && (m.id == MEDIA_START || m.id == MEDIA_STOP))
        .map(|m| {
            (m.id == MEDIA_START).then(|| {
                let s = aap::Start::decode_from(m);
                (s.session_id, s.configuration_index)
            })
        })
        .collect()
}

/// A phone that loses its video focus stops its stream. During full screen the car keeps
/// getting pictures in that stream: it must not hear it stopped, or a radio coming back from
/// its own screen (a reverse camera) finds Android Auto's video stopped and shows a notice of
/// its own instead of the picture.
#[test]
fn full_screen_keeps_the_cars_video_stream_started() {
    let mut rig = Rig::new(AgentConfig::default());
    rig.full_screen(1_000, 5);
    let from = rig.out.len();
    rig.phone(stop(rig.video), 1_600);
    assert_eq!(stream_to_car(&rig.out[from..], rig.video), vec![]);
    rig.side(side_video(false, false, SIDE_P), 1_700);
    assert_eq!(rig.r.mode(), Mode::Mirror);
}

/// The reverse camera during full screen, as a phone's stream goes through it: stopped while
/// the car shows its own screen, started again (the same configuration) when the car gives it
/// back, then the configuration and a keyframe.
#[test]
fn the_cars_own_screen_stops_and_starts_the_stream_as_a_phone_does() {
    let mut rig = Rig::new(AgentConfig::default());
    rig.full_screen(1_000, 5);
    rig.phone(stop(rig.video), 1_600);
    let from = rig.out.len();
    rig.car(radio_focus(rig.video, NATIVE), 2_000);
    assert_eq!(stream_to_car(&rig.out[from..], rig.video), vec![None]);
    let from = rig.out.len();
    rig.car(radio_focus(rig.video, PROJECTED), 3_000);
    rig.side(side_video(false, true, SIDE_IDR), 3_040);
    let car_got: Vec<u16> = to_car(&rig.out[from..])
        .iter()
        .filter(|m| m.channel == rig.video)
        .map(|m| m.id)
        .collect();
    assert_eq!(car_got, vec![MEDIA_START, MEDIA_CODEC_CONFIG, MEDIA_DATA]);
    // The phone started session 7 on index 0: the car's new session follows it.
    assert_eq!(
        stream_to_car(&rig.out[from..], rig.video),
        vec![Some((8, 0))]
    );
}

/// Back to Android Auto: the phone starts its stream again, and the car, whose stream never
/// stopped, hears it stopped first, as after a phone's own pause.
#[test]
fn back_to_android_auto_the_car_gets_a_stop_then_the_phones_start() {
    let mut rig = Rig::new(AgentConfig::default());
    rig.full_screen(1_000, 5);
    rig.phone(stop(rig.video), 1_600);
    let from = rig.out.len();
    rig.side(SideMsg::Control(ControlCode::StopMirror), 2_000);
    rig.phone(start_index(rig.video, 8, 0), 2_001);
    assert_eq!(
        stream_to_car(&rig.out[from..], rig.video),
        vec![None, Some((8, 0))]
    );
}

/// A reverse that also ends full screen (the car reports driving): the car hears the stream
/// stop once, at its own screen, and start once, when the phone has the screen again.
#[test]
fn a_reverse_that_ends_full_screen_stops_and_starts_the_stream_once() {
    let mut rig = Rig::new(AgentConfig::default());
    rig.full_screen(1_000, 5);
    rig.phone(stop(rig.video), 1_600);
    let from = rig.out.len();
    rig.car(radio_focus(rig.video, NATIVE), 2_000);
    rig.car(driving_batch(rig.sensor, 1), 2_100);
    rig.out.extend(rig.r.on_tick(ms(2_200)));
    assert_eq!(rig.r.mode(), Mode::Normal);
    let out = rig.car(radio_focus(rig.video, PROJECTED), 4_000);
    assert_eq!(focus_to_phone(&out, rig.video), vec![PROJECTED]);
    rig.phone(start_index(rig.video, 8, 0), 4_001);
    assert_eq!(
        stream_to_car(&rig.out[from..], rig.video),
        vec![None, Some((8, 0))]
    );
}

/// With Android Auto drawing behind full screen (its map in the launcher) the phone starts its
/// stream while the car shows the companion's: that start stays on the key.
#[test]
fn the_phones_start_during_full_screen_stays_on_the_key() {
    let mut rig = Rig::new(AgentConfig::default());
    rig.full_screen(1_000, 5);
    rig.phone(stop(rig.video), 1_600);
    let from = rig.out.len();
    rig.side(SideMsg::Control(ControlCode::KeepAndroidAuto), 2_000);
    rig.phone(start_index(rig.video, 8, 0), 2_001);
    assert_eq!(stream_to_car(&rig.out[from..], rig.video), vec![]);
    assert_eq!(rig.r.mode(), Mode::Mirror);
}

#[test]
fn driving_ends_full_screen() {
    let mut rig = Rig::new(AgentConfig::default());
    let from = rig.out.len();
    rig.full_screen(1_000, 5);
    rig.car(driving_batch(rig.sensor, 1), 1_500);
    let out = rig.r.on_tick(ms(1_600));
    rig.out.extend(out);
    assert_eq!(rig.r.mode(), Mode::Normal);
    assert_eq!(
        focus_to_phone(&rig.out[from..], rig.video),
        vec![NATIVE, PROJECTED]
    );
}

/// A reverse into a parking space: driving ends full screen, and parked again soon after,
/// full screen comes back by itself.
#[test]
fn full_screen_comes_back_when_parked_again_soon() {
    let mut rig = Rig::new(AgentConfig::default());
    rig.full_screen(1_000, 5);
    rig.car(driving_batch(rig.sensor, 1), 1_500);
    rig.out.extend(rig.r.on_tick(ms(1_600)));
    assert_eq!(rig.r.mode(), Mode::Normal);
    let out = rig.car(driving_batch(rig.sensor, 0), 30_000);
    assert_eq!(rig.r.mode(), Mode::Mirror);
    assert!(to_side(&out).contains(&SideMsg::Control(ControlCode::RequestKeyframe)));
}

#[test]
fn a_long_drive_does_not_bring_full_screen_back() {
    let mut rig = Rig::new(AgentConfig::default());
    rig.full_screen(1_000, 5);
    rig.car(driving_batch(rig.sensor, 1), 1_500);
    rig.r.on_tick(ms(1_600));
    rig.car(driving_batch(rig.sensor, 0), 1_500 + 10 * 60_000);
    assert_eq!(rig.r.mode(), Mode::Normal);
}

#[test]
fn leaving_full_screen_on_purpose_while_driving_keeps_it_closed() {
    let mut rig = Rig::new(AgentConfig::default());
    rig.full_screen(1_000, 5);
    rig.car(driving_batch(rig.sensor, 1), 1_500);
    rig.r.on_tick(ms(1_600));
    rig.side(SideMsg::Control(ControlCode::StopMirror), 2_000);
    rig.car(driving_batch(rig.sensor, 0), 30_000);
    assert_eq!(rig.r.mode(), Mode::Normal);
}

#[test]
fn passenger_mode_keeps_full_screen_while_driving() {
    let mut rig = Rig::new(AgentConfig {
        video_while_driving: true,
        ..AgentConfig::default()
    });
    rig.full_screen(1_000, 5);
    rig.car(driving_batch(rig.sensor, 1), 1_500);
    rig.r.on_tick(ms(1_600));
    assert_eq!(rig.r.mode(), Mode::Mirror);
}

fn touch_down(input: u8, x: u32, y: u32) -> Message {
    let report = aap::InputReport {
        timestamp: 1,
        touch_event: Some(aap::TouchEvent {
            pointer_data: vec![aap::touch_event::Pointer {
                x,
                y,
                pointer_id: 0,
            }],
            action_index: Some(0),
            action: Some(aap::PointerAction::ActionDown as i32),
        }),
        ..Default::default()
    };
    Message::proto(input, INPUT_REPORT, &report)
}

#[test]
fn car_touches_go_to_the_companion_in_full_screen_and_to_the_phone_after() {
    let mut rig = Rig::new(AgentConfig::default());
    rig.full_screen(1_000, 2);
    let out = rig.car(touch_down(rig.input, 400, 240), 1_500);
    assert!(to_phone(&out).iter().all(|m| m.id != INPUT_REPORT));
    assert!(
        to_side(&out)
            .iter()
            .any(|m| matches!(m, SideMsg::Touch { .. }))
    );
    rig.side(SideMsg::Control(ControlCode::StopMirror), 2_000);
    let touch = touch_down(rig.input, 400, 240);
    let out = rig.car(touch.clone(), 2_500);
    assert_eq!(
        to_phone(&out)
            .into_iter()
            .filter(|m| m.id == INPUT_REPORT)
            .collect::<Vec<_>>(),
        vec![touch],
        "unchanged, as the car sent it"
    );
    let _ = &rig.sdr;
}

#[test]
fn no_picture_from_the_companion_ends_full_screen_in_5_s() {
    let mut rig = Rig::new(AgentConfig::default());
    rig.welcome(1_000);
    rig.side(SideMsg::Control(ControlCode::StartMirror), 1_001);
    rig.r.on_tick(ms(5_000));
    assert_eq!(rig.r.mode(), Mode::Mirror);
    rig.r.on_tick(ms(6_100));
    assert_eq!(rig.r.mode(), Mode::Normal);
}

// Android Auto behind full screen (KeepAndroidAuto): it keeps its focus and draws for the
// companion's window; its layout and the companion's taps go to the phone's link only.

#[test]
fn the_companions_ping_is_answered() {
    let mut rig = Rig::new(AgentConfig::default());
    rig.welcome(500);
    let out = rig.side(SideMsg::Ping(7), 600);
    assert!(to_side(&out).contains(&SideMsg::Pong(7)));
}

fn ui_requests_to_phone(actions: &[Action], video: u8) -> usize {
    to_phone(actions)
        .iter()
        .filter(|m| m.channel == video && m.id == UPDATE_UI_CONFIG_REQUEST)
        .count()
}

#[test]
fn the_phones_reply_to_the_agents_layout_stays_on_the_key() {
    let mut rig = Rig::new(AgentConfig::default());
    rig.welcome(500);
    rig.side(SideMsg::Control(ControlCode::KeepAndroidAuto), 510);
    rig.full_screen(1_000, 2);
    let out = rig.side(
        SideMsg::AndroidAutoView {
            left: 0,
            top: 0,
            right: 400,
            bottom: 480,
        },
        1_200,
    );
    assert_eq!(ui_requests_to_phone(&out, rig.video), 1);
    let reply = Message::proto(
        rig.video,
        UPDATE_UI_CONFIG_REPLY,
        &aap::UpdateUiConfigReply::default(),
    );
    let out = rig.r.on_phone_message(reply.clone(), ms(1_250));
    assert!(to_car(&out).is_empty(), "the car never asked");
    // A layout the car asks for is the car's business: its answer crosses.
    let ask = Message::proto(
        rig.video,
        UPDATE_UI_CONFIG_REQUEST,
        &aap::UpdateUiConfigRequest::default(),
    );
    assert_eq!(
        to_phone(&rig.r.on_car_message(ask.clone(), ms(1_300))),
        vec![ask]
    );
    assert_eq!(
        to_car(&rig.r.on_phone_message(reply.clone(), ms(1_310))),
        vec![reply]
    );
}

#[test]
fn android_auto_kept_behind_full_screen_keeps_its_focus() {
    let mut rig = Rig::new(AgentConfig::default());
    rig.welcome(500);
    rig.side(SideMsg::Control(ControlCode::KeepAndroidAuto), 510);
    let from = rig.out.len();
    rig.full_screen(1_000, 2);
    assert!(focus_to_phone(&rig.out[from..], rig.video).is_empty());
    // Android Auto goes on drawing: its frames stay on the key, acknowledged.
    let cars = to_car(&rig.out).len();
    let before = rig.out.len();
    rig.phone_frame(1_500, P_SLICE);
    assert!(
        to_car(&rig.out)[cars..]
            .iter()
            .all(|m| m.body != data(rig.video, 0, P_SLICE).body)
    );
    assert_eq!(acks_to_phone(&rig.out[before..], rig.video), vec![1]);
    // Back to Android Auto: a fresh focus makes the phone restart from a keyframe.
    let from = rig.out.len();
    rig.side(SideMsg::Control(ControlCode::StopMirror), 2_000);
    assert_eq!(
        focus_to_phone(&rig.out[from..], rig.video),
        vec![NATIVE, PROJECTED]
    );
}

fn key_press(input: u8, keycode: u32, down: bool) -> Message {
    let report = aap::InputReport {
        timestamp: 7,
        key_event: Some(aap::KeyEvent {
            keys: vec![aap::key_event::Key {
                keycode,
                down,
                metastate: 0,
                longpress: Some(false),
            }],
        }),
        ..Default::default()
    };
    Message::proto(input, INPUT_REPORT, &report)
}

#[test]
fn in_full_screen_the_voice_and_phone_buttons_reach_android_auto() {
    // The steering wheel's voice and phone buttons start the assistant and answer or end calls
    // as without Car Droid: Android Auto gets them as the car's own, the companion does not.
    let mut rig = Rig::new(AgentConfig::default());
    rig.full_screen(1_000, 2);
    for (t, code) in [
        (1_500, 84),
        (1_550, 5),
        (1_600, 6),
        (1_650, 219),
        (1_700, 231),
        (1_750, 65540),
    ] {
        for down in [true, false] {
            let press = key_press(rig.input, code, down);
            let out = rig.car(press.clone(), t + u64::from(!down));
            assert_eq!(
                touch_reports_to_phone(&out, rig.input),
                vec![aap::InputReport::decode_from(&press)],
                "{code} to Android Auto"
            );
            assert!(
                to_side(&out)
                    .iter()
                    .all(|m| !matches!(m, SideMsg::Key { .. })),
                "{code} not to the companion"
            );
        }
    }
    // Next track is the companion's (the phone's player), not Android Auto's.
    let out = rig.car(key_press(rig.input, 87, true), 2_000);
    assert!(touch_reports_to_phone(&out, rig.input).is_empty());
    assert!(to_side(&out).iter().any(|m| matches!(
        m,
        SideMsg::Key {
            keycode: 87,
            down: true,
            ..
        }
    )));
}

/// The desk radio showing only part of its 800x480 video: 80 lines of margins (40 above, 40
/// below) and a touchscreen the size of the part it shows, 800x400.
fn radio_with_margins() -> aap::ServiceDiscoveryResponse {
    let mut sdr = radio_sdr();
    let video = channel_of(&sdr, ChannelRole::Video);
    for s in &mut sdr.services {
        if let Some(sink) = s
            .media_sink_service
            .as_mut()
            .filter(|_| s.id == i32::from(video))
        {
            for c in &mut sink.video_configs {
                c.height_margin = Some(80);
            }
        }
        if let Some(screen) = s
            .input_source_service
            .as_mut()
            .and_then(|i| i.touchscreen.first_mut())
        {
            screen.height = 400;
        }
    }
    sdr
}

fn areas(actions: &[Action]) -> Vec<[u16; 4]> {
    to_side(actions)
        .into_iter()
        .filter_map(|m| match m {
            SideMsg::VideoArea {
                left,
                top,
                right,
                bottom,
            } => Some([left, top, right, bottom]),
            _ => None,
        })
        .collect()
}

fn side_touch_points(actions: &[Action]) -> Vec<(u32, u32)> {
    to_side(actions)
        .into_iter()
        .filter_map(|m| match m {
            SideMsg::Touch { pointers, .. } => pointers.first().map(|p| (p.x, p.y)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_car_with_margins_gets_its_touches_in_the_part_it_shows() {
    // The car shows only the middle of the video, and its touchscreen covers that: a companion
    // that asks learns the part, and the car's touches land in it, as Android Auto takes them.
    let mut rig = Rig::with_car(AgentConfig::default(), radio_with_margins());
    let out = rig.welcome(900);
    assert!(areas(&out).is_empty(), "only to a companion that asks");
    assert_eq!(
        areas(&rig.side(SideMsg::AreaRequest, 950)),
        vec![[0, 40, 800, 440]]
    );
    rig.full_screen(1_000, 2);
    let out = rig.car(touch_down(rig.input, 400, 0), 1_500);
    assert_eq!(side_touch_points(&out), vec![(400, 40)]);
    let out = rig.car(touch_down(rig.input, 0, 399), 1_600);
    assert_eq!(side_touch_points(&out), vec![(0, 439)]);
}

#[test]
fn a_cars_own_margins_per_side_come_before_its_width_and_height_margins() {
    let mut sdr = radio_with_margins();
    let video = channel_of(&sdr, ChannelRole::Video);
    let params = VideoParams {
        width: 800,
        height: 480,
        fps: 30,
        density: 160,
        config_index: 0,
    };
    assert_eq!(visible_area(&sdr, video, &params), [0, 40, 800, 440]);
    for s in &mut sdr.services {
        if let Some(sink) = s.media_sink_service.as_mut() {
            for c in &mut sink.video_configs {
                c.ui_config = Some(aap::UiConfig {
                    margins: Some(aap::Insets {
                        left: Some(10),
                        right: Some(30),
                        top: None,
                        bottom: None,
                    }),
                    ..Default::default()
                });
            }
        }
    }
    assert_eq!(visible_area(&sdr, video, &params), [10, 0, 770, 480]);
    // Margins that would leave nothing count as none.
    for s in &mut sdr.services {
        if let Some(sink) = s.media_sink_service.as_mut() {
            for c in &mut sink.video_configs {
                c.ui_config = None;
                c.width_margin = Some(900);
            }
        }
    }
    assert_eq!(visible_area(&sdr, video, &params), [0, 0, 800, 480]);
}

#[test]
fn a_car_without_margins_shows_the_whole_video() {
    let mut rig = Rig::new(AgentConfig::default());
    rig.welcome(900);
    assert_eq!(
        areas(&rig.side(SideMsg::AreaRequest, 950)),
        vec![[0, 0, 800, 480]]
    );
    rig.full_screen(1_000, 2);
    let out = rig.car(touch_down(rig.input, 400, 240), 1_500);
    assert_eq!(side_touch_points(&out), vec![(400, 240)]);
}

fn touch_reports_to_phone(actions: &[Action], input: u8) -> Vec<aap::InputReport> {
    to_phone(actions)
        .iter()
        .filter(|m| m.channel == input && m.id == INPUT_REPORT)
        .map(aap::InputReport::decode_from)
        .collect()
}

#[test]
fn the_companions_taps_reach_android_auto() {
    use cardroid_keyagent::side::{Pointer, TouchKind};
    let mut rig = Rig::new(AgentConfig::default());
    rig.welcome(500);
    rig.side(SideMsg::Control(ControlCode::KeepAndroidAuto), 510);
    rig.full_screen(1_000, 2);
    let out = rig.side(
        SideMsg::Touch {
            timestamp_us: 5,
            kind: TouchKind::Down,
            action_index: 0,
            pointers: vec![Pointer {
                id: 0,
                x: 100,
                y: 200,
            }],
        },
        1_500,
    );
    let reports = touch_reports_to_phone(&out, rig.input);
    assert_eq!(reports.len(), 1);
    let p = &reports[0].touch_event.as_ref().unwrap().pointer_data[0];
    assert_eq!((p.x, p.y), (100, 200));
    assert!(to_car(&out).iter().all(|m| m.id != INPUT_REPORT));
}
