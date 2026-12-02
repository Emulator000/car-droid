mod common;

use cardroid_headunit::channels::ch;
use cardroid_keyagent::AgentConfig;
use cardroid_keyagent::phone::{PhoneEvent, PhoneSide};
use cardroid_keyagent::pipe::Unit;
use cardroid_protocol::aap;
use cardroid_protocol::ids::*;
use cardroid_protocol::message::Message;
use common::*;

fn new_phone() -> PhoneSide {
    PhoneSide::new(&AgentConfig::default())
}

fn hello() -> PhoneEvent {
    PhoneEvent::Hello {
        device_name: "Pixel Test".into(),
    }
}

fn sends(events: &[PhoneEvent]) -> Vec<&Message> {
    events
        .iter()
        .filter_map(|e| match e {
            PhoneEvent::Send(m) => Some(m),
            _ => None,
        })
        .collect()
}

fn for_car(events: &[PhoneEvent]) -> Vec<&Message> {
    events
        .iter()
        .filter_map(|e| match e {
            PhoneEvent::ForCar(m) => Some(m),
            _ => None,
        })
        .collect()
}

fn errors(events: &[PhoneEvent]) -> Vec<(u8, u16)> {
    events
        .iter()
        .filter_map(|e| match e {
            PhoneEvent::Error { channel, id, .. } => Some((*channel, *id)),
            _ => None,
        })
        .collect()
}

fn ack_of(m: &Message) -> aap::Ack {
    assert_eq!(m.id, MEDIA_ACK);
    assert!(!m.control);
    m.decode().expect("ACK body")
}

fn focus_of(m: &Message) -> aap::VideoFocusNotification {
    assert_eq!((m.channel, m.id), (ch::VIDEO, VIDEO_FOCUS_NOTIFICATION));
    assert!(!m.control, "a media message, not a control message");
    m.decode().expect("VIDEO_FOCUS_NOTIFICATION body")
}

/// A phone side whose discovery was answered with the generic car's response.
fn connected_with_index(video_config_index: u32) -> PhoneSide {
    let mut phone = new_phone();
    phone.set_car_sdr(&car_sdr(), video_config_index);
    phone.on_message(discovery_request());
    phone
}

fn connected() -> PhoneSide {
    connected_with_index(0)
}

/// A phone side whose video stream started with `session_id`.
fn video_started(session_id: i32) -> PhoneSide {
    let mut phone = connected();
    phone.on_message(open(ch::VIDEO));
    phone.on_message(setup(ch::VIDEO, H264));
    assert_eq!(
        phone.on_message(start(ch::VIDEO, session_id)),
        vec![PhoneEvent::VideoStarted]
    );
    phone
}

/// The unit a started video stream makes of one `MEDIA_DATA` carrying `bytes`.
fn video_unit(phone: &mut PhoneSide, bytes: &[u8]) -> Unit {
    let ev = phone.on_message(data(ch::VIDEO, 0, bytes));
    match ev.as_slice() {
        [PhoneEvent::Send(_), PhoneEvent::VideoUnit(unit)] => unit.clone(),
        other => panic!("expected ACK and unit, got {other:?}"),
    }
}

#[test]
fn discovery_answered_with_car_response() {
    let mut phone = new_phone();
    let sdr = car_sdr();
    assert!(
        phone.set_car_sdr(&sdr, 0).is_empty(),
        "nothing to answer yet"
    );
    let ev = phone.on_message(discovery_request());
    assert!(ev.contains(&hello()));
    let out = sends(&ev);
    assert_eq!(out.len(), 1);
    assert_eq!((out[0].channel, out[0].id), (0, SERVICE_DISCOVERY_RESPONSE));
    assert!(!out[0].control);
    let answer: aap::ServiceDiscoveryResponse = out[0].decode().unwrap();
    assert_eq!(answer, sdr, "the car's response, identity included");
    assert_eq!(
        out[0].body,
        Message::proto(0, SERVICE_DISCOVERY_RESPONSE, &sdr).body
    );
    assert!(for_car(&ev).is_empty());
}

