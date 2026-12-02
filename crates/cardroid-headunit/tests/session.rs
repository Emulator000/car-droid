use std::time::Duration;

use cardroid_fakephone::{FakePhone, Script, test_tls_pair};
use cardroid_headunit::channels::AudioStream;
use cardroid_headunit::events::{HuCommand, HuEvent, TouchAction};
use cardroid_headunit::headunit::HeadUnit;
use cardroid_headunit::profile::CarProfile;
use cardroid_headunit::session::{EndReason, SessionTiming, run_session};
use cardroid_protocol::link::Link;
use cardroid_protocol::tls::{Role, TlsMaterial, TlsSession};
use tokio::sync::mpsc;

fn headunit_side(material: TlsMaterial) -> (Link, HeadUnit) {
    let link = Link::headunit(TlsSession::new(Role::HeadUnit, material).unwrap(), (1, 1));
    (
        link,
        HeadUnit::new(CarProfile::builtin(CarProfile::DEFAULT).unwrap()),
    )
}

fn decodes_to_1280x720(frames: &[Vec<u8>]) -> usize {
    use openh264::formats::YUVSource;
    let mut decoder = openh264::decoder::Decoder::new().unwrap();
    let mut pictures = 0;
    for f in frames {
        for nal in openh264::nal_units(f) {
            if let Ok(Some(img)) = decoder.decode(nal) {
                assert_eq!(img.dimensions(), (1280, 720));
                pictures += 1;
            }
        }
    }
    pictures
}

