use cardroid_protocol::link::{Link, LinkEvent};
use cardroid_protocol::tls::{OpenSslOptions, Role, TlsError, TlsMaterial, TlsSession};

fn material(name: &str) -> TlsMaterial {
    let ck = rcgen::generate_simple_self_signed(vec![name.to_string()]).unwrap();
    TlsMaterial::from_pem(
        ck.cert.pem().as_bytes(),
        ck.signing_key.serialize_pem().as_bytes(),
    )
    .unwrap()
}

fn handshake_pair() -> (TlsSession, TlsSession) {
    let mut hu = TlsSession::new(Role::HeadUnit, material("headunit")).unwrap();
    let mut phone = TlsSession::new(Role::Phone, material("phone")).unwrap();
    let mut to_phone = hu.start().unwrap();
    assert!(
        !to_phone.is_empty(),
        "head unit must open with a ClientHello"
    );
    assert!(phone.start().unwrap().is_empty());
    for _ in 0..10 {
        let to_hu = phone.handshake(&to_phone).unwrap();
        to_phone = if to_hu.is_empty() {
            Vec::new()
        } else {
            hu.handshake(&to_hu).unwrap()
        };
        if !hu.is_handshaking() && !phone.is_handshaking() && to_phone.is_empty() {
            return (hu, phone);
        }
    }
    panic!("handshake did not finish in 10 round trips");
}

#[test]
fn handshake_in_memory() {
    let (hu, phone) = handshake_pair();
    assert!(!hu.is_handshaking());
    assert!(!phone.is_handshaking());
    assert!(hu.peer_subject().unwrap().contains("rcgen"));
    assert!(phone.peer_subject().is_some());
}

#[test]
fn records_are_independent() {
    let (mut hu, mut phone) = handshake_pair();
    let a = hu.encrypt(b"first chunk").unwrap();
    let b = hu.encrypt(&[7u8; 3000]).unwrap();
    assert_eq!(phone.decrypt(&a).unwrap(), b"first chunk");
    assert_eq!(phone.decrypt(&b).unwrap(), vec![7u8; 3000]);
    let c = phone.encrypt(b"reply").unwrap();
    assert_eq!(hu.decrypt(&c).unwrap(), b"reply");
}

#[test]
fn missing_cert_dir_names_files() {
    let dir = tempfile::tempdir().unwrap();
    match TlsMaterial::load_dir(dir.path(), Role::HeadUnit) {
        Err(TlsError::MissingFile(p)) => assert!(p.ends_with("hu_cert.pem"), "{p:?}"),
        other => panic!("expected MissingFile, got {other:?}"),
    }
    match TlsMaterial::load_dir(dir.path(), Role::Phone) {
        Err(TlsError::MissingFile(p)) => assert!(p.ends_with("md_cert.pem"), "{p:?}"),
        other => panic!("expected MissingFile, got {other:?}"),
    }
}

#[test]
fn garbage_pem_is_error() {
    assert!(matches!(
        TlsMaterial::from_pem(b"not a certificate", b"not a key"),
        Err(TlsError::BadPem { .. })
    ));
}

#[test]
fn encrypt_before_handshake_is_error() {
    let mut hu = TlsSession::new(Role::HeadUnit, material("headunit")).unwrap();
    assert!(matches!(hu.encrypt(b"x"), Err(TlsError::NotReady)));
}

fn v1_material() -> TlsMaterial {
    TlsMaterial::from_pem(
        include_bytes!("fixtures/v1_cert.pem"),
        include_bytes!("fixtures/v1_key.pem"),
    )
    .unwrap()
}

#[test]
fn x509_v1_certificates_work_in_both_roles() {
    let mut hu =
        TlsSession::new(Role::HeadUnit, v1_material()).expect("v1 head-unit certificate accepted");
    let mut phone = TlsSession::new(Role::Phone, material("phone")).unwrap();
    let mut to_phone = hu.start().unwrap();
    for _ in 0..10 {
        let to_hu = phone.handshake(&to_phone).unwrap();
        to_phone = if to_hu.is_empty() {
            Vec::new()
        } else {
            hu.handshake(&to_hu).unwrap()
        };
        if !hu.is_handshaking() && !phone.is_handshaking() {
            break;
        }
    }
    assert!(!hu.is_handshaking() && !phone.is_handshaking());
    assert!(phone.peer_subject().unwrap().contains("throwaway v1"));
    assert!(
        TlsSession::new(Role::Phone, v1_material()).is_ok(),
        "v1 phone certificate accepted"
    );
}

/// A TLS server that behaves like the smartBox key: TLS 1.2 only, plain RSA key exchange
/// (`AES256-GCM-SHA384`), RSA certificate, asks for a client certificate.
mod rsa_kex_server {
    use std::collections::VecDeque;
    use std::io::{Read, Write};

