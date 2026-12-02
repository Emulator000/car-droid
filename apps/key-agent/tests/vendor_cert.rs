//! The vendor's `raa.crt` container: decoding, its checks, and the TLS material made from it.
//! Every container here is synthetic: certificates are generated with OpenSSL on the spot.

use key_agent::run::car_material;
use key_agent::vendor_cert::{VendorCertError, decode_raa, encode_raa};
use openssl::asn1::Asn1Time;
use openssl::bn::BigNum;
use openssl::hash::MessageDigest;
use openssl::pkey::{PKey, Private};
use openssl::rsa::Rsa;
use openssl::x509::{X509, X509NameBuilder};

/// A self-signed X.509 v1 certificate (the vendor ships v1 and v3 ones; v1 is the one webpki
/// refuses) and its PKCS#8 key, as DER.
fn pair(org: &str) -> (Vec<u8>, Vec<u8>) {
    let key: PKey<Private> = PKey::from_rsa(Rsa::generate(2048).unwrap()).unwrap();
    let mut name = X509NameBuilder::new().unwrap();
    name.append_entry_by_text("O", org).unwrap();
    let name = name.build();
    let mut cert = X509::builder().unwrap();
    cert.set_version(0).unwrap();
    cert.set_serial_number(&BigNum::from_u32(1).unwrap().to_asn1_integer().unwrap())
        .unwrap();
    cert.set_subject_name(&name).unwrap();
    cert.set_issuer_name(&name).unwrap();
    cert.set_pubkey(&key).unwrap();
    cert.set_not_before(&Asn1Time::days_from_now(0).unwrap())
        .unwrap();
    cert.set_not_after(&Asn1Time::days_from_now(30).unwrap())
        .unwrap();
    cert.sign(&key, MessageDigest::sha256()).unwrap();
    (
        cert.build().to_der().unwrap(),
        key.private_key_to_pkcs8().unwrap(),
    )
}

#[test]
fn raa_round_trip() {
    let (cert, key) = pair("cardroid test");
    let container = encode_raa(&cert, &key, "20240101", "20341231");
    assert_eq!(container.len(), 24 + cert.len() + key.len());
    let decoded = decode_raa(&container).unwrap();
    assert_eq!(decoded.cert_der, cert);
    assert_eq!(decoded.key_der, key);
    assert_eq!(decoded.not_before, "20240101");
    assert_eq!(decoded.not_after, "20341231");
}

/// Builds a container by the format's own description (notAfter at 0, notBefore at 8, sum8 at
/// 18, xor8 at 19, lengths at 20 and 22, then each body byte transformed with the header read
/// backwards), so the decoder is pinned to the format and not only to `encode_raa`.
#[test]
fn raa_body_transform_matches_the_format() {
    let cert: Vec<u8> = (0u8..40).map(|b| b.wrapping_mul(7)).collect();
    let key: Vec<u8> = (0u8..30).map(|b| 0xff - b).collect();
    let plain: Vec<u8> = cert.iter().chain(&key).copied().collect();
    let mut header = [0u8; 24];
    header[0..8].copy_from_slice(b"20991231");
    header[8..16].copy_from_slice(b"20200102");
    header[18] = plain.iter().fold(0u8, |a, b| a.wrapping_add(*b));
    header[19] = plain.iter().fold(0u8, |a, b| a ^ b);
    header[20..22].copy_from_slice(&40u16.to_le_bytes());
    header[22..24].copy_from_slice(&30u16.to_le_bytes());
    let mut container = header.to_vec();
    for (i, p) in plain.iter().enumerate() {
        let k = header[23 - (i % 24)];
        container.push((p ^ k).wrapping_add(i as u8) ^ 0x24);
    }
    let decoded = decode_raa(&container).unwrap();
    assert_eq!(decoded.cert_der, cert);
    assert_eq!(decoded.key_der, key);
    assert_eq!(decoded.not_before, "20200102");
    assert_eq!(decoded.not_after, "20991231");
}

#[test]
fn raa_detects_bad_checksum() {
    let (cert, key) = pair("cardroid test");
    let mut container = encode_raa(&cert, &key, "20240101", "20341231");
    container[24 + 100] ^= 0x01;
    assert!(matches!(
        decode_raa(&container),
        Err(VendorCertError::BadChecksum)
    ));
}

