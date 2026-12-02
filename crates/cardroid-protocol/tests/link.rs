use cardroid_protocol::frame::{FrameDecoder, fragment};
use cardroid_protocol::ids::*;
use cardroid_protocol::link::{Link, LinkError, LinkEvent};
use cardroid_protocol::message::{Message, VersionResponse};
use cardroid_protocol::tls::{Role, TlsMaterial, TlsSession};

fn material(name: &str) -> TlsMaterial {
    let ck = rcgen::generate_simple_self_signed(vec![name.to_string()]).unwrap();
    TlsMaterial::from_pem(
        ck.cert.pem().as_bytes(),
        ck.signing_key.serialize_pem().as_bytes(),
    )
    .unwrap()
}

fn pair(phone_version: (u16, u16)) -> (Link, Link) {
    let hu = Link::headunit(
        TlsSession::new(Role::HeadUnit, material("hu")).unwrap(),
        (1, 1),
    );
    let phone = Link::phone(
        TlsSession::new(Role::Phone, material("md")).unwrap(),
        phone_version,
    );
    (hu, phone)
}

/// Delivers `bytes` to `to`, then bounces replies until both sides go quiet.
/// Returns (events seen by `from`, events seen by `to`, number of wire frames sent to `to`).
fn pump(
    from: &mut Link,
    to: &mut Link,
    mut bytes: Vec<u8>,
) -> (Vec<LinkEvent>, Vec<LinkEvent>, usize) {
    let (mut ev_from, mut ev_to, mut frames_to) = (Vec::new(), Vec::new(), 0);
    for _ in 0..50 {
        if bytes.is_empty() {
            return (ev_from, ev_to, frames_to);
        }
        frames_to += count_frames(&bytes);
        ev_to.extend(to.receive(&bytes).unwrap());
        let back = to.take_outgoing();
        if back.is_empty() {
            return (ev_from, ev_to, frames_to);
        }
        ev_from.extend(from.receive(&back).unwrap());
        bytes = from.take_outgoing();
    }
    panic!("links kept talking for 50 rounds");
}

fn count_frames(bytes: &[u8]) -> usize {
    let mut d = FrameDecoder::new();
    d.push(bytes);
    let mut n = 0;
    while d.next_frame().unwrap().is_some() {
        n += 1;
    }
    n
}

fn authenticated_pair() -> (Link, Link) {
    let (mut hu, mut phone) = pair((1, 7));
    let start = hu.start().unwrap();
    let (ev_hu, ev_phone, _) = pump(&mut hu, &mut phone, start);
    assert!(ev_hu.contains(&LinkEvent::Authenticated), "{ev_hu:?}");
    assert!(ev_phone.contains(&LinkEvent::Authenticated), "{ev_phone:?}");
    (hu, phone)
}

#[test]
fn headunit_and_phone_authenticate() {
    let (mut hu, mut phone) = pair((1, 7));
    let start = hu.start().unwrap();
    assert_eq!(
        start,
        [0x00, 0x03, 0x00, 0x06, 0x00, 0x01, 0x00, 0x01, 0x00, 0x01]
    );
    assert!(phone.start().unwrap().is_empty());
    let (ev_hu, ev_phone, _) = pump(&mut hu, &mut phone, start);
    assert_eq!(
        ev_hu.first(),
        Some(&LinkEvent::VersionAgreed { major: 1, minor: 7 })
    );
    assert_eq!(ev_hu.last(), Some(&LinkEvent::Authenticated));
    assert_eq!(ev_phone.last(), Some(&LinkEvent::Authenticated));
    assert!(hu.is_authenticated() && phone.is_authenticated());
}

#[test]
fn encrypted_message_round_trip() {
    let (mut hu, mut phone) = authenticated_pair();
    let msg = Message::raw(0, SERVICE_DISCOVERY_RESPONSE, vec![1, 2, 3]);
    let wire = hu.send(&msg).unwrap();
    let (_, ev_phone, _) = pump(&mut hu, &mut phone, wire);
    assert_eq!(ev_phone, [LinkEvent::Message(msg)]);
}

