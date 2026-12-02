use cardroid_fakephone::{FakePhone, Script, synthetic_clip, test_tls_pair};
use cardroid_protocol::ids::SERVICE_DISCOVERY_REQUEST;
use cardroid_protocol::link::{Link, LinkEvent};
use cardroid_protocol::tls::{Role, TlsSession};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[test]
fn synthetic_clip_decodes() {
    let clip = synthetic_clip(1280, 720, 5);
    assert_eq!(clip.len(), 6, "codec config + 5 access units");
    let mut decoder = openh264::decoder::Decoder::new().unwrap();
    for nal in openh264::nal_units(&clip[0]) {
        decoder.decode(nal).unwrap();
    }
    let mut pictures = 0;
    for au in &clip[1..] {
        for nal in openh264::nal_units(au) {
            if let Some(img) = decoder.decode(nal).unwrap() {
                use openh264::formats::YUVSource;
                assert_eq!(img.dimensions(), (1280, 720));
                pictures += 1;
            }
        }
    }
    assert_eq!(pictures, 5);
}

#[tokio::test]
async fn fakephone_talks_to_link_headunit() {
    let (hu_tls, md_tls) = test_tls_pair();
    let (mut hu_io, md_io) = tokio::io::duplex(1 << 20);
    let phone = tokio::spawn(FakePhone::new(md_tls, Script::default()).run(md_io));

    let mut hu = Link::headunit(TlsSession::new(Role::HeadUnit, hu_tls).unwrap(), (1, 1));
    hu_io.write_all(&hu.start().unwrap()).await.unwrap();
    let mut buf = vec![0u8; 65536];
    let (mut authenticated, mut got_sdr_request) = (false, false);
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    while !(authenticated && got_sdr_request) {
        let n = tokio::time::timeout_at(deadline, hu_io.read(&mut buf))
            .await
            .expect("timed out")
            .unwrap();
        assert!(n > 0, "fake phone closed the connection");
        for ev in hu.receive(&buf[..n]).unwrap() {
            match ev {
                LinkEvent::Authenticated => authenticated = true,
                LinkEvent::Message(m) if m.id == SERVICE_DISCOVERY_REQUEST => {
                    got_sdr_request = true
                }
                _ => {}
            }
        }
        let out = hu.take_outgoing();
        if !out.is_empty() {
            hu_io.write_all(&out).await.unwrap();
        }
    }
    drop(hu_io);
    assert!(
        phone.await.unwrap().is_err(),
        "phone ends with an error when the head unit vanishes"
    );
}
