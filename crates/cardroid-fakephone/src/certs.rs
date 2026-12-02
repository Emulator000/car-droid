//! Throwaway certificates for tests (generated at runtime, never stored).

use cardroid_protocol::tls::TlsMaterial;

fn generate(name: &str) -> TlsMaterial {
    let ck = rcgen::generate_simple_self_signed(vec![name.to_string()])
        .expect("generate test certificate");
    TlsMaterial::from_pem(
        ck.cert.pem().as_bytes(),
        ck.signing_key.serialize_pem().as_bytes(),
    )
    .expect("parse generated test certificate")
}

/// Self-signed `(head unit, phone)` TLS material for tests.
pub fn test_tls_pair() -> (TlsMaterial, TlsMaterial) {
    (
        generate("cardroid-test-headunit"),
        generate("cardroid-test-phone"),
    )
}