    use openssl::asn1::Asn1Time;
    use openssl::hash::MessageDigest;
    use openssl::pkey::PKey;
    use openssl::rsa::Rsa;
    use openssl::ssl::{
        ErrorCode, Ssl, SslContext, SslMethod, SslStream, SslVerifyMode, SslVersion,
    };
    use openssl::x509::{X509, X509NameBuilder};

    #[derive(Default)]
    pub struct Mem {
        pub inbound: VecDeque<u8>,
        pub outbound: Vec<u8>,
    }
    impl Read for Mem {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.inbound.is_empty() {
                return Err(std::io::ErrorKind::WouldBlock.into());
            }
            let n = buf.len().min(self.inbound.len());
            for (i, b) in self.inbound.drain(..n).enumerate() {
                buf[i] = b;
            }
            Ok(n)
        }
    }
    impl Write for Mem {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.outbound.extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    pub fn new() -> SslStream<Mem> {
        let key = PKey::from_rsa(Rsa::generate(2048).unwrap()).unwrap();
        let mut name = X509NameBuilder::new().unwrap();
        name.append_entry_by_text("O", "CarService").unwrap();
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
        let cert = cert.build();
        let mut ctx = SslContext::builder(SslMethod::tls_server()).unwrap();
        ctx.set_min_proto_version(Some(SslVersion::TLS1_2)).unwrap();
        ctx.set_max_proto_version(Some(SslVersion::TLS1_2)).unwrap();
        ctx.set_cipher_list("AES256-GCM-SHA384:@SECLEVEL=0")
            .unwrap();
        ctx.set_certificate(&cert).unwrap();
        ctx.set_private_key(&key).unwrap();
        ctx.set_verify_callback(SslVerifyMode::PEER, |_, _| true);
        let mut ssl = Ssl::new(&ctx.build()).unwrap();
        ssl.set_accept_state();
        SslStream::new(ssl, Mem::default()).unwrap()
    }

    /// Feeds bytes, advances the handshake; returns (bytes to send back, done).
    pub fn step(s: &mut SslStream<Mem>, incoming: &[u8]) -> (Vec<u8>, bool) {
        s.get_mut().inbound.extend(incoming.iter().copied());
        let done = match s.do_handshake() {
            Ok(()) => true,
            Err(e) if e.code() == ErrorCode::WANT_READ => false,
            Err(e) => panic!("server handshake failed: {e}"),
        };
        (std::mem::take(&mut s.get_mut().outbound), done)
    }
}

#[test]
fn headunit_handshakes_with_rsa_kex_only_server() {
    let mut hu = TlsSession::new(Role::HeadUnit, v1_material()).unwrap();
    let mut server = rsa_kex_server::new();
    let mut to_server = hu.start().unwrap();
    let mut server_done = false;
    for _ in 0..10 {
        let (to_hu, done) = rsa_kex_server::step(&mut server, &to_server);
        server_done = done;
        to_server = if to_hu.is_empty() {
            Vec::new()
        } else {
            hu.handshake(&to_hu).unwrap()
        };
        if server_done && !hu.is_handshaking() && to_server.is_empty() {
            break;
        }
    }
    assert!(
        server_done && !hu.is_handshaking(),
        "handshake with an RSA-key-exchange-only server must complete"
    );
    assert_eq!(
        server.ssl().current_cipher().unwrap().name(),
        "AES256-GCM-SHA384"
    );
    assert!(
        server
            .ssl()
            .servername(openssl::ssl::NameType::HOST_NAME)
            .is_none(),
        "no SNI, like a car"
    );
    let record = hu.encrypt(b"hello key").unwrap();
    server.get_mut().inbound.extend(record);
    let mut buf = [0u8; 32];
    let n = std::io::Read::read(&mut server, &mut buf).unwrap();
    assert_eq!(&buf[..n], b"hello key");
    assert!(hu.peer_subject().unwrap().contains("CarService"));
}

/// An RSA certificate pair (plain-RSA key exchange needs an RSA key; rcgen makes ECDSA).
fn rsa_material(name: &str) -> TlsMaterial {
    use openssl::asn1::Asn1Time;
    use openssl::hash::MessageDigest;
    use openssl::pkey::PKey;
    use openssl::rsa::Rsa;
    use openssl::x509::{X509, X509NameBuilder};
    let key = PKey::from_rsa(Rsa::generate(2048).unwrap()).unwrap();
    let mut n = X509NameBuilder::new().unwrap();
    n.append_entry_by_text("CN", name).unwrap();
    let n = n.build();
    let mut b = X509::builder().unwrap();
    b.set_version(2).unwrap();
    b.set_subject_name(&n).unwrap();
    b.set_issuer_name(&n).unwrap();
    b.set_pubkey(&key).unwrap();
    b.set_not_before(&Asn1Time::days_from_now(0).unwrap())
        .unwrap();
    b.set_not_after(&Asn1Time::days_from_now(1).unwrap())
        .unwrap();
    b.sign(&key, MessageDigest::sha256()).unwrap();
    TlsMaterial::from_pem(
        &b.build().to_pem().unwrap(),
        &key.private_key_to_pem_pkcs8().unwrap(),
    )
    .unwrap()
}