#[test]
fn discovery_held_until_car_known() {
    let mut phone = new_phone();
    assert_eq!(phone.on_message(discovery_request()), vec![hello()]);

    let sdr = car_sdr();
    let ev = phone.set_car_sdr(&sdr, 0);
    let out = sends(&ev);
    assert_eq!(out.len(), 1);
    assert_eq!((out[0].channel, out[0].id), (0, SERVICE_DISCOVERY_RESPONSE));
    assert_eq!(
        out[0].decode::<aap::ServiceDiscoveryResponse>().unwrap(),
        sdr
    );

    // Answered exactly once.
    assert!(phone.set_car_sdr(&sdr, 0).is_empty());
    let ev = phone.on_message(discovery_request());
    assert!(sends(&ev).is_empty());
    assert_eq!(errors(&ev), vec![(0, SERVICE_DISCOVERY_REQUEST)]);
}

#[test]
fn core_channels_open_locally() {
    let mut phone = connected();
    for channel in [
        ch::SENSOR,
        ch::VIDEO,
        ch::INPUT,
        ch::AUDIO_MEDIA,
        ch::AUDIO_GUIDANCE,
        ch::AUDIO_SYSTEM,
    ] {
        let ev = phone.on_message(open(channel));
        assert_eq!(ev.len(), 1, "channel {channel}: {ev:?}");
        let out = sends(&ev);
        assert_eq!(out.len(), 1);
        assert_eq!(
            (out[0].channel, out[0].id),
            (channel, CHANNEL_OPEN_RESPONSE)
        );
        assert!(
            out[0].control,
            "channel open responses carry the control flag"
        );
        let resp: aap::ChannelOpenResponse = out[0].decode().unwrap();
        assert_eq!(resp.status, aap::MessageStatus::StatusSuccess as i32);
    }
}

#[test]
fn relay_channel_open_goes_to_car() {
    let mut phone = connected();
    for channel in [ch::MIC, ch::NAV_STATUS, ch::MEDIA_STATUS, 200] {
        assert_eq!(
            phone.on_message(open(channel)),
            vec![PhoneEvent::OpenOnCar(channel)],
            "channel {channel}"
        );
    }
    // What the phone then sends on those channels goes to the car unchanged.
    let mic = Message::raw(ch::MIC, MIC_REQUEST, vec![8, 1, 16, 0]);
    assert_eq!(phone.on_message(mic.clone()), vec![PhoneEvent::ForCar(mic)]);
    let mic_setup = setup(ch::MIC, PCM);
    assert_eq!(
        phone.on_message(mic_setup.clone()),
        vec![PhoneEvent::ForCar(mic_setup)]
    );
}

#[test]
fn video_setup_gets_deep_window_and_car_config_index() {
    let mut phone = connected_with_index(2);
    phone.on_message(open(ch::VIDEO));
    let ev = phone.on_message(setup(ch::VIDEO, H264));
    assert_eq!(ev.len(), 2);
    let out = sends(&ev);
    assert_eq!(out.len(), 2);
    assert_eq!((out[0].channel, out[0].id), (ch::VIDEO, MEDIA_CONFIG));
    let cfg: aap::Config = out[0].decode().unwrap();
    assert_eq!(cfg.status, aap::config::Status::Ready as i32);
    assert_eq!(cfg.max_unacked, Some(4));
    assert_eq!(cfg.configuration_indices, vec![2]);
    assert_eq!(focus_of(out[1]).focus, Some(PROJECTED));

    phone.on_message(open(ch::AUDIO_MEDIA));
    let ev = phone.on_message(setup(ch::AUDIO_MEDIA, PCM));
    let out = sends(&ev);
    assert_eq!(out.len(), 1, "no focus notification for audio");
    assert_eq!((out[0].channel, out[0].id), (ch::AUDIO_MEDIA, MEDIA_CONFIG));
    let cfg: aap::Config = out[0].decode().unwrap();
    assert_eq!(cfg.status, aap::config::Status::Ready as i32);
    assert_eq!(cfg.max_unacked, Some(10));
    assert_eq!(cfg.configuration_indices, vec![0]);
}

