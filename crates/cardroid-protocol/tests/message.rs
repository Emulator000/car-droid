use cardroid_protocol::aap;
use cardroid_protocol::frame::{FrameFlags, fragment};
use cardroid_protocol::ids::*;
use cardroid_protocol::message::{
    MediaPayload, Message, MessageError, VersionRequest, VersionResponse,
};

#[test]
fn version_request_matches_hardware_bytes() {
    let m = Message::raw(
        CONTROL_CHANNEL,
        VERSION_REQUEST,
        VersionRequest { major: 1, minor: 1 }.encode(),
    )
    .plain();
    let frames = fragment(m.channel, m.frame_flags(), &m.to_payload());
    let mut wire = Vec::new();
    for f in &frames {
        f.encode(&mut wire);
    }
    assert_eq!(
        wire,
        [0x00, 0x03, 0x00, 0x06, 0x00, 0x01, 0x00, 0x01, 0x00, 0x01]
    );
}

#[test]
fn version_response_parses_key_answer() {
    let payload = [0x00, 0x02, 0x00, 0x01, 0x00, 0x07, 0x00, 0x00];
    let m = Message::from_payload(0, FrameFlags::empty(), &payload).unwrap();
    assert_eq!(m.id, VERSION_RESPONSE);
    assert!(!m.encrypted);
    assert!(!m.control);
    assert_eq!(
        VersionResponse::decode(&m.body).unwrap(),
        VersionResponse {
            major: 1,
            minor: 7,
            status: 0
        }
    );
}

#[test]
fn control_flag_on_service_channel() {
    let resp = aap::ChannelOpenResponse {
        status: aap::MessageStatus::StatusSuccess as i32,
    };
    let m = Message::proto(3, CHANNEL_OPEN_RESPONSE, &resp).control();
    assert_eq!(m.frame_flags(), FrameFlags::CONTROL | FrameFlags::ENCRYPTED);
    let back: aap::ChannelOpenResponse = m.decode().unwrap();
    assert_eq!(back, resp);
}

#[test]
fn media_data_has_timestamp() {
    let body = [0, 0, 0, 0, 0, 0, 0, 42, 0xAA];
    let p = MediaPayload::parse(MEDIA_DATA, &body).unwrap();
    assert_eq!(p.timestamp_us, Some(42));
    assert_eq!(p.data, [0xAA]);
    assert_eq!(MediaPayload::encode_data(42, &[0xAA]), body);
}

#[test]
fn codec_config_has_no_timestamp() {
    let p = MediaPayload::parse(MEDIA_CODEC_CONFIG, &[0, 0, 0, 1, 0x67]).unwrap();
    assert_eq!(p.timestamp_us, None);
    assert_eq!(p.data, [0, 0, 0, 1, 0x67]);
}

#[test]
fn short_payload_is_error() {
    assert_eq!(
        Message::from_payload(0, FrameFlags::empty(), &[0x00]),
        Err(MessageError::TooShort { needed: 2, got: 1 })
    );
    assert!(matches!(
        MediaPayload::parse(MEDIA_DATA, &[1, 2, 3]),
        Err(MessageError::TooShort { needed: 8, got: 3 })
    ));
    assert!(matches!(
        VersionResponse::decode(&[0, 1]),
        Err(MessageError::TooShort { needed: 6, got: 2 })
    ));
}
