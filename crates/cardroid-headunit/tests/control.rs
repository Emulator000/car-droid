mod common;
use common::*;

use cardroid_headunit::channels::{ChannelKind, service_discovery_response};
use cardroid_headunit::events::{HuCommand, HuEvent};
use cardroid_headunit::profile::CarProfile;
use cardroid_protocol::aap;
use cardroid_protocol::ids::*;
use cardroid_protocol::message::Message;

#[test]
fn sdr_request_gets_profile_response() {
    let mut hu = headunit();
    let req = aap::ServiceDiscoveryRequest {
        device_name: Some("Test Phone".into()),
        label_text: Some("Phone".into()),
        ..Default::default()
    };
    let out = hu.on_message(from_phone(0, SERVICE_DISCOVERY_REQUEST, &req));
    let sent = sends(&out);
    assert_eq!(sent.len(), 1);
    assert_eq!(
        (
            sent[0].channel,
            sent[0].id,
            sent[0].encrypted,
            sent[0].control
        ),
        (0, SERVICE_DISCOVERY_RESPONSE, true, false)
    );
    let sdr: aap::ServiceDiscoveryResponse = sent[0].decode().unwrap();
    assert_eq!(
        sdr,
        service_discovery_response(&CarProfile::builtin(CarProfile::DEFAULT).unwrap())
    );
    assert_eq!(
        events(&out),
        [HuEvent::PhoneInfo {
            device_name: "Test Phone".into(),
            label: "Phone".into()
        }]
    );
}

#[test]
fn channel_open_known_channel() {
    let mut hu = headunit();
    let req = aap::ChannelOpenRequest {
        priority: 0,
        service_id: 2,
    };
    let out = hu.on_message(from_phone(2, CHANNEL_OPEN_REQUEST, &req).control());
    let sent = sends(&out);
    assert_eq!(sent.len(), 1);
    assert_eq!(
        (sent[0].channel, sent[0].id, sent[0].control),
        (2, CHANNEL_OPEN_RESPONSE, true)
    );
    let resp: aap::ChannelOpenResponse = sent[0].decode().unwrap();
    assert_eq!(resp.status, aap::MessageStatus::StatusSuccess as i32);
    assert_eq!(
        events(&out),
        [HuEvent::ChannelOpened {
            channel: 2,
            kind: ChannelKind::Video
        }]
    );
}

#[test]
fn channel_open_unknown_channel() {
    let mut hu = headunit();
    let req = aap::ChannelOpenRequest {
        priority: 0,
        service_id: 42,
    };
    let out = hu.on_message(from_phone(42, CHANNEL_OPEN_REQUEST, &req).control());
    let sent = sends(&out);
    assert_eq!(sent.len(), 1);
    let resp: aap::ChannelOpenResponse = sent[0].decode().unwrap();
    assert_ne!(resp.status, aap::MessageStatus::StatusSuccess as i32);
    assert_eq!(
        events(&out),
        [HuEvent::Unhandled {
            channel: 42,
            id: CHANNEL_OPEN_REQUEST
        }]
    );
}

#[test]
fn ping_echoes_timestamp() {
    let mut hu = headunit();
    let out = hu.on_message(from_phone(
        0,
        PING_REQUEST,
        &aap::PingRequest {
            timestamp: 123_456,
            ..Default::default()
        },
    ));
    let sent = sends(&out);
    assert_eq!(sent[0].id, PING_RESPONSE);
    let resp: aap::PingResponse = sent[0].decode().unwrap();
    assert_eq!(resp.timestamp, 123_456);
}