fn openssl_pair(hu_ciphers: Option<&str>) -> (TlsSession, TlsSession) {
    let hu_opts = OpenSslOptions {
        cipher_list: hu_ciphers.map(str::to_string),
    };
    let mut hu = TlsSession::new_openssl(Role::HeadUnit, material("headunit"), &hu_opts).unwrap();
    let mut server = TlsSession::new_openssl(
        Role::Phone,
        rsa_material("phone"),
        &OpenSslOptions::default(),
    )
    .unwrap();
    let mut to_server = hu.start().unwrap();
    assert!(server.start().unwrap().is_empty());
    for _ in 0..10 {
        let to_hu = server.handshake(&to_server).unwrap();
        to_server = if to_hu.is_empty() {
            Vec::new()
        } else {
            hu.handshake(&to_hu).unwrap()
        };
        if !hu.is_handshaking() && !server.is_handshaking() && to_server.is_empty() {
            return (hu, server);
        }
    }
    panic!("handshake did not finish in 10 round trips");
}

#[test]
fn openssl_server_accepts_plain_rsa() {
    let (mut hu, mut server) = openssl_pair(Some("AES256-GCM-SHA384"));
    assert_eq!(server.cipher().as_deref(), Some("AES256-GCM-SHA384"));
    assert_eq!(hu.cipher().as_deref(), Some("AES256-GCM-SHA384"));
    let a = hu.encrypt(b"ping").unwrap();
    assert_eq!(server.decrypt(&a).unwrap(), b"ping");
    let b = server.encrypt(b"ping").unwrap();
    assert_eq!(hu.decrypt(&b).unwrap(), b"ping");
}

#[test]
fn openssl_server_prefers_ecdhe_by_default() {
    let (_hu, server) = openssl_pair(None);
    assert!(
        server.cipher().unwrap().starts_with("ECDHE"),
        "{:?}",
        server.cipher()
    );
}

#[test]
fn openssl_server_logs_client_certificate() {
    let (_hu, server) = openssl_pair(None);
    assert!(server.peer_subject().unwrap().contains("rcgen"));
}

#[test]
fn openssl_server_accepts_v1_client_certificate() {
    let mut hu = TlsSession::new(Role::HeadUnit, v1_material()).unwrap();
    let mut server = TlsSession::new_openssl(
        Role::Phone,
        rsa_material("phone"),
        &OpenSslOptions::default(),
    )
    .unwrap();
    let mut to_server = hu.start().unwrap();
    for _ in 0..10 {
        let to_hu = server.handshake(&to_server).unwrap();
        to_server = if to_hu.is_empty() {
            Vec::new()
        } else {
            hu.handshake(&to_hu).unwrap()
        };
        if !hu.is_handshaking() && !server.is_handshaking() {
            break;
        }
    }
    assert!(!server.is_handshaking());
    assert!(server.peer_subject().unwrap().contains("throwaway v1"));
}

#[test]
fn openssl_server_garbage_is_error_not_panic() {
    let mut server = TlsSession::new_openssl(
        Role::Phone,
        rsa_material("phone"),
        &OpenSslOptions::default(),
    )
    .unwrap();
    assert!(
        server
            .handshake(&[0x16, 0x03, 0x03, 0xff, 0xff, 1, 2, 3])
            .is_err()
    );
}

#[test]
fn rustls_session_reports_cipher() {
    let (hu, _phone) = handshake_pair();
    assert!(hu.cipher().is_some());
}

#[test]
fn link_over_openssl_server_authenticates() {
    let mut hu = Link::headunit(
        TlsSession::new(Role::HeadUnit, material("hu")).unwrap(),
        (1, 1),
    );
    let server =
        TlsSession::new_openssl(Role::Phone, rsa_material("md"), &OpenSslOptions::default())
            .unwrap();
    let mut phone = Link::phone(server, (1, 7));
    let mut bytes = hu.start().unwrap();
    let (mut hu_ok, mut phone_ok) = (false, false);
    for _ in 0..50 {
        if bytes.is_empty() {
            break;
        }
        phone_ok |= phone
            .receive(&bytes)
            .unwrap()
            .contains(&LinkEvent::Authenticated);
        let back = phone.take_outgoing();
        if back.is_empty() {
            break;
        }
        hu_ok |= hu
            .receive(&back)
            .unwrap()
            .contains(&LinkEvent::Authenticated);
        bytes = hu.take_outgoing();
    }
    assert!(hu_ok && phone_ok, "hu={hu_ok} phone={phone_ok}");
}