#[test]
fn raa_rejects_lengths_past_end() {
    let (cert, key) = pair("cardroid test");
    let mut container = encode_raa(&cert, &key, "20240101", "20341231");
    let longer = u16::try_from(cert.len() + 1).unwrap();
    container[20..22].copy_from_slice(&longer.to_le_bytes());
    match decode_raa(&container) {
        Err(VendorCertError::BadLengths {
            cert: c,
            key: k,
            body,
        }) => {
            assert_eq!(c, cert.len() + 1);
            assert_eq!(k, key.len());
            assert_eq!(body, cert.len() + key.len());
        }
        other => panic!("expected BadLengths, got {:?}", other.err()),
    }
    // A part of 15 bytes or less is refused even when the lengths fill the body.
    let tiny = encode_raa(&[0x30; 15], &[0x30; 20], "20240101", "20341231");
    assert!(matches!(
        decode_raa(&tiny),
        Err(VendorCertError::BadLengths { cert: 15, .. })
    ));
}

#[test]
fn raa_rejects_oversize() {
    assert!(matches!(
        decode_raa(&[0u8; 8193]),
        Err(VendorCertError::TooLarge(8193))
    ));
}

#[test]
fn raa_rejects_short() {
    assert!(matches!(
        decode_raa(&[0u8; 23]),
        Err(VendorCertError::TooShort(23))
    ));
}

#[test]
fn raa_material_matches() {
    let (cert, key) = pair("cardroid test");
    let decoded = decode_raa(&encode_raa(&cert, &key, "20240101", "20341231")).unwrap();
    let material = decoded.to_tls_material().unwrap();
    assert_eq!(material.cert_chain.len(), 1);
    assert_eq!(material.cert_chain[0].as_ref(), cert.as_slice());

    let (other_cert, _) = pair("someone else");
    let foreign = decode_raa(&encode_raa(&other_cert, &key, "20240101", "20341231")).unwrap();
    assert!(matches!(
        foreign.to_tls_material(),
        Err(VendorCertError::KeyMismatch)
    ));

    let garbage = decode_raa(&encode_raa(&[0x55; 40], &key, "20240101", "20341231")).unwrap();
    assert!(matches!(
        garbage.to_tls_material(),
        Err(VendorCertError::NotDer(_))
    ));
}

#[test]
fn not_der_names_the_part() {
    let (cert, key) = pair("cardroid test");
    let truncated = decode_raa(&encode_raa(
        &cert,
        &key[..key.len() - 1],
        "20240101",
        "20341231",
    ))
    .unwrap()
    .to_tls_material()
    .unwrap_err()
    .to_string();
    assert!(truncated.contains("private key"), "{truncated}");
    let garbage = decode_raa(&encode_raa(&[0x55; 40], &key, "20240101", "20341231"))
        .unwrap()
        .to_tls_material()
        .unwrap_err()
        .to_string();
    assert!(garbage.contains("certificate"), "{garbage}");
}

#[test]
fn missing_container_names_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("raa.crt");
    let err = car_material(dir.path(), Some(&missing)).unwrap_err();
    let message = format!("{err:#}");
    assert!(
        message.contains(&missing.display().to_string()),
        "{message}"
    );
    assert!(message.contains("vendor container"), "{message}");
}

#[test]
fn container_replaces_the_pem_pair() {
    let dir = tempfile::tempdir().unwrap();
    let (cert, key) = pair("cardroid test");
    let path = dir.path().join("raa.crt");
    std::fs::write(&path, encode_raa(&cert, &key, "20240101", "20341231")).unwrap();
    // No md_cert.pem/md_key.pem in the directory: the container alone is enough.
    let material = car_material(dir.path(), Some(&path)).unwrap();
    assert_eq!(material.cert_chain[0].as_ref(), cert.as_slice());
    // Without the container the PEM pair is required, and its absence names the files.
    let err = format!("{:#}", car_material(dir.path(), None).unwrap_err());
    assert!(err.contains("md_cert.pem"), "{err}");
}
