mod common;
use common::*;

use cardroid_headunit::channels::{AudioStream, ch};
use cardroid_headunit::events::HuEvent;
use cardroid_protocol::aap;
use cardroid_protocol::ids::*;
use cardroid_protocol::message::{MediaPayload, Message};

fn setup(
    hu: &mut cardroid_headunit::headunit::HeadUnit,
    channel: u8,
    codec: aap::MediaCodecType,
) -> Vec<Message> {
    sends(&hu.on_message(from_phone(
        channel,
        MEDIA_SETUP,
        &aap::Setup {
            r#type: codec as i32,
        },
    )))
}

fn start(
    hu: &mut cardroid_headunit::headunit::HeadUnit,
    channel: u8,
    session_id: i32,
) -> Vec<HuEvent> {
    start_config(hu, channel, session_id, 0)
}

fn start_config(
    hu: &mut cardroid_headunit::headunit::HeadUnit,
    channel: u8,
    session_id: i32,
    configuration_index: u32,
) -> Vec<HuEvent> {
    events(&hu.on_message(from_phone(
        channel,
        MEDIA_START,
        &aap::Start {
            session_id,
            configuration_index,
        },
    )))
}

fn data(channel: u8, ts: u64, payload: &[u8]) -> Message {
    Message::raw(channel, MEDIA_DATA, MediaPayload::encode_data(ts, payload))
}

#[test]
fn video_setup_sends_config_then_focus() {
    let mut hu = headunit();
    let sent = setup(
        &mut hu,
        ch::VIDEO,
        aap::MediaCodecType::MediaCodecVideoH264Bp,
    );
    assert_eq!(sent.len(), 2);
    assert_eq!((sent[0].channel, sent[0].id), (ch::VIDEO, MEDIA_CONFIG));
    let cfg: aap::Config = sent[0].decode().unwrap();
    assert_eq!(cfg.status, aap::config::Status::Ready as i32);
    assert_eq!(cfg.max_unacked, Some(4), "video window from the profile");
    assert_eq!(cfg.configuration_indices, [0]);
    assert_eq!(
        (sent[1].channel, sent[1].id),
        (ch::VIDEO, VIDEO_FOCUS_NOTIFICATION)
    );
    let focus: aap::VideoFocusNotification = sent[1].decode().unwrap();
    assert_eq!(
        focus.focus,
        Some(aap::VideoFocusMode::VideoFocusProjected as i32)
    );
    assert_eq!(focus.unsolicited, Some(false));
}

#[test]
fn video_start_emits_started() {
    let mut hu = headunit();
    setup(
        &mut hu,
        ch::VIDEO,
        aap::MediaCodecType::MediaCodecVideoH264Bp,
    );
    assert_eq!(
        start(&mut hu, ch::VIDEO, 7),
        [HuEvent::VideoStarted {
            width: 1280,
            height: 720,
            fps: 60
        }]
    );
}

#[test]
fn video_data_is_acked_with_session() {
    let mut hu = headunit();
    setup(
        &mut hu,
        ch::VIDEO,
        aap::MediaCodecType::MediaCodecVideoH264Bp,
    );
    start(&mut hu, ch::VIDEO, 7);
    let out = hu.on_message(data(ch::VIDEO, 42, &[0, 0, 0, 1, 0x65]));
    assert_eq!(
        events(&out),
        [HuEvent::VideoFrame {
            timestamp_us: Some(42),
            data: vec![0, 0, 0, 1, 0x65],
            codec_config: false
        }]
    );
    let sent = sends(&out);
    assert_eq!((sent[0].channel, sent[0].id), (ch::VIDEO, MEDIA_ACK));
    let ack: aap::Ack = sent[0].decode().unwrap();
    assert_eq!((ack.session_id, ack.ack), (7, Some(1)));
}

#[test]
fn codec_config_is_acked() {
    let mut hu = headunit();
    setup(
        &mut hu,
        ch::VIDEO,
        aap::MediaCodecType::MediaCodecVideoH264Bp,
    );
    start(&mut hu, ch::VIDEO, 7);
    let out = hu.on_message(Message::raw(
        ch::VIDEO,
        MEDIA_CODEC_CONFIG,
        vec![0, 0, 0, 1, 0x67],
    ));
    assert_eq!(
        events(&out),
        [HuEvent::VideoFrame {
            timestamp_us: None,
            data: vec![0, 0, 0, 1, 0x67],
            codec_config: true
        }]
    );
    assert_eq!(sends(&out)[0].id, MEDIA_ACK);
}

#[test]
fn a_car_that_leaves_codec_configs_unacked_acks_only_frames() {
    // Some head units acknowledge the frames of a stream but not its codec configuration;
    // a phone that counts the configuration against the window never gets that slot back.
    let mut profile = cardroid_headunit::profile::CarProfile::builtin("compact-800x480").unwrap();
    profile.flow.ack_codec_config = false;
    let mut hu = cardroid_headunit::headunit::HeadUnit::new(profile);
    setup(
        &mut hu,
        ch::VIDEO,
        aap::MediaCodecType::MediaCodecVideoH264Bp,
    );
    start(&mut hu, ch::VIDEO, 7);
    let config = hu.on_message(Message::raw(
        ch::VIDEO,
        MEDIA_CODEC_CONFIG,
        vec![0, 0, 0, 1, 0x67],
    ));
    assert_eq!(
        events(&config).len(),
        1,
        "the configuration still reaches the decoder"
    );
    assert!(
        sends(&config).is_empty(),
        "no acknowledgement for the configuration"
    );
    let frame = hu.on_message(data(ch::VIDEO, 1, &[0, 0, 0, 1, 0x65]));
    assert_eq!(sends(&frame)[0].id, MEDIA_ACK);
}

