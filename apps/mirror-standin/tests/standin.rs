//! The stand-in against an in-process agent whose car is the emulator's head unit.

use std::sync::OnceLock;
use std::time::Duration;

use cardroid_fakephone::{synthetic_clip, test_tls_pair};
use cardroid_headunit::events::{HuCommand, HuEvent};
use cardroid_headunit::headunit::HeadUnit;
use cardroid_headunit::profile::CarProfile;
use cardroid_headunit::session::{SessionTiming, run_session};
use cardroid_keyagent::driver::{AgentSetup, Timing, run_agent};
use cardroid_keyagent::{AgentConfig, Screen, ScreenKind, ScreenSet};
use cardroid_protocol::link::Link;
use cardroid_protocol::tls::{Role, TlsMaterial, TlsSession};
use mirror_standin::run_standin;
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio::time::{Instant, timeout, timeout_at};

const TOKEN: &[u8] = b"standin test token";
const WAIT: Duration = Duration::from_secs(20);

/// An RSA certificate for the agent's car-facing TLS server (rcgen makes ECDSA keys, which
/// the car-like suites do not use). Generated once per test binary.
fn car_material() -> TlsMaterial {
    static MATERIAL: OnceLock<TlsMaterial> = OnceLock::new();
    MATERIAL
        .get_or_init(|| {
            use openssl::asn1::Asn1Time;
            use openssl::hash::MessageDigest;
            use openssl::pkey::PKey;
            use openssl::rsa::Rsa;
            use openssl::x509::{X509, X509NameBuilder};
            let key = PKey::from_rsa(Rsa::generate(2048).unwrap()).unwrap();
            let mut name = X509NameBuilder::new().unwrap();
            name.append_entry_by_text("CN", "cardroid-test-standin")
                .unwrap();
            let name = name.build();
            let mut cert = X509::builder().unwrap();
            cert.set_version(2).unwrap();
            cert.set_subject_name(&name).unwrap();
            cert.set_issuer_name(&name).unwrap();
            cert.set_pubkey(&key).unwrap();
            cert.set_not_before(&Asn1Time::days_from_now(0).unwrap())
                .unwrap();
            cert.set_not_after(&Asn1Time::days_from_now(1).unwrap())
                .unwrap();
            cert.sign(&key, MessageDigest::sha256()).unwrap();
            TlsMaterial::from_pem(
                &cert.build().to_pem().unwrap(),
                &key.private_key_to_pem_pkcs8().unwrap(),
            )
            .unwrap()
        })
        .clone()
}

fn screen() -> Screen {
    let still = synthetic_clip(1280, 720, 1);
    Screen {
        fps: 10,
        codec_config: still[0].clone(),
        frames: vec![still[1].clone()],
    }
}