#[test]
fn audio_focus_mapping() {
    use aap::AudioFocusRequestType as R;
    use aap::AudioFocusStateType as S;
    for (req, state) in [
        (R::AudioFocusGain, S::AudioFocusStateGain),
        (R::AudioFocusGainTransient, S::AudioFocusStateGainTransient),
        (
            R::AudioFocusGainTransientMayDuck,
            S::AudioFocusStateGainTransient,
        ),
        (R::AudioFocusRelease, S::AudioFocusStateLoss),
    ] {
        let mut hu = headunit();
        let out = hu.on_message(from_phone(
            0,
            AUDIO_FOCUS_REQUEST,
            &aap::AudioFocusRequestNotification {
                request: req as i32,
            },
        ));
        let sent = sends(&out);
        assert_eq!(sent[0].id, AUDIO_FOCUS_NOTIFICATION);
        let n: aap::AudioFocusNotification = sent[0].decode().unwrap();
        assert_eq!(n.focus_state, state as i32, "{req:?}");
        assert_eq!(n.unsolicited, Some(false));
    }
}

#[test]
fn nav_focus_is_projected() {
    let mut hu = headunit();
    let req = aap::NavFocusRequestNotification {
        focus_type: Some(aap::NavFocusType::NavFocusNative as i32),
    };
    let sent = sends(&hu.on_message(from_phone(0, NAV_FOCUS_REQUEST, &req)));
    assert_eq!(sent[0].id, NAV_FOCUS_NOTIFICATION);
    let n: aap::NavFocusNotification = sent[0].decode().unwrap();
    assert_eq!(n.focus_type, aap::NavFocusType::NavFocusProjected as i32);
}

#[test]
fn byebye_from_phone() {
    let mut hu = headunit();
    let req = aap::ByeByeRequest {
        reason: aap::ByeByeReason::UserSelection as i32,
    };
    let out = hu.on_message(from_phone(0, BYEBYE_REQUEST, &req));
    assert_eq!(sends(&out)[0].id, BYEBYE_RESPONSE);
    assert!(matches!(
        events(&out).as_slice(),
        [HuEvent::SessionEnded { .. }]
    ));
}

#[test]
fn quit_sends_byebye_and_ends_on_response() {
    let mut hu = headunit();
    let out = hu.on_command(HuCommand::Quit);
    let sent = sends(&out);
    assert_eq!((sent[0].channel, sent[0].id), (0, BYEBYE_REQUEST));
    let req: aap::ByeByeRequest = sent[0].decode().unwrap();
    assert_eq!(req.reason, aap::ByeByeReason::UserSelection as i32);
    let out = hu.on_message(from_phone(
        0,
        BYEBYE_RESPONSE,
        &aap::ByeByeResponse::default(),
    ));
    assert!(matches!(
        events(&out).as_slice(),
        [HuEvent::SessionEnded { .. }]
    ));
}

#[test]
fn voice_session_is_reported() {
    let mut hu = headunit();
    let n = aap::VoiceSessionNotification {
        status: Some(aap::VoiceSessionStatus::VoiceSessionStart as i32),
    };
    let out = hu.on_message(from_phone(0, VOICE_SESSION_NOTIFICATION, &n));
    assert_eq!(events(&out), [HuEvent::VoiceSession { active: true }]);
}

#[test]
fn unknown_message_is_reported() {
    let mut hu = headunit();
    let out = hu.on_message(Message::raw(0, 0x7777, vec![1, 2]));
    assert!(sends(&out).is_empty());
    assert_eq!(
        events(&out),
        [HuEvent::Unhandled {
            channel: 0,
            id: 0x7777
        }]
    );
}

#[test]
fn truncated_sdr_request_is_error() {
    let mut hu = headunit();
    let out = hu.on_message(Message::raw(0, SERVICE_DISCOVERY_REQUEST, vec![0x0a, 0xff]));
    assert!(sends(&out).is_empty());
    assert!(matches!(
        events(&out).as_slice(),
        [HuEvent::Error {
            channel: 0,
            id: SERVICE_DISCOVERY_REQUEST,
            ..
        }]
    ));
    let out = hu.on_message(from_phone(
        0,
        PING_REQUEST,
        &aap::PingRequest {
            timestamp: 9,
            ..Default::default()
        },
    ));
    assert_eq!(sends(&out)[0].id, PING_RESPONSE);
}