#[test]
fn every_frame_is_acked_at_once() {
    let mut phone = video_started(7);
    let ev = phone.on_message(Message::raw(
        ch::VIDEO,
        MEDIA_CODEC_CONFIG,
        SPS_PPS.to_vec(),
    ));
    assert_eq!(ev.len(), 2);
    let ack = ack_of(sends(&ev)[0]);
    assert_eq!((ack.session_id, ack.ack), (7, Some(1)));
    assert_eq!(sends(&ev)[0].channel, ch::VIDEO);
    assert_eq!(
        ev[1],
        PhoneEvent::VideoUnit(Unit {
            data: SPS_PPS.to_vec(),
            keyframe: false,
            codec_config: true,
        })
    );

    // Far more frames than the window: each is acknowledged on arrival.
    for i in 0..20u64 {
        let bytes = if i == 0 { IDR } else { P_SLICE };
        let ev = phone.on_message(data(ch::VIDEO, i * 33_333, bytes));
        assert_eq!(ev.len(), 2, "frame {i}: {ev:?}");
        let ack = ack_of(sends(&ev)[0]);
        assert_eq!((ack.session_id, ack.ack), (7, Some(1)));
        assert_eq!(
            ev[1],
            PhoneEvent::VideoUnit(Unit {
                data: bytes.to_vec(),
                keyframe: i == 0,
                codec_config: false,
            })
        );
    }

    phone.on_message(open(ch::AUDIO_MEDIA));
    phone.on_message(setup(ch::AUDIO_MEDIA, PCM));
    assert_eq!(
        phone.on_message(start(ch::AUDIO_MEDIA, 9)),
        vec![PhoneEvent::AudioStarted {
            channel: ch::AUDIO_MEDIA
        }]
    );
    for _ in 0..15 {
        let ev = phone.on_message(data(ch::AUDIO_MEDIA, 0, &[0u8; 64]));
        assert_eq!(ev.len(), 2);
        let out = sends(&ev);
        assert_eq!(out[0].channel, ch::AUDIO_MEDIA);
        let ack = ack_of(out[0]);
        assert_eq!((ack.session_id, ack.ack), (9, Some(1)));
        assert_eq!(
            ev[1],
            PhoneEvent::AudioUnit {
                channel: ch::AUDIO_MEDIA,
                unit: Unit {
                    data: vec![0u8; 64],
                    keyframe: false,
                    codec_config: false,
                },
                timestamp_us: Some(0),
            }
        );
    }
}

#[test]
fn audio_units_keep_the_phones_timestamp() {
    let mut phone = connected();
    phone.on_message(open(ch::AUDIO_MEDIA));
    phone.on_message(setup(ch::AUDIO_MEDIA, PCM));
    phone.on_message(start(ch::AUDIO_MEDIA, 9));
    let ev = phone.on_message(data(ch::AUDIO_MEDIA, 123_456_789, &[0u8; 64]));
    assert!(
        matches!(
            &ev[1],
            PhoneEvent::AudioUnit {
                timestamp_us: Some(123_456_789),
                ..
            }
        ),
        "{ev:?}"
    );
}

#[test]
fn keyframe_flag_from_nal_type() {
    let mut phone = video_started(1);
    assert!(video_unit(&mut phone, IDR).keyframe, "4-byte start code");
    assert!(
        video_unit(&mut phone, &[0, 0, 1, 0x65, 0x88]).keyframe,
        "3-byte start code"
    );
    assert!(
        video_unit(&mut phone, &[0, 0, 1, 0x25]).keyframe,
        "other nal_ref_idc"
    );
    assert!(!video_unit(&mut phone, P_SLICE).keyframe);
    // Access unit delimiter, SPS, PPS, then the IDR slice.
    let mut au = vec![0, 0, 0, 1, 0x09, 0xf0];
    au.extend_from_slice(SPS_PPS);
    au.extend_from_slice(&[0, 0, 1, 0x65, 0xb8]);
    assert!(
        video_unit(&mut phone, &au).keyframe,
        "IDR after other NAL units"
    );
    // Short and malformed data: no keyframe, no panic.
    for bytes in [
        &[][..],
        &[0],
        &[0, 0, 1],
        &[0, 0, 0, 1],
        &[0x65, 0x65, 0x65],
        &[0, 0, 2, 0x65],
        &[0xff; 9],
    ] {
        assert!(!video_unit(&mut phone, bytes).keyframe, "{bytes:?}");
    }

    // A codec configuration is never a keyframe, whatever it carries.
    let mut config = SPS_PPS.to_vec();
    config.extend_from_slice(IDR);
    let ev = phone.on_message(Message::raw(ch::VIDEO, MEDIA_CODEC_CONFIG, config.clone()));
    assert_eq!(
        ev[1],
        PhoneEvent::VideoUnit(Unit {
            data: config,
            keyframe: false,
            codec_config: true,
        })
    );

    // Audio is never scanned.
    phone.on_message(open(ch::AUDIO_GUIDANCE));
    phone.on_message(setup(ch::AUDIO_GUIDANCE, PCM));
    phone.on_message(start(ch::AUDIO_GUIDANCE, 2));
    let ev = phone.on_message(data(ch::AUDIO_GUIDANCE, 0, IDR));
    assert!(matches!(
        &ev[1],
        PhoneEvent::AudioUnit { unit, .. } if !unit.keyframe
    ));
}