#[tokio::test(flavor = "multi_thread")]
async fn end_to_end_with_fake_phone() {
    let (hu_tls, md_tls) = test_tls_pair();
    let (hu_io, md_io) = tokio::io::duplex(1 << 20);
    let script = Script {
        video_frames: 10,
        open_audio: true,
        linger: Duration::from_millis(800),
        ..Script::default()
    };
    let phone = tokio::spawn(FakePhone::new(md_tls, script).run(md_io));
    let (link, hu) = headunit_side(hu_tls);
    let (cmd_tx, cmd_rx) = mpsc::channel(16);
    let (ev_tx, mut ev_rx) = mpsc::channel(1024);
    let session = tokio::spawn(run_session(
        hu_io,
        link,
        hu,
        cmd_rx,
        ev_tx,
        SessionTiming::default(),
    ));

    let mut frames = Vec::new();
    let (mut video_started, mut audio_started, mut sent_commands) = (false, false, false);
    while let Some(ev) = tokio::time::timeout(Duration::from_secs(10), ev_rx.recv())
        .await
        .expect("events stalled")
    {
        match ev {
            HuEvent::VideoStarted { width, height, fps } => {
                assert_eq!((width, height, fps), (1280, 720, 60));
                video_started = true;
            }
            HuEvent::VideoFrame { data, .. } => {
                frames.push(data);
                if !sent_commands {
                    cmd_tx
                        .send(HuCommand::Touch {
                            action: TouchAction::Down,
                            x: 640,
                            y: 360,
                        })
                        .await
                        .unwrap();
                    cmd_tx
                        .send(HuCommand::Touch {
                            action: TouchAction::Up,
                            x: 640,
                            y: 360,
                        })
                        .await
                        .unwrap();
                    cmd_tx.send(HuCommand::SetDriving(true)).await.unwrap();
                    sent_commands = true;
                }
            }
            HuEvent::AudioStarted {
                stream,
                sample_rate,
                channels,
            } => {
                assert_eq!(
                    (stream, sample_rate, channels),
                    (AudioStream::Media, 48_000, 2)
                );
                audio_started = true;
            }
            _ => {}
        }
    }
    assert_eq!(session.await.unwrap().unwrap(), EndReason::PhoneByeBye);
    assert!(video_started && audio_started);
    assert!(
        frames.len() >= 11,
        "codec config + 10 frames, got {}",
        frames.len()
    );
    assert!(decodes_to_1280x720(&frames) >= 10);

    let report = phone.await.unwrap().unwrap();
    let touches: Vec<(u32, u32)> = report
        .inputs
        .iter()
        .filter_map(|r| r.touch_event.as_ref())
        .map(|t| (t.pointer_data[0].x, t.pointer_data[0].y))
        .collect();
    assert_eq!(touches, [(640, 360), (640, 360)]);
    assert!(
        report
            .sensor_batches
            .iter()
            .any(|b| b.driving_status_data.first().map(|d| d.status) == Some(27))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn peer_vanishes_mid_session() {
    let (hu_tls, md_tls) = test_tls_pair();
    let (hu_io, md_io) = tokio::io::duplex(1 << 20);
    let script = Script {
        video_frames: 5,
        open_audio: false,
        linger: Duration::from_secs(60),
        ..Script::default()
    };
    let phone = tokio::spawn(FakePhone::new(md_tls, script).run(md_io));
    let (link, hu) = headunit_side(hu_tls);
    let (_cmd_tx, cmd_rx) = mpsc::channel(16);
    let (ev_tx, mut ev_rx) = mpsc::channel(4096);
    let session = tokio::spawn(run_session(
        hu_io,
        link,
        hu,
        cmd_rx,
        ev_tx,
        SessionTiming::default(),
    ));
    loop {
        match tokio::time::timeout(Duration::from_secs(10), ev_rx.recv())
            .await
            .expect("no video")
        {
            Some(HuEvent::VideoStarted { .. }) => break,
            Some(_) => {}
            None => panic!("session ended before video"),
        }
    }
    phone.abort();
    let end = tokio::time::timeout(Duration::from_secs(1), session)
        .await
        .expect("session did not notice");
    assert_eq!(end.unwrap().unwrap(), EndReason::Disconnected);
}

#[tokio::test]
async fn silent_peer_times_out() {
    let (hu_tls, _) = test_tls_pair();
    let (hu_io, _silent_peer) = tokio::io::duplex(1 << 16);
    let (link, hu) = headunit_side(hu_tls);
    let (_cmd_tx, cmd_rx) = mpsc::channel(1);
    let (ev_tx, _ev_rx) = mpsc::channel(16);
    let timing = SessionTiming {
        version_timeout: Duration::from_millis(200),
        ..SessionTiming::default()
    };
    let end = tokio::time::timeout(
        Duration::from_secs(2),
        run_session(hu_io, link, hu, cmd_rx, ev_tx, timing),
    )
    .await
    .expect("timeout not enforced");
    assert_eq!(end.unwrap(), EndReason::Timeout);
}

#[tokio::test(flavor = "multi_thread")]
async fn quit_command_ends_session() {
    let (hu_tls, md_tls) = test_tls_pair();
    let (hu_io, md_io) = tokio::io::duplex(1 << 20);
    let script = Script {
        video_frames: 5,
        open_audio: false,
        linger: Duration::from_secs(60),
        ..Script::default()
    };
    let phone = tokio::spawn(FakePhone::new(md_tls, script).run(md_io));
    let (link, hu) = headunit_side(hu_tls);
    let (cmd_tx, cmd_rx) = mpsc::channel(16);
    let (ev_tx, mut ev_rx) = mpsc::channel(4096);
    let session = tokio::spawn(run_session(
        hu_io,
        link,
        hu,
        cmd_rx,
        ev_tx,
        SessionTiming::default(),
    ));
    loop {
        match tokio::time::timeout(Duration::from_secs(10), ev_rx.recv())
            .await
            .expect("no video")
        {
            Some(HuEvent::VideoStarted { .. }) => break,
            Some(_) => {}
            None => panic!("session ended before video"),
        }
    }
    cmd_tx.send(HuCommand::Quit).await.unwrap();
    let end = tokio::time::timeout(Duration::from_secs(5), session)
        .await
        .expect("quit not honoured");
    assert_eq!(end.unwrap().unwrap(), EndReason::Quit);
    assert!(phone.await.unwrap().is_ok(), "phone saw an orderly bye-bye");
}

#[tokio::test(flavor = "multi_thread")]
async fn wire_tap_sees_both_directions() {
    use cardroid_headunit::session::{WireRecord, run_session_with_tap};
    use std::sync::{Arc, Mutex};

    let (hu_tls, md_tls) = test_tls_pair();
    let (hu_io, md_io) = tokio::io::duplex(1 << 20);
    let script = Script {
        video_frames: 3,
        open_audio: false,
        linger: Duration::from_millis(100),
        ..Script::default()
    };
    let phone = tokio::spawn(FakePhone::new(md_tls, script).run(md_io));
    let (link, hu) = headunit_side(hu_tls);
    let (_cmd_tx, cmd_rx) = mpsc::channel(16);
    let (ev_tx, mut ev_rx) = mpsc::channel(4096);
    let records: Arc<Mutex<Vec<WireRecord>>> = Arc::default();
    let sink = records.clone();
    let tap = Box::new(move |r: WireRecord| sink.lock().unwrap().push(r));
    let session = tokio::spawn(run_session_with_tap(
        hu_io,
        link,
        hu,
        cmd_rx,
        ev_tx,
        SessionTiming::default(),
        Some(tap),
    ));
    while ev_rx.recv().await.is_some() {}
    assert_eq!(session.await.unwrap().unwrap(), EndReason::PhoneByeBye);
    phone.await.unwrap().unwrap();
    let records = records.lock().unwrap();
    assert!(
        records
            .iter()
            .any(|r| !r.outgoing && r.name == "SERVICE_DISCOVERY_REQUEST")
    );
    assert!(
        records
            .iter()
            .any(|r| r.outgoing && r.name == "SERVICE_DISCOVERY_RESPONSE" && r.channel == 0)
    );
    assert!(records.iter().any(|r| r.outgoing && r.name == "MEDIA_ACK"));
    assert_eq!(
        (records[0].outgoing, records[0].name),
        (true, "VERSION_REQUEST"),
        "handshake comes first"
    );
    assert!(
        records
            .iter()
            .any(|r| !r.outgoing && r.name == "VERSION_RESPONSE")
    );
    assert!(
        records
            .iter()
            .any(|r| r.outgoing && r.name == "ENCAPSULATED_SSL")
    );
    assert!(
        records
            .iter()
            .any(|r| r.outgoing && r.name == "AUTH_COMPLETE")
    );
}

#[tokio::test]
async fn stalled_handshake_times_out() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let (hu_tls, _) = test_tls_pair();
    let (hu_io, mut peer) = tokio::io::duplex(1 << 16);
    // Answers the version request like the smartBox, then never speaks TLS.
    tokio::spawn(async move {
        let mut buf = [0u8; 4096];
        let _ = peer.read(&mut buf).await;
        let _ = peer
            .write_all(&[
                0x00, 0x03, 0x00, 0x08, 0x00, 0x02, 0x00, 0x01, 0x00, 0x07, 0x00, 0x00,
            ])
            .await;
        while peer.read(&mut buf).await.map(|n| n > 0).unwrap_or(false) {}
    });
    let (link, hu) = headunit_side(hu_tls);
    let (_cmd_tx, cmd_rx) = mpsc::channel(1);
    let (ev_tx, _ev_rx) = mpsc::channel(16);
    let timing = SessionTiming {
        handshake_timeout: Duration::from_millis(300),
        ..SessionTiming::default()
    };
    let end = tokio::time::timeout(
        Duration::from_secs(3),
        run_session(hu_io, link, hu, cmd_rx, ev_tx, timing),
    )
    .await
    .expect("stalled handshake never timed out");
    assert_eq!(end.unwrap(), EndReason::Timeout);
}

#[tokio::test(flavor = "multi_thread")]
async fn unanswered_byebye_still_quits() {
    let (hu_tls, md_tls) = test_tls_pair();
    let (hu_io, md_io) = tokio::io::duplex(1 << 20);
    let script = Script {
        video_frames: 5,
        open_audio: false,
        linger: Duration::from_secs(60),
        ignore_byebye: true,
    };
    let _phone = tokio::spawn(FakePhone::new(md_tls, script).run(md_io));
    let (link, hu) = headunit_side(hu_tls);
    let (cmd_tx, cmd_rx) = mpsc::channel(16);
    let (ev_tx, mut ev_rx) = mpsc::channel(4096);
    let timing = SessionTiming {
        byebye_timeout: Duration::from_millis(300),
        ..SessionTiming::default()
    };
    let session = tokio::spawn(run_session(hu_io, link, hu, cmd_rx, ev_tx, timing));
    loop {
        match tokio::time::timeout(Duration::from_secs(10), ev_rx.recv())
            .await
            .expect("no video")
        {
            Some(HuEvent::VideoStarted { .. }) => break,
            Some(_) => {}
            None => panic!("session ended before video"),
        }
    }
    cmd_tx.send(HuCommand::Quit).await.unwrap();
    let end = tokio::time::timeout(Duration::from_secs(3), session)
        .await
        .expect("quit hung on a silent phone");
    assert_eq!(end.unwrap().unwrap(), EndReason::Quit);
}