#[test]
fn video_restart_emits_second_started() {
    let mut hu = headunit();
    setup(
        &mut hu,
        ch::VIDEO,
        aap::MediaCodecType::MediaCodecVideoH264Bp,
    );
    start(&mut hu, ch::VIDEO, 7);
    let out = hu.on_message(Message::raw(ch::VIDEO, MEDIA_STOP, Vec::new()));
    assert_eq!(events(&out), [HuEvent::VideoStopped]);
    setup(
        &mut hu,
        ch::VIDEO,
        aap::MediaCodecType::MediaCodecVideoH264Bp,
    );
    assert_eq!(
        start(&mut hu, ch::VIDEO, 8),
        [HuEvent::VideoStarted {
            width: 1280,
            height: 720,
            fps: 60
        }]
    );
    let ack: aap::Ack = sends(&hu.on_message(data(ch::VIDEO, 1, &[1])))[0]
        .decode()
        .unwrap();
    assert_eq!(ack.session_id, 8);
}

/// A radio takes no pictures on a stream the phone stopped: none is acknowledged.
#[test]
fn video_on_a_stopped_stream_is_not_taken() {
    let mut hu = headunit();
    setup(
        &mut hu,
        ch::VIDEO,
        aap::MediaCodecType::MediaCodecVideoH264Bp,
    );
    start(&mut hu, ch::VIDEO, 7);
    hu.on_message(Message::raw(ch::VIDEO, MEDIA_STOP, Vec::new()));
    let out = hu.on_message(data(ch::VIDEO, 1, &[0, 0, 0, 1, 0x65]));
    assert!(sends(&out).is_empty());
    assert!(matches!(events(&out)[..], [HuEvent::Error { .. }]));
}

#[test]
fn focus_request_echoes_mode() {
    let mut hu = headunit();
    let req = aap::VideoFocusRequestNotification {
        mode: Some(aap::VideoFocusMode::VideoFocusNative as i32),
        ..Default::default()
    };
    let sent = sends(&hu.on_message(from_phone(ch::VIDEO, VIDEO_FOCUS_REQUEST, &req)));
    assert_eq!(sent[0].id, VIDEO_FOCUS_NOTIFICATION);
    let n: aap::VideoFocusNotification = sent[0].decode().unwrap();
    assert_eq!(n.focus, Some(aap::VideoFocusMode::VideoFocusNative as i32));
}

#[test]
fn audio_media_start_and_data() {
    let mut hu = headunit();
    let sent = setup(
        &mut hu,
        ch::AUDIO_MEDIA,
        aap::MediaCodecType::MediaCodecAudioPcm,
    );
    assert_eq!(sent.len(), 1, "audio gets CONFIG only, no video focus");
    assert_eq!(
        start(&mut hu, ch::AUDIO_MEDIA, 3),
        [HuEvent::AudioStarted {
            stream: AudioStream::Media,
            sample_rate: 48_000,
            channels: 2
        }]
    );
    let out = hu.on_message(data(ch::AUDIO_MEDIA, 5, &[1, 2, 3, 4]));
    assert_eq!(
        events(&out),
        [HuEvent::AudioData {
            stream: AudioStream::Media,
            pcm: vec![1, 2, 3, 4]
        }]
    );
    let ack: aap::Ack = sends(&out)[0].decode().unwrap();
    assert_eq!(ack.session_id, 3);
}

#[test]
fn data_before_start_is_error() {
    let mut hu = headunit();
    let out = hu.on_message(data(ch::VIDEO, 1, &[1, 2]));
    assert!(sends(&out).is_empty());
    assert!(matches!(
        events(&out).as_slice(),
        [HuEvent::Error {
            channel: 2,
            id: MEDIA_DATA,
            ..
        }]
    ));
}

fn fhd() -> cardroid_headunit::headunit::HeadUnit {
    let profile = cardroid_headunit::profile::CarProfile::builtin("fhd-1920x1080").unwrap();
    cardroid_headunit::headunit::HeadUnit::new(profile)
}

#[test]
fn a_car_with_several_resolutions_accepts_them_all() {
    let mut hu = fhd();
    let sent = setup(
        &mut hu,
        ch::VIDEO,
        aap::MediaCodecType::MediaCodecVideoH264Bp,
    );
    let cfg: aap::Config = sent[0].decode().unwrap();
    assert_eq!(cfg.configuration_indices, [0, 1]);
}

#[test]
fn video_starts_at_the_resolution_the_phone_picked() {
    let mut hu = fhd();
    setup(
        &mut hu,
        ch::VIDEO,
        aap::MediaCodecType::MediaCodecVideoH264Bp,
    );
    assert_eq!(
        start_config(&mut hu, ch::VIDEO, 3, 1),
        [HuEvent::VideoStarted {
            width: 1280,
            height: 720,
            fps: 60
        }]
    );
}

#[test]
fn a_start_with_a_configuration_never_offered_is_an_error() {
    let mut hu = fhd();
    setup(
        &mut hu,
        ch::VIDEO,
        aap::MediaCodecType::MediaCodecVideoH264Bp,
    );
    let ev = start_config(&mut hu, ch::VIDEO, 3, 2);
    assert!(
        matches!(ev.as_slice(), [HuEvent::Error { channel, id, .. }] if *channel == ch::VIDEO && *id == MEDIA_START),
        "{ev:?}"
    );
}