#[test]
fn sensors_forwarded_only_when_requested() {
    let mut phone = connected();
    let batch = aap::SensorBatch {
        driving_status_data: vec![aap::DrivingStatusData { status: 1 }],
        night_mode_data: vec![aap::NightModeData {
            night_mode: Some(true),
        }],
        speed_data: vec![aap::SpeedData {
            speed_e3: 12_000,
            cruise_engaged: None,
            cruise_set_speed: None,
        }],
        ..Default::default()
    };
    assert!(phone.sensor_batch(&batch).is_empty(), "nothing requested");

    phone.on_message(open(ch::SENSOR));
    let ev = phone.on_message(sensor_request(DRIVING));
    let out = sends(&ev);
    assert_eq!(out.len(), 1);
    assert_eq!((out[0].channel, out[0].id), (ch::SENSOR, SENSOR_RESPONSE));
    let resp: aap::SensorResponse = out[0].decode().unwrap();
    assert_eq!(resp.status, aap::MessageStatus::StatusSuccess as i32);
    assert!(ev.contains(&PhoneEvent::SensorsWanted(DRIVING)));

    let out = phone.sensor_batch(&batch);
    assert_eq!(out.len(), 1);
    assert_eq!((out[0].channel, out[0].id), (ch::SENSOR, SENSOR_BATCH));
    let sent: aap::SensorBatch = out[0].decode().unwrap();
    assert_eq!(
        sent,
        aap::SensorBatch {
            driving_status_data: batch.driving_status_data.clone(),
            ..Default::default()
        }
    );

    // Nothing requested left in the batch: nothing sent.
    let night_only = aap::SensorBatch {
        night_mode_data: batch.night_mode_data.clone(),
        ..Default::default()
    };
    assert!(phone.sensor_batch(&night_only).is_empty());

    phone.on_message(sensor_request(NIGHT));
    let sent: aap::SensorBatch = phone.sensor_batch(&batch)[0].decode().unwrap();
    assert_eq!(
        sent,
        aap::SensorBatch {
            driving_status_data: batch.driving_status_data.clone(),
            night_mode_data: batch.night_mode_data.clone(),
            ..Default::default()
        }
    );
}

#[test]
fn audio_focus_goes_to_car() {
    let mut phone = connected();
    let req = aap::AudioFocusRequestNotification {
        request: aap::AudioFocusRequestType::AudioFocusGain as i32,
    };
    let m = Message::proto(0, AUDIO_FOCUS_REQUEST, &req);
    assert_eq!(phone.on_message(m.clone()), vec![PhoneEvent::ForCar(m)]);
    // Byte for byte, even what the agent could not decode.
    let odd = Message::raw(0, AUDIO_FOCUS_REQUEST, vec![0xff]);
    assert_eq!(phone.on_message(odd.clone()), vec![PhoneEvent::ForCar(odd)]);

    let nav = aap::NavFocusRequestNotification {
        focus_type: Some(aap::NavFocusType::NavFocusProjected as i32),
    };
    let voice = aap::VoiceSessionNotification {
        status: Some(aap::VoiceSessionStatus::VoiceSessionStart as i32),
    };
    for m in [
        Message::proto(0, NAV_FOCUS_REQUEST, &nav),
        Message::proto(0, VOICE_SESSION_NOTIFICATION, &voice),
    ] {
        assert_eq!(phone.on_message(m.clone()), vec![PhoneEvent::ForCar(m)]);
    }
}

