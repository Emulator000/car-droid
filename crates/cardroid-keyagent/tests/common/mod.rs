//! Messages a car and a phone send, shared by the integration tests. Each test binary uses
//! only some of them.
#![allow(dead_code)]

use cardroid_headunit::channels::{ch, service_discovery_response};
use cardroid_headunit::profile::CarProfile;
use cardroid_protocol::aap;
use cardroid_protocol::ids::*;
use cardroid_protocol::message::{MediaPayload, Message};

pub const PROJECTED: i32 = aap::VideoFocusMode::VideoFocusProjected as i32;
pub const NATIVE: i32 = aap::VideoFocusMode::VideoFocusNative as i32;
pub const DRIVING: i32 = aap::SensorType::SensorDrivingStatusData as i32;
pub const NIGHT: i32 = aap::SensorType::SensorNightMode as i32;
pub const H264: aap::MediaCodecType = aap::MediaCodecType::MediaCodecVideoH264Bp;
pub const PCM: aap::MediaCodecType = aap::MediaCodecType::MediaCodecAudioPcm;

/// SPS + PPS, Annex B.
pub const SPS_PPS: &[u8] = &[
    0, 0, 0, 1, 0x67, 0x42, 0xc0, 0x1f, 0, 0, 0, 1, 0x68, 0xce, 0x3c,
];
/// An IDR slice.
pub const IDR: &[u8] = &[0, 0, 0, 1, 0x65, 0x88, 0x84, 0x00];
/// A non-IDR slice.
pub const P_SLICE: &[u8] = &[0, 0, 0, 1, 0x41, 0x9a, 0x02];

/// The generic 1280x720 car's service discovery response.
pub fn car_sdr() -> aap::ServiceDiscoveryResponse {
    service_discovery_response(&CarProfile::builtin("generic-1280x720").expect("built-in profile"))
}

// What the car sends.

pub fn sdr_message(sdr: &aap::ServiceDiscoveryResponse) -> Message {
    Message::proto(0, SERVICE_DISCOVERY_RESPONSE, sdr)
}

pub fn open_ok(channel: u8) -> Message {
    let resp = aap::ChannelOpenResponse {
        status: aap::MessageStatus::StatusSuccess as i32,
    };
    Message::proto(channel, CHANNEL_OPEN_RESPONSE, &resp).control()
}

pub fn car_config(channel: u8, max_unacked: u32, index: u32) -> Message {
    let cfg = aap::Config {
        status: aap::config::Status::Ready as i32,
        max_unacked: Some(max_unacked),
        configuration_indices: vec![index],
    };
    Message::proto(channel, MEDIA_CONFIG, &cfg)
}

pub fn focus(mode: i32) -> Message {
    let n = aap::VideoFocusNotification {
        focus: Some(mode),
        unsolicited: Some(false),
    };
    Message::proto(ch::VIDEO, VIDEO_FOCUS_NOTIFICATION, &n)
}

pub fn ack(channel: u8, count: u32) -> Message {
    let a = aap::Ack {
        session_id: 1,
        ack: Some(count),
        receive_timestamp_ns: Vec::new(),
    };
    Message::proto(channel, MEDIA_ACK, &a)
}

// What the phone sends.

pub fn discovery_request() -> Message {
    let req = aap::ServiceDiscoveryRequest {
        device_name: Some("Pixel Test".into()),
        label_text: Some("Pixel Test".into()),
        ..Default::default()
    };
    Message::proto(0, SERVICE_DISCOVERY_REQUEST, &req)
}

pub fn open(channel: u8) -> Message {
    let req = aap::ChannelOpenRequest {
        priority: 0,
        service_id: i32::from(channel),
    };
    Message::proto(channel, CHANNEL_OPEN_REQUEST, &req).control()
}

pub fn setup(channel: u8, codec: aap::MediaCodecType) -> Message {
    let setup = aap::Setup {
        r#type: codec as i32,
    };
    Message::proto(channel, MEDIA_SETUP, &setup)
}

pub fn start(channel: u8, session_id: i32) -> Message {
    let start = aap::Start {
        session_id,
        configuration_index: 0,
    };
    Message::proto(channel, MEDIA_START, &start)
}

pub fn data(channel: u8, timestamp_us: u64, bytes: &[u8]) -> Message {
    Message::raw(
        channel,
        MEDIA_DATA,
        MediaPayload::encode_data(timestamp_us, bytes),
    )
}

pub fn sensor_request(sensor: i32) -> Message {
    let req = aap::SensorRequest {
        r#type: sensor,
        min_update_period: 0,
    };
    Message::proto(ch::SENSOR, SENSOR_REQUEST, &req)
}
