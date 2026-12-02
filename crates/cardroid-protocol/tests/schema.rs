use cardroid_protocol::aap;
use prost::Message;

#[test]
fn video_configuration_encodes_like_reference() {
    let v = aap::VideoConfiguration {
        codec_resolution: Some(aap::VideoCodecResolutionType::Video1280x720 as i32),
        frame_rate: Some(aap::VideoFrameRateType::VideoFps60 as i32),
        density: Some(160),
        ..Default::default()
    };
    assert_eq!(
        v.encode_to_vec(),
        [0x08, 0x02, 0x10, 0x01, 0x28, 0xa0, 0x01]
    );

    let s = aap::Start {
        session_id: 1,
        configuration_index: 0,
    };
    assert_eq!(s.encode_to_vec(), [0x08, 0x01, 0x10, 0x00]);
}