#[test]
fn video_focus_native_on_request() {
    let mut phone = connected();
    phone.on_message(open(ch::VIDEO));
    // Not configured yet: the desired focus is kept for the notification after SETUP.
    assert!(phone.video_focus(false).is_empty());
    let ev = phone.on_message(setup(ch::VIDEO, H264));
    assert_eq!(focus_of(sends(&ev)[1]).focus, Some(NATIVE));

    // The phone asks for its screen back: the agent decides who answers.
    let request = |mode: Option<i32>| {
        let req = aap::VideoFocusRequestNotification {
            mode,
            reason: Some(aap::VideoFocusReason::Unknown as i32),
            ..Default::default()
        };
        Message::proto(ch::VIDEO, VIDEO_FOCUS_REQUEST, &req)
    };
    let ev = phone.on_message(request(Some(PROJECTED)));
    assert_eq!(ev, vec![PhoneEvent::VideoFocusRequest { projected: true }]);
    // Answered by the agent (in mirror mode), it gets the car's (native) focus.
    let out = phone.answer_focus_request();
    assert_eq!(out.len(), 1);
    let n = focus_of(&out[0]);
    assert_eq!(n.focus, Some(NATIVE));
    assert_eq!(n.unsolicited, Some(false));

    let out = phone.video_focus(true);
    assert_eq!(out.len(), 1);
    let n = focus_of(&out[0]);
    assert_eq!(n.focus, Some(PROJECTED));
    assert_eq!(n.unsolicited, Some(true));
    assert_eq!(
        focus_of(&phone.answer_focus_request()[0]).focus,
        Some(PROJECTED)
    );

    // Asking for the car's own screen ("exit"), or for no mode at all, gives the screen up.
    for mode in [Some(NATIVE), None] {
        let ev = phone.on_message(request(mode));
        assert_eq!(ev, vec![PhoneEvent::VideoFocusRequest { projected: false }]);
    }

    let out = phone.video_focus(false);
    assert_eq!(focus_of(&out[0]).focus, Some(NATIVE));

    // Before SETUP there is nothing to answer on.
    assert!(connected().answer_focus_request().is_empty());
}

#[test]
fn start_and_stop_become_events() {
    let mut phone = video_started(1);
    let stop = Message::proto(ch::VIDEO, MEDIA_STOP, &aap::Stop {});
    assert_eq!(phone.on_message(stop), vec![PhoneEvent::VideoStopped]);
    // No frames after STOP until the next START.
    let ev = phone.on_message(data(ch::VIDEO, 0, IDR));
    assert!(sends(&ev).is_empty());
    assert_eq!(errors(&ev), vec![(ch::VIDEO, MEDIA_DATA)]);
    assert_eq!(
        phone.on_message(start(ch::VIDEO, 3)),
        vec![PhoneEvent::VideoStarted]
    );
    let ev = phone.on_message(data(ch::VIDEO, 0, IDR));
    assert_eq!(ack_of(sends(&ev)[0]).session_id, 3);

    phone.on_message(open(ch::AUDIO_SYSTEM));
    phone.on_message(setup(ch::AUDIO_SYSTEM, PCM));
    let ev = phone.on_message(start(ch::AUDIO_SYSTEM, 4));
    assert_eq!(
        ev,
        vec![PhoneEvent::AudioStarted {
            channel: ch::AUDIO_SYSTEM
        }]
    );
    let stop = Message::proto(ch::AUDIO_SYSTEM, MEDIA_STOP, &aap::Stop {});
    assert_eq!(
        phone.on_message(stop),
        vec![PhoneEvent::AudioStopped {
            channel: ch::AUDIO_SYSTEM
        }]
    );
}

#[test]
fn media_before_start_is_an_error() {
    let mut phone = connected();
    phone.on_message(open(ch::VIDEO));
    phone.on_message(setup(ch::VIDEO, H264));
    let ev = phone.on_message(Message::raw(
        ch::VIDEO,
        MEDIA_CODEC_CONFIG,
        SPS_PPS.to_vec(),
    ));
    assert!(sends(&ev).is_empty(), "no session to acknowledge");
    assert_eq!(errors(&ev), vec![(ch::VIDEO, MEDIA_CODEC_CONFIG)]);
}

#[test]
fn key_bindings_answered_locally() {
    let mut phone = connected();
    phone.on_message(open(ch::INPUT));
    let req = aap::KeyBindingRequest {
        keycodes: vec![3, 4],
    };
    let ev = phone.on_message(Message::proto(ch::INPUT, KEY_BINDING_REQUEST, &req));
    assert_eq!(ev.len(), 1);
    let out = sends(&ev);
    assert_eq!(
        (out[0].channel, out[0].id),
        (ch::INPUT, KEY_BINDING_RESPONSE)
    );
    let resp: aap::KeyBindingResponse = out[0].decode().unwrap();
    assert_eq!(resp.status, 0);
}