#[tokio::test]
async fn streams_to_an_agent() {
    let (hu_tls, _) = test_tls_pair();
    let (car_io, agent_car_io) = tokio::io::duplex(1 << 20);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let side = listener.local_addr().unwrap();
    let (_phones, phones_rx) = mpsc::channel(1);
    let (agent_tx, mut agent_events) = mpsc::channel(1024);
    tokio::spawn(async move { while agent_events.recv().await.is_some() {} });
    let mut screens = ScreenSet::new();
    screens.insert(ScreenKind::Waiting, 1280, 720, false, screen());
    screens.insert(ScreenKind::Paused, 1280, 720, false, screen());
    let setup = AgentSetup {
        config: AgentConfig::default(),
        car_tls: car_material(),
        phone_tls: hu_tls.clone(),
        token: TOKEN.to_vec(),
        screens,
        timing: Timing::default(),
        key_log: None,
    };
    let agent = tokio::spawn(run_agent(
        Box::new(agent_car_io),
        phones_rx,
        Some(listener),
        setup,
        agent_tx,
    ));

    let link = Link::headunit(TlsSession::new(Role::HeadUnit, hu_tls).unwrap(), (1, 1));
    let headunit = HeadUnit::new(CarProfile::builtin("generic-1280x720").unwrap());
    let (car_commands, commands_rx) = mpsc::channel(16);
    let (hu_tx, mut hu_rx) = mpsc::channel(64);
    let (forward, mut car_events) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Some(e) = hu_rx.recv().await {
            if forward.send(e).is_err() {
                break;
            }
        }
    });
    let car = tokio::spawn(run_session(
        car_io,
        link,
        headunit,
        commands_rx,
        hu_tx,
        SessionTiming::default(),
    ));

    let report = timeout(WAIT, run_standin(side, TOKEN, 2))
        .await
        .expect("the stand-in did not finish")
        .expect("the stand-in failed");
    assert!(report.statuses >= 1, "{report:?}");
    assert!(report.frames_sent >= 5, "{report:?}");

    // The car got the stand-in's codec configuration, then its frames.
    let config = synthetic_clip(1280, 720, 1)[0].clone();
    let deadline = Instant::now() + WAIT;
    let (mut got_config, mut frames) = (false, 0);
    while !(got_config && frames >= 3) {
        match timeout_at(deadline, car_events.recv()).await {
            Ok(Some(HuEvent::VideoFrame {
                codec_config, data, ..
            })) => {
                if codec_config && data == config {
                    got_config = true;
                } else if got_config && !codec_config {
                    frames += 1;
                }
            }
            Ok(Some(_)) => {}
            Ok(None) | Err(_) => panic!("the car did not get the stand-in's video"),
        }
    }

    car_commands.send(HuCommand::Quit).await.unwrap();
    let _ = timeout(WAIT, car).await;
    let _ = timeout(WAIT, agent).await;
}

#[tokio::test]
async fn reader_error_is_reported() {
    use cardroid_keyagent::side::{
        SIDE_VERSION, SideDecoder, SideMsg, StreamOffer, auth_mac, encode,
    };
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn frame(msg: &SideMsg) -> Vec<u8> {
        let mut out = Vec::new();
        encode(msg, &mut out);
        out
    }

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    // A key that completes the handshake, then sends a frame of an unknown type.
    let server = tokio::spawn(async move {
        let (mut s, _) = listener.accept().await.unwrap();
        let mut dec = SideDecoder::new();
        let mut buf = [0u8; 4096];
        let nonce = [3u8; 16];
        let mut stage = 0;
        'outer: loop {
            let n = s.read(&mut buf).await.unwrap();
            if n == 0 {
                return;
            }
            dec.push(&buf[..n]);
            while let Some(m) = dec.next().unwrap() {
                match (stage, m) {
                    (0, SideMsg::Hello { version, .. }) => {
                        assert_eq!(version, SIDE_VERSION);
                        s.write_all(&frame(&SideMsg::Challenge { nonce }))
                            .await
                            .unwrap();
                        stage = 1;
                    }
                    (1, SideMsg::Auth { mac }) => {
                        assert_eq!(mac, auth_mac(TOKEN, &nonce));
                        let offer = StreamOffer {
                            width: 64,
                            height: 64,
                            fps: 5,
                            density: 160,
                            profile_idc: 66,
                            level_idc: 31,
                            max_bitrate_kbps: 500,
                            audio_sample_rate: 48000,
                            audio_channels: 2,
                        };
                        s.write_all(&frame(&SideMsg::Welcome { offer }))
                            .await
                            .unwrap();
                        s.write_all(&[0, 0, 0, 1, 0xEE]).await.unwrap();
                        break 'outer;
                    }
                    _ => {}
                }
            }
        }
        // Keep the socket open until the stand-in has given up.
        let _ = timeout(WAIT, async {
            while s.read(&mut buf).await.unwrap_or(0) > 0 {}
        })
        .await;
    });

    let result = timeout(WAIT, run_standin(addr, TOKEN, 5))
        .await
        .expect("the stand-in did not finish");
    assert!(
        matches!(
            result,
            Err(mirror_standin::StandinError::Side(
                cardroid_keyagent::side_net::SideNetError::Protocol(_)
            ))
        ),
        "{result:?}"
    );
    let _ = timeout(WAIT, server).await;
}
