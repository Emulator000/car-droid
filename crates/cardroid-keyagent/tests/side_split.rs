use std::time::Duration;

use cardroid_keyagent::side::{
    ControlCode, SIDE_VERSION, SideDecoder, SideMsg, StreamOffer, auth_mac, encode,
};
use cardroid_keyagent::side_net::SideClient;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::time::timeout;

const TOKEN: &[u8] = b"split token";
const WAIT: Duration = Duration::from_secs(10);

fn frame(msg: &SideMsg) -> Vec<u8> {
    let mut out = Vec::new();
    encode(msg, &mut out);
    out
}

#[tokio::test]
async fn split_halves_send_and_receive_after_a_handshake() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    // A key that welcomes, then sends a message in the same write and echoes the next one.
    let server = tokio::spawn(async move {
        let (mut s, _) = listener.accept().await.unwrap();
        let mut dec = SideDecoder::new();
        let mut buf = [0u8; 4096];
        let mut next = async |s: &mut tokio::net::TcpStream, dec: &mut SideDecoder| loop {
            if let Some(m) = dec.next().unwrap() {
                return m;
            }
            let n = s.read(&mut buf).await.unwrap();
            assert!(n > 0);
            dec.push(&buf[..n]);
        };
        assert!(
            matches!(next(&mut s, &mut dec).await, SideMsg::Hello { version, .. } if version == SIDE_VERSION)
        );
        let nonce = [5u8; 16];
        s.write_all(&frame(&SideMsg::Challenge { nonce }))
            .await
            .unwrap();
        match next(&mut s, &mut dec).await {
            SideMsg::Auth { mac } => assert_eq!(mac, auth_mac(TOKEN, &nonce)),
            other => panic!("{other:?}"),
        }
        let offer = StreamOffer {
            width: 640,
            height: 360,
            fps: 30,
            density: 160,
            profile_idc: 66,
            level_idc: 31,
            max_bitrate_kbps: 1000,
            audio_sample_rate: 48000,
            audio_channels: 2,
        };
        // Welcome and a first message in one write: the reader must not lose the second.
        let mut both = frame(&SideMsg::Welcome { offer });
        both.extend(frame(&SideMsg::Ping(1)));
        s.write_all(&both).await.unwrap();
        let got = next(&mut s, &mut dec).await;
        s.write_all(&frame(&got)).await.unwrap();
        got
    });

    let (client, offer) = timeout(WAIT, SideClient::connect(addr, TOKEN, "split"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(offer.width, 640);
    let (mut reader, mut writer) = client.into_split();
    assert_eq!(
        timeout(WAIT, reader.recv()).await.unwrap().unwrap(),
        SideMsg::Ping(1)
    );
    writer
        .send(&SideMsg::Control(ControlCode::StopMirror))
        .await
        .unwrap();
    assert_eq!(
        timeout(WAIT, reader.recv()).await.unwrap().unwrap(),
        SideMsg::Control(ControlCode::StopMirror)
    );
    assert_eq!(
        timeout(WAIT, server).await.unwrap().unwrap(),
        SideMsg::Control(ControlCode::StopMirror)
    );
}