#[test]
fn phone_ping_answered_locally() {
    let mut phone = connected();
    let req = aap::PingRequest {
        timestamp: 424_242,
        bug_report: None,
        data: None,
    };
    let ev = phone.on_message(Message::proto(0, PING_REQUEST, &req));
    assert!(for_car(&ev).is_empty());
    let out = sends(&ev);
    assert_eq!(out.len(), 1);
    assert_eq!((out[0].channel, out[0].id), (0, PING_RESPONSE));
    let resp: aap::PingResponse = out[0].decode().unwrap();
    assert_eq!(resp.timestamp, 424_242);
}

#[test]
fn byebye_both_ways() {
    let mut phone = connected();
    let req = aap::ByeByeRequest {
        reason: aap::ByeByeReason::UserSelection as i32,
    };
    let ev = phone.on_message(Message::proto(0, BYEBYE_REQUEST, &req));
    let out = sends(&ev);
    assert_eq!(out.len(), 1);
    assert_eq!((out[0].channel, out[0].id), (0, BYEBYE_RESPONSE));
    assert!(ev.contains(&PhoneEvent::ByeBye));
    assert!(for_car(&ev).is_empty());

    let mut phone = connected();
    let out = phone.start_byebye();
    assert_eq!(out.len(), 1);
    assert_eq!((out[0].channel, out[0].id), (0, BYEBYE_REQUEST));
    let req: aap::ByeByeRequest = out[0].decode().unwrap();
    assert_eq!(req.reason, aap::ByeByeReason::UserSelection as i32);
    let resp = Message::proto(0, BYEBYE_RESPONSE, &aap::ByeByeResponse::default());
    assert_eq!(phone.on_message(resp), vec![PhoneEvent::ByeBye]);
}

#[test]
fn relay_traffic_goes_to_car_unchanged() {
    let mut phone = connected();
    let cases = [
        Message::raw(ch::NAV_STATUS, 0x8001, vec![1, 2, 3]),
        Message::raw(ch::MEDIA_STATUS, 0x8003, vec![4, 5]).control(),
        Message::raw(200, 0x1234, vec![0xde, 0xad, 0xbe, 0xef]).control(),
        Message::raw(0, 0x7777, vec![8, 1]),
        // Unknown messages on the agent's own channels.
        Message::raw(ch::VIDEO, 0x8042, vec![5]),
        Message::raw(ch::AUDIO_MEDIA, VIDEO_FOCUS_REQUEST, vec![8, 1]),
        Message::raw(ch::INPUT, 0x8099, vec![]),
        Message::raw(ch::SENSOR, 0x8077, vec![9]).plain(),
    ];
    for m in cases {
        assert_eq!(
            phone.on_message(m.clone()),
            vec![PhoneEvent::ForCar(m.clone())],
            "{m:?}"
        );
    }
}

#[test]
fn malformed_bodies_are_errors_not_panics() {
    let garbage = vec![0xff];
    let cases = [
        (0, SERVICE_DISCOVERY_REQUEST),
        (0, PING_REQUEST),
        (0, BYEBYE_REQUEST),
        (ch::VIDEO, CHANNEL_OPEN_REQUEST),
        (ch::VIDEO, MEDIA_SETUP),
        (ch::VIDEO, MEDIA_START),
        (ch::VIDEO, MEDIA_STOP),
        (ch::VIDEO, VIDEO_FOCUS_REQUEST),
        (ch::SENSOR, SENSOR_REQUEST),
        (ch::INPUT, KEY_BINDING_REQUEST),
    ];
    for (channel, id) in cases {
        let mut phone = if id == SERVICE_DISCOVERY_REQUEST {
            let mut phone = new_phone();
            phone.set_car_sdr(&car_sdr(), 0);
            phone
        } else {
            connected()
        };
        let ev = phone.on_message(Message::raw(channel, id, garbage.clone()));
        assert_eq!(ev.len(), 1, "channel {channel} id {id:#x}: {ev:?}");
        assert_eq!(
            errors(&ev),
            vec![(channel, id)],
            "channel {channel} id {id:#x}"
        );
    }

    // A malformed discovery request does not use up the answer.
    let mut phone = new_phone();
    phone.set_car_sdr(&car_sdr(), 0);
    phone.on_message(Message::raw(0, SERVICE_DISCOVERY_REQUEST, garbage.clone()));
    assert_eq!(sends(&phone.on_message(discovery_request())).len(), 1);

    // A frame too short for its timestamp is still acknowledged, so the phone's window
    // stays whole, and reported.
    let mut phone = video_started(5);
    let ev = phone.on_message(Message::raw(ch::VIDEO, MEDIA_DATA, vec![0, 0, 0]));
    assert_eq!(ev.len(), 2);
    assert_eq!(ack_of(sends(&ev)[0]).session_id, 5);
    assert_eq!(errors(&ev), vec![(ch::VIDEO, MEDIA_DATA)]);
    // The session goes on.
    let ev = phone.on_message(data(ch::VIDEO, 0, IDR));
    assert!(matches!(&ev[1], PhoneEvent::VideoUnit(u) if u.keyframe));
}

