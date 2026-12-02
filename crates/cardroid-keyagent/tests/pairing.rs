// SPDX-License-Identifier: GPL-3.0-or-later
//! The link the companion app scans to pair with a key.

use cardroid_keyagent::pairing::{Pairing, PairingError, pairing_uri, parse_pairing_uri};

fn token() -> Vec<u8> {
    (0u8..32).collect()
}

#[test]
fn round_trip_with_and_without_host() {
    for host in [None, Some("127.0.0.1".to_owned())] {
        let p = Pairing {
            host,
            port: 5289,
            token: token(),
        };
        let uri = pairing_uri(&p);
        assert!(uri.starts_with("cardroid://pair?v=1&"), "{uri}");
        assert_eq!(parse_pairing_uri(&uri).unwrap(), p);
    }
    let key = pairing_uri(&Pairing {
        host: None,
        port: 5289,
        token: token(),
    });
    assert!(!key.contains("host="), "{key}");
}

#[test]
fn token_is_base64url_without_padding() {
    let uri = pairing_uri(&Pairing {
        host: None,
        port: 5289,
        token: vec![0xfb, 0xff],
    });
    assert!(uri.contains("token=-_8"), "{uri}");
    assert!(!uri.contains('='.to_string().repeat(2).as_str()));
}

#[test]
fn rejects_other_schemes_versions_and_empty_tokens() {
    let bad = [
        (
            "https://pair?v=1&port=5289&token=AAEC",
            PairingError::Scheme,
        ),
        (
            "cardroid://pair?v=2&port=5289&token=AAEC",
            PairingError::Version,
        ),
        (
            "cardroid://pair?port=5289&token=AAEC",
            PairingError::Version,
        ),
        ("cardroid://pair?v=1&port=5289&token=", PairingError::Token),
        ("cardroid://pair?v=1&port=5289", PairingError::Token),
        (
            "cardroid://pair?v=1&port=5289&token=!!",
            PairingError::Token,
        ),
        ("cardroid://pair?v=1&port=0&token=AAEC", PairingError::Port),
        (
            "cardroid://pair?v=1&port=70000&token=AAEC",
            PairingError::Port,
        ),
        ("cardroid://pair?v=1&token=AAEC", PairingError::Port),
        (
            "cardroid://pair?v=1&port=5289&token=AAEC&host=",
            PairingError::Host,
        ),
    ];
    for (uri, want) in bad {
        assert_eq!(parse_pairing_uri(uri), Err(want), "{uri}");
    }
}
