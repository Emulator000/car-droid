mod common;
use common::*;

use cardroid_headunit::channels::ch;
use cardroid_headunit::events::{HuCommand, HuEvent, Output, TouchAction};
use cardroid_protocol::aap;
use cardroid_protocol::ids::*;
use cardroid_protocol::message::{MediaPayload, Message};

fn now_us() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_micros() as u64
}

fn request_sensor(
    hu: &mut cardroid_headunit::headunit::HeadUnit,
    t: aap::SensorType,
) -> Vec<Message> {
    sends(&hu.on_message(from_phone(
        ch::SENSOR,
        SENSOR_REQUEST,
        &aap::SensorRequest {
            r#type: t as i32,
            min_update_period: 0,
        },
    )))
}

#[test]
fn key_binding_request_is_accepted() {
    let mut hu = headunit();
    let sent = sends(&hu.on_message(from_phone(
        ch::INPUT,
        KEY_BINDING_REQUEST,
        &aap::KeyBindingRequest {
            keycodes: vec![3, 4],
        },
    )));
    assert_eq!(
        (sent[0].channel, sent[0].id),
        (ch::INPUT, KEY_BINDING_RESPONSE)
    );
    let r: aap::KeyBindingResponse = sent[0].decode().unwrap();
    assert_eq!(r.status, 0);
}

#[test]
fn touch_becomes_input_report() {
    let mut hu = headunit();
    for (action, expected) in [
        (TouchAction::Down, aap::PointerAction::ActionDown),
        (TouchAction::Move, aap::PointerAction::ActionMoved),
        (TouchAction::Up, aap::PointerAction::ActionUp),
    ] {
        let sent = sends(&hu.on_command(HuCommand::Touch {
            action,
            x: 100,
            y: 200,
        }));
        assert_eq!((sent[0].channel, sent[0].id), (ch::INPUT, INPUT_REPORT));
        let r: aap::InputReport = sent[0].decode().unwrap();
        assert!(
            r.timestamp.abs_diff(now_us()) < 5_000_000,
            "timestamp {}",
            r.timestamp
        );
        let t = r.touch_event.unwrap();
        assert_eq!(t.pointer_data.len(), 1);
        assert_eq!(
            (
                t.pointer_data[0].x,
                t.pointer_data[0].y,
                t.pointer_data[0].pointer_id
            ),
            (100, 200, 0)
        );
        assert_eq!(t.action, Some(expected as i32));
    }
}

#[test]
fn key_becomes_key_event() {
    let mut hu = headunit();
    let sent = sends(&hu.on_command(HuCommand::Key {
        keycode: 4,
        down: true,
    }));
    let r: aap::InputReport = sent[0].decode().unwrap();
    let k = &r.key_event.unwrap().keys[0];
    assert_eq!((k.keycode, k.down, k.metastate), (4, true, 0));
}

#[test]
fn sensor_request_then_batch() {
    let mut hu = headunit();
    let sent = request_sensor(&mut hu, aap::SensorType::SensorDrivingStatusData);
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].id, SENSOR_RESPONSE);
    let r: aap::SensorResponse = sent[0].decode().unwrap();
    assert_eq!(r.status, aap::MessageStatus::StatusSuccess as i32);
    assert_eq!(sent[1].id, SENSOR_BATCH);
    let b: aap::SensorBatch = sent[1].decode().unwrap();
    assert_eq!(b.driving_status_data[0].status, 0);
}

#[test]
fn driving_toggle_pushes_batch() {
    let mut hu = headunit();
    request_sensor(&mut hu, aap::SensorType::SensorDrivingStatusData);
    let b: aap::SensorBatch = sends(&hu.on_command(HuCommand::SetDriving(true)))[0]
        .decode()
        .unwrap();
    assert_eq!(b.driving_status_data[0].status, 27);
    let b: aap::SensorBatch = sends(&hu.on_command(HuCommand::SetDriving(false)))[0]
        .decode()
        .unwrap();
    assert_eq!(b.driving_status_data[0].status, 0);
}