/// The sequence `cardroid-fakephone` sends, start to finish.
#[test]
fn fake_phone_sequence_is_handled() {
    let mut phone = new_phone();
    assert_eq!(phone.on_message(discovery_request()), vec![hello()]);
    let sdr = car_sdr();
    let ev = phone.set_car_sdr(&sdr, 0);
    assert_eq!(sends(&ev).len(), 1);

    let mut local = Vec::new();
    let mut on_car = Vec::new();
    for service in &sdr.services {
        let channel = u8::try_from(service.id).unwrap();
        for e in phone.on_message(open(channel)) {
            match e {
                PhoneEvent::Send(m) if m.id == CHANNEL_OPEN_RESPONSE => local.push(m.channel),
                PhoneEvent::OpenOnCar(c) => on_car.push(c),
                other => panic!("unexpected {other:?}"),
            }
        }
    }
    local.sort_unstable();
    assert_eq!(
        local,
        vec![
            ch::SENSOR,
            ch::VIDEO,
            ch::INPUT,
            ch::AUDIO_MEDIA,
            ch::AUDIO_GUIDANCE,
            ch::AUDIO_SYSTEM
        ]
    );
    assert_eq!(on_car, vec![ch::MIC, ch::NAV_STATUS, ch::MEDIA_STATUS]);

    assert_eq!(sends(&phone.on_message(setup(ch::VIDEO, H264))).len(), 2);
    assert_eq!(
        sends(&phone.on_message(setup(ch::AUDIO_MEDIA, PCM))).len(),
        1
    );
    for sensor in [DRIVING, NIGHT] {
        assert!(
            phone
                .on_message(sensor_request(sensor))
                .contains(&PhoneEvent::SensorsWanted(sensor))
        );
    }
    let bind = aap::KeyBindingRequest {
        keycodes: vec![3, 4],
    };
    assert_eq!(
        sends(&phone.on_message(Message::proto(ch::INPUT, KEY_BINDING_REQUEST, &bind))).len(),
        1
    );

    phone.on_message(start(ch::VIDEO, 1));
    phone.on_message(start(ch::AUDIO_MEDIA, 2));
    let mut acks = 0;
    let mut units = 0;
    let mut frames = vec![Message::raw(
        ch::VIDEO,
        MEDIA_CODEC_CONFIG,
        SPS_PPS.to_vec(),
    )];
    frames.push(data(ch::VIDEO, 0, IDR));
    frames.extend((1..10).map(|i| data(ch::VIDEO, i * 33_333, P_SLICE)));
    frames.extend((0..10).map(|i| data(ch::AUDIO_MEDIA, i * 21_333, &[0u8; 4096])));
    for m in frames {
        for e in phone.on_message(m) {
            match e {
                PhoneEvent::Send(m) if m.id == MEDIA_ACK => acks += 1,
                PhoneEvent::VideoUnit(_) | PhoneEvent::AudioUnit { .. } => units += 1,
                other => panic!("unexpected {other:?}"),
            }
        }
    }
    assert_eq!((acks, units), (21, 21));

    let req = aap::ByeByeRequest {
        reason: aap::ByeByeReason::UserSelection as i32,
    };
    let ev = phone.on_message(Message::proto(0, BYEBYE_REQUEST, &req));
    assert!(ev.contains(&PhoneEvent::ByeBye));
}
