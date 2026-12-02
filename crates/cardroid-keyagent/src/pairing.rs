//! The pairing link: what the companion app needs to reach a key and authenticate on its side
//! channel, shown to the phone as a QR code by `cardroid-key pairing-qr`.
//!
//! `cardroid://pair?v=1&port=<port>&token=<base64url, no padding>[&host=<host>]`. Without `host`
//! the app connects to the gateway of the phone's Wi-Fi, which is the key when the phone is
//! on the key's network; a desk agent names its address. The token is the key's secret: the
//! link is never printed or logged as text.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

const PREFIX: &str = "cardroid://pair?";
const VERSION: &str = "1";

/// What the companion needs to pair with one key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pairing {
    /// Address of the agent; `None` means the gateway of the phone's Wi-Fi.
    pub host: Option<String>,
    /// Side-channel TCP port.
    pub port: u16,
    /// The pairing token (HMAC key of the side channel).
    pub token: Vec<u8>,
}

/// Why a pairing link was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PairingError {
    #[error("not an cardroid pairing link")]
    Scheme,
    #[error("unsupported pairing link version")]
    Version,
    #[error("the link carries no valid token")]
    Token,
    #[error("the link carries no valid port")]
    Port,
    #[error("the link's host is empty")]
    Host,
}

/// The link for `p`.
pub fn pairing_uri(p: &Pairing) -> String {
    let mut uri = format!(
        "{PREFIX}v={VERSION}&port={}&token={}",
        p.port,
        URL_SAFE_NO_PAD.encode(&p.token)
    );
    if let Some(host) = &p.host {
        uri.push_str("&host=");
        uri.push_str(host);
    }
    uri
}

/// Reads a pairing link; unknown parameters are ignored.
///
/// # Errors
/// [`PairingError`] for another scheme or version, a missing or empty token, a missing or
/// out-of-range port, or an empty host.
pub fn parse_pairing_uri(s: &str) -> Result<Pairing, PairingError> {
    let query = s.strip_prefix(PREFIX).ok_or(PairingError::Scheme)?;
    let (mut version, mut port, mut token, mut host) = (None, None, None, None);
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        match k {
            "v" => version = Some(v),
            "port" => port = Some(v),
            "token" => token = Some(v),
            "host" => host = Some(v),
            _ => {}
        }
    }
    if version != Some(VERSION) {
        return Err(PairingError::Version);
    }
    let token = token
        .filter(|t| !t.is_empty())
        .and_then(|t| URL_SAFE_NO_PAD.decode(t).ok())
        .filter(|t| !t.is_empty())
        .ok_or(PairingError::Token)?;
    let port = port
        .and_then(|p| p.parse::<u16>().ok())
        .filter(|&p| p != 0)
        .ok_or(PairingError::Port)?;
    let host = match host {
        Some("") => return Err(PairingError::Host),
        h => h.map(str::to_owned),
    };
    Ok(Pairing { host, port, token })
}