#[test]
fn night_toggle_pushes_batch() {
    let mut hu = headunit();
    let first: aap::SensorBatch = request_sensor(&mut hu, aap::SensorType::SensorNightMode)[1]
        .decode()
        .unwrap();
    assert_eq!(first.night_mode_data[0].night_mode, Some(false));
    let b: aap::SensorBatch = sends(&hu.on_command(HuCommand::SetNight(true)))[0]
        .decode()
        .unwrap();
    assert_eq!(b.night_mode_data[0].night_mode, Some(true));
}

#[test]
fn the_camera_takes_the_screen_and_gives_it_back() {
    let mut hu = headunit();
    let focus = |out: &[Output]| -> (i32, bool) {
        let n: aap::VideoFocusNotification = sends(out)[0].decode().unwrap();
        (n.focus.unwrap(), n.unsolicited.unwrap())
    };
    let on = hu.on_command(HuCommand::SetCamera(true));
    assert_eq!(
        focus(&on),
        (aap::VideoFocusMode::VideoFocusNativeTransient as i32, true)
    );
    assert!(hu.on_command(HuCommand::SetCamera(true)).is_empty());
    let off = hu.on_command(HuCommand::SetCamera(false));
    assert_eq!(
        focus(&off),
        (aap::VideoFocusMode::VideoFocusProjected as i32, true)
    );
}

#[test]
fn no_batch_before_request() {
    let mut hu = headunit();
    assert!(sends(&hu.on_command(HuCommand::SetNight(true))).is_empty());
    assert!(sends(&hu.on_command(HuCommand::SetDriving(true))).is_empty());
}

#[test]
fn mic_open_and_stream() {
    let mut hu = headunit();
    assert!(
        sends(&hu.on_command(HuCommand::MicPcm(vec![0; 640]))).is_empty(),
        "closed mic sends nothing"
    );
    let out = hu.on_message(from_phone(
        ch::MIC,
        MIC_REQUEST,
        &aap::MicrophoneRequest {
            open: true,
            ..Default::default()
        },
    ));
    let sent = sends(&out);
    assert_eq!((sent[0].channel, sent[0].id), (ch::MIC, MIC_RESPONSE));
    let r: aap::MicrophoneResponse = sent[0].decode().unwrap();
    assert_eq!(r.status, 0);
    assert!(r.session_id.is_some());
    assert_eq!(events(&out), [HuEvent::MicOpened]);

    let sent = sends(&hu.on_command(HuCommand::MicPcm(vec![7; 640])));
    assert_eq!((sent[0].channel, sent[0].id), (ch::MIC, MEDIA_DATA));
    let p = MediaPayload::parse(MEDIA_DATA, &sent[0].body).unwrap();
    assert!(p.timestamp_us.is_some());
    assert_eq!(p.data, vec![7; 640]);

    let out = hu.on_message(from_phone(
        ch::MIC,
        MIC_REQUEST,
        &aap::MicrophoneRequest {
            open: false,
            ..Default::default()
        },
    ));
    assert_eq!(events(&out), [HuEvent::MicClosed]);
    assert!(sends(&hu.on_command(HuCommand::MicPcm(vec![0; 640]))).is_empty());
}

#[test]
fn mic_ack_from_phone_is_silent() {
    let mut hu = headunit();
    let out = hu.on_message(from_phone(
        ch::MIC,
        MEDIA_ACK,
        &aap::Ack {
            session_id: 1,
            ack: Some(1),
            receive_timestamp_ns: vec![],
        },
    ));
    assert!(out.is_empty(), "{out:?}");
}

#[test]
fn nav_status_message_is_reported() {
    let mut hu = headunit();
    let out = hu.on_message(Message::raw(ch::NAV_STATUS, 0x8003, vec![1, 2, 3]));
    assert_eq!(
        events(&out),
        [HuEvent::Status {
            channel: ch::NAV_STATUS,
            id: 0x8003,
            len: 3
        }]
    );
}
