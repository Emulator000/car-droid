// SPDX-License-Identifier: GPL-3.0-or-later
//! Side-channel vectors for the companion app's tests: the agent's own encoder output for
//! every message, every enum value, the HMAC and the pairing links, one `<name> <hex>` line
//! each. Regenerate with
//! `cargo run -p cardroid-keyagent --example side_vectors > apps/companion/core/src/test/resources/side-vectors.txt`;
//! `tests/side_vectors.rs` fails when the committed file differs.

use cardroid_keyagent::Mode;
use cardroid_keyagent::pairing::{Pairing, pairing_uri};
use cardroid_keyagent::side::{
    ControlCode, Pointer, SIDE_VERSION, SideMsg, StreamOffer, TouchKind, auth_mac, encode,
};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn touch(kind: TouchKind, action_index: u8) -> SideMsg {
    SideMsg::Touch {
        timestamp_us: 99,
        kind,
        action_index,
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
    }
}

fn status(mode: Mode) -> SideMsg {
    SideMsg::Status {
        mode,
        mirror_allowed: mode != Mode::PausedDriving,
        driving: mode == Mode::PausedDriving,
        night: true,
    }
}

fn messages() -> Vec<(&'static str, SideMsg)> {
    vec![
        (
            "hello",
            SideMsg::Hello {
                version: SIDE_VERSION,
                client: "companion 1.0".into(),
            },
        ),
        ("challenge", SideMsg::Challenge { nonce: [7; 16] }),
        ("auth", SideMsg::Auth { mac: [9; 32] }),
        (
            "welcome",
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
        ),
        (
            "reject",
            SideMsg::Reject {
                reason: "bad token".into(),
            },
        ),
        (
            "video",
            SideMsg::Video {
                timestamp_us: 2_384_370_862_121,
                keyframe: true,
                codec_config: false,
                data: vec![0, 0, 0, 1, 0x65, 1, 2],
            },
        ),
        (
            "video_config",
            SideMsg::Video {
                timestamp_us: 0,
                keyframe: false,
                codec_config: true,
                data: vec![0, 0, 0, 1, 0x67, 0x42],
            },
        ),
        (
            "audio",
            SideMsg::Audio {
                pcm: vec![1, 2, 3, 4],
            },
        ),
        ("touch_down", touch(TouchKind::Down, 0)),
        ("touch_up", touch(TouchKind::Up, 0)),
        ("touch_move", touch(TouchKind::Move, 0)),
        ("touch_pointer_down", touch(TouchKind::PointerDown, 1)),
        ("touch_pointer_up", touch(TouchKind::PointerUp, 1)),
        (
            "key",
            SideMsg::Key {
                keycode: 4,
                down: true,
                longpress: false,
            },
        ),
        ("status_normal", status(Mode::Normal)),
        ("status_mirror", status(Mode::Mirror)),
        ("status_paused", status(Mode::PausedDriving)),
        ("control_start", SideMsg::Control(ControlCode::StartMirror)),
        ("control_stop", SideMsg::Control(ControlCode::StopMirror)),
        (
            "control_keep_android_auto",
            SideMsg::Control(ControlCode::KeepAndroidAuto),
        ),
        (
            "control_release_android_auto",
            SideMsg::Control(ControlCode::ReleaseAndroidAuto),
        ),
        (
            "control_keyframe",
            SideMsg::Control(ControlCode::RequestKeyframe),
        ),
        (
            "control_key_log_on",
            SideMsg::Control(ControlCode::KeyLogOn),
        ),
        (
            "control_key_log_off",
            SideMsg::Control(ControlCode::KeyLogOff),
        ),
        (
            "key_log",
            SideMsg::KeyLog {
                text: "[   12.345] INFO key_agent::run: agent event=Mode(Mirror)\n".into(),
            },
        ),
        ("speed", SideMsg::Speed { mm_per_s: 13_889 }),
        (
            "android_auto_view",
            SideMsg::AndroidAutoView {
                left: 0,
                top: 10,
                right: 776,
                bottom: 0x0102,
            },
        ),
        ("ping", SideMsg::Ping(1)),
        ("pong", SideMsg::Pong(0x0102_0304_0506_0708)),
        ("bye", SideMsg::Bye),
        ("pair_request", SideMsg::PairRequest),
        (
            "paired",
            SideMsg::Paired {
                token: (0u8..32).collect(),
            },
        ),
        ("area_request", SideMsg::AreaRequest),
        (
            "video_area",
            SideMsg::VideoArea {
                left: 0,
                top: 180,
                right: 1920,
                bottom: 0x0384,
            },
        ),
    ]
}

/// The whole file.
pub fn vectors() -> String {
    let mut out = String::new();
    for (name, msg) in messages() {
        let mut frame = Vec::new();
        encode(&msg, &mut frame);
        out.push_str(&format!("{name} {}\n", hex(&frame)));
    }
    let token: Vec<u8> = (0u8..32).collect();
    let nonce: [u8; 16] = std::array::from_fn(|i| 0xa0 + i as u8);
    out.push_str(&format!("hmac_token {}\n", hex(&token)));
    out.push_str(&format!("hmac_nonce {}\n", hex(&nonce)));
    out.push_str(&format!("hmac_mac {}\n", hex(&auth_mac(&token, &nonce))));
    for (name, host) in [
        ("pairing_uri_key", None),
        ("pairing_uri_desk", Some("127.0.0.1".to_owned())),
    ] {
        let uri = pairing_uri(&Pairing {
            host,
            port: 5289,
            token: token.clone(),
        });
        out.push_str(&format!("{name} {}\n", hex(uri.as_bytes())));
    }
    out
}

#[allow(dead_code)]
fn main() {
    print!("{}", vectors());
}