#[test]
fn large_encrypted_message() {
    let (mut hu, mut phone) = authenticated_pair();
    let body: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
    let msg = Message::raw(2, MEDIA_DATA, body);
    let wire = phone.send(&msg).unwrap();
    let (_, ev_hu, frames) = pump(&mut phone, &mut hu, wire);
    assert!(
        frames > 1,
        "a 100 kB message must span several frames, got {frames}"
    );
    assert_eq!(ev_hu, [LinkEvent::Message(msg)]);
}

#[test]
fn unknown_id_passes_through() {
    let (mut hu, mut phone) = authenticated_pair();
    let msg = Message::raw(9, 0x7777, vec![0xde, 0xad]).control();
    let wire = phone.send(&msg).unwrap();
    let (_, ev_hu, _) = pump(&mut phone, &mut hu, wire);
    assert_eq!(ev_hu, [LinkEvent::Message(msg)]);
}

#[test]
fn version_mismatch_is_error() {
    let (mut hu, _) = pair((1, 7));
    hu.start().unwrap();
    let resp = Message::raw(
        CONTROL_CHANNEL,
        VERSION_RESPONSE,
        VersionResponse {
            major: 1,
            minor: 7,
            status: 0xFFFF,
        }
        .encode(),
    )
    .plain();
    let mut wire = Vec::new();
    for f in fragment(0, resp.frame_flags(), &resp.to_payload()) {
        f.encode(&mut wire);
    }
    assert!(matches!(
        hu.receive(&wire),
        Err(LinkError::VersionMismatch { status: 0xFFFF })
    ));
}

#[test]
fn handshake_messages_are_reported() {
    use cardroid_protocol::link::HandshakeRecord;
    let (mut hu, mut phone) = pair((1, 7));
    let start = hu.start().unwrap();
    pump(&mut hu, &mut phone, start);
    let log: Vec<HandshakeRecord> = hu.take_handshake_log();
    let first = &log[0];
    assert!(
        first.outgoing && first.id == VERSION_REQUEST && first.len == 4,
        "{first:?}"
    );
    assert!(log.iter().any(|r| !r.outgoing && r.id == VERSION_RESPONSE));
    assert!(
        log.iter()
            .any(|r| r.outgoing && r.id == ENCAPSULATED_SSL && r.len > 100),
        "ClientHello"
    );
    assert!(log.iter().any(|r| !r.outgoing && r.id == ENCAPSULATED_SSL));
    assert!(log.iter().any(|r| r.outgoing && r.id == AUTH_COMPLETE));
    assert!(hu.take_handshake_log().is_empty(), "drained");
    assert!(
        phone
            .take_handshake_log()
            .iter()
            .any(|r| !r.outgoing && r.id == AUTH_COMPLETE)
    );
}

/// A head unit that started over (its own session restarted while the phone's link stayed
/// up) sends a fresh version request: the phone side reports the restart instead of passing it
/// on as a message of the old session.
#[test]
fn phone_side_reports_a_restarted_headunit() {
    let (_, mut phone) = authenticated_pair();
    let (mut fresh_hu, _) = pair((1, 7));
    let hello = fresh_hu.start().unwrap();
    match phone.receive(&hello) {
        Err(LinkError::PeerRestarted) => {}
        other => panic!("expected PeerRestarted, got {other:?}"),
    }
}

#[test]
fn both_sides_report_the_negotiated_cipher() {
    let (hu, phone) = pair((1, 1));
    assert_eq!(
        hu.cipher(),
        None,
        "nothing is negotiated before the handshake"
    );
    assert_eq!(phone.cipher(), None);
    let (hu, phone) = authenticated_pair();
    let suite = hu.cipher().expect("the head unit's suite");
    assert!(suite.contains("GCM"), "an AEAD suite, got {suite}");
    assert!(phone.cipher().is_some(), "the phone's suite");
}
