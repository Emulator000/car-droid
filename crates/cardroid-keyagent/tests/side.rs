use cardroid_keyagent::Mode;
use cardroid_keyagent::side::*;

fn samples() -> Vec<SideMsg> {
    vec![
        SideMsg::Hello {
            version: SIDE_VERSION,
            client: "companion 1.0".into(),
        },
        SideMsg::Challenge { nonce: [7; 16] },
        SideMsg::Auth { mac: [9; 32] },
        SideMsg::Welcome {
            offer: StreamOffer {
                width: 1280,
                height: 720,
                fps: 30,
                density: 160,
                profile_idc: 66,
                level_idc: 31,
                max_bitrate_kbps: 4000,
                audio_sample_rate: 48000,
                audio_channels: 2,
            },
        },
        SideMsg::Reject {
            reason: "bad token".into(),
        },
        SideMsg::Video {
            timestamp_us: 123_456,
            keyframe: true,
            codec_config: false,
            data: vec![0, 0, 0, 1, 0x65, 1, 2],
        },
        SideMsg::Audio {
            pcm: vec![1, 2, 3, 4],
        },
        SideMsg::Touch {
            timestamp_us: 99,
            kind: TouchKind::PointerDown,
            action_index: 1,
            pointers: vec![
                Pointer {
                    id: 0,
                    x: 10,
                    y: 20,
                },
                Pointer {
                    id: 1,
                    x: 30,
                    y: 40,
                },
            ],
        },
        SideMsg::Key {
            keycode: 4,
            down: true,
            longpress: false,
        },
        SideMsg::Status {
            mode: Mode::PausedDriving,
            mirror_allowed: false,
            driving: true,
            night: true,
        },
        SideMsg::Control(ControlCode::RequestKeyframe),
        SideMsg::Speed { mm_per_s: 13_889 },
        SideMsg::Ping(1),
        SideMsg::Pong(2),
        SideMsg::Bye,
        SideMsg::PairRequest,
        SideMsg::Paired { token: vec![5; 32] },
        SideMsg::Control(ControlCode::KeyLogOn),
        SideMsg::Control(ControlCode::KeyLogOff),
        SideMsg::KeyLog {
            text: "[   12.345] INFO key_agent::run: agent event=Mode(Mirror)\n".into(),
        },
    ]
}

#[test]
fn every_message_round_trips() {
    for msg in samples() {
        let mut buf = Vec::new();
        encode(&msg, &mut buf);
        let mut d = SideDecoder::new();
        d.push(&buf);
        assert_eq!(d.next().unwrap(), Some(msg.clone()));
        assert_eq!(d.next().unwrap(), None);

        let mut d = SideDecoder::new();
        let mut got = None;
        for b in &buf {
            assert!(got.is_none());
            d.push(&[*b]);
            got = d.next().unwrap();
        }
        assert_eq!(got, Some(msg));
    }
}

#[test]
fn oversized_frame_is_rejected() {
    let mut d = SideDecoder::new();
    d.push(&((MAX_SIDE_FRAME as u32) + 1).to_be_bytes());
    assert!(matches!(d.next(), Err(SideError::TooLarge(n)) if n == MAX_SIDE_FRAME + 1));
}

#[test]
fn unknown_type_is_rejected() {
    let mut d = SideDecoder::new();
    d.push(&[0, 0, 0, 1, 0xEE]);
    assert!(matches!(d.next(), Err(SideError::UnknownType(0xEE))));
}

#[test]
fn truncated_payload_is_malformed() {
    let msg = SideMsg::Touch {
        timestamp_us: 1,
        kind: TouchKind::Down,
        action_index: 0,
        pointers: vec![Pointer { id: 0, x: 1, y: 2 }],
    };
    let mut buf = Vec::new();
    encode(&msg, &mut buf);
    // Inflate the pointer count (last u16/u32 before pointers) by rewriting it.
    // Layout: len(4) type(1) ts(8) kind(1) action(1) count(2) pointers(12).
    buf[4 + 1 + 8 + 1 + 1 + 1] = 200;
    let mut d = SideDecoder::new();
    d.push(&buf);
    assert!(matches!(d.next(), Err(SideError::Malformed(_))));
}

#[test]
fn bad_bool_is_malformed() {
    let mut buf = Vec::new();
    encode(
        &SideMsg::Key {
            keycode: 1,
            down: true,
            longpress: false,
        },
        &mut buf,
    );
    let last = buf.len() - 1;
    buf[last] = 2;
    let mut d = SideDecoder::new();
    d.push(&buf);
    assert!(matches!(d.next(), Err(SideError::Malformed(_))));
}

#[test]
fn mac_verifies_only_with_the_right_token() {
    let nonce = [3u8; 16];
    let mac = auth_mac(b"made-up-token", &nonce);
    assert!(verify_mac(b"made-up-token", &nonce, &mac));
    assert!(!verify_mac(b"other-token", &nonce, &mac));
    assert!(!verify_mac(b"made-up-token", &[4u8; 16], &mac));
}

#[test]
fn nonce_is_random() {
    let a = new_nonce().expect("rng");
    let b = new_nonce().expect("rng");
    assert_ne!(a, b);
}
