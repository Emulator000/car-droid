//! The vendor's `raa.crt` container: the phone-role certificate and key a key presents to the
//! car. The agent reads it so the car keeps seeing the certificate the key always showed it.
//!
//! The format was observed in the vendor service's loader; no vendor code is copied. A
//! container is at most 8192 bytes: a 24-byte header, then the certificate DER followed by the
//! private key DER, each byte obfuscated with a transform keyed by the header.
//!
//! | Offset | Size | Field |
//! |---|---|---|
//! | 0 | 8 | notAfter, ASCII `YYYYMMDD` |
//! | 8 | 8 | notBefore, ASCII `YYYYMMDD` |
//! | 16 | 2 | unused (zero) |
//! | 18 | 1 | sum of the decoded body bytes, mod 256 |
//! | 19 | 1 | xor of the decoded body bytes |
//! | 20 | 2 | certificate length, little-endian |
//! | 22 | 2 | key length, little-endian |
//!
//! Body byte `i` decodes as `((enc ^ 0x24) - i) ^ header[23 - i % 24]`, mod 256. Both lengths
//! must be over 15 bytes and together fill the body exactly. The dates are never compared with
//! the clock (the vendor's own certificate is used past its notAfter), so neither are they here.

use cardroid_protocol::tls::TlsMaterial;
use openssl::pkey::PKey;
use openssl::x509::X509;

/// The most the vendor service reads from a container.
pub const MAX_LEN: usize = 8192;
const HEADER_LEN: usize = 24;
/// Each part must be longer than this.
const MIN_PART: usize = 15;
const BODY_XOR: u8 = 0x24;

/// The certificate and key from a container, as DER, with the header's dates.
#[derive(Clone, PartialEq, Eq)]
pub struct VendorCert {
    /// The certificate (X.509, v1 or v3).
    pub cert_der: Vec<u8>,
    /// Its private key (PKCS#8).
    pub key_der: Vec<u8>,
    /// The header's notBefore date, `YYYYMMDD`.
    pub not_before: String,
    /// The header's notAfter date, `YYYYMMDD`.
    pub not_after: String,
}

/// Shows sizes and dates only: never the key.
impl std::fmt::Debug for VendorCert {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VendorCert")
            .field("cert_der", &format_args!("{} bytes", self.cert_der.len()))
            .field("key_der", &format_args!("{} bytes", self.key_der.len()))
            .field("not_before", &self.not_before)
            .field("not_after", &self.not_after)
            .finish()
    }
}

/// Why a container cannot be used. Messages name what failed, never the bytes.
#[derive(Debug, thiserror::Error)]
pub enum VendorCertError {
    /// More bytes than the vendor service reads.
    #[error("the container is {0} bytes, more than the {MAX_LEN} a key reads")]
    TooLarge(usize),
    /// Not even a whole header.
    #[error("the container is {0} bytes, shorter than its {HEADER_LEN}-byte header")]
    TooShort(usize),
    /// The header's lengths do not describe the body.
    #[error(
        "the header's lengths do not fit the body: certificate {cert} + key {key} bytes for a \
         {body}-byte body (each part must be over {MIN_PART} bytes and together fill the body)"
    )]
    BadLengths {
        /// Certificate length from the header.
        cert: usize,
        /// Key length from the header.
        key: usize,
        /// Bytes after the header.
        body: usize,
    },
    /// The decoded body fails the header's sum or xor check.
    #[error("the body fails its checksum (a damaged file, or not a raa.crt container)")]
    BadChecksum,
    /// The certificate or the key does not parse.
    #[error("not usable DER: {0}")]
    NotDer(String),
    /// The key belongs to another certificate.
    #[error("the private key does not belong to the certificate")]
    KeyMismatch,
}

/// The header byte that keys body byte `i`: the header read backwards, over and over.
fn key_byte(header: &[u8], i: usize) -> u8 {
    header[HEADER_LEN - 1 - i % HEADER_LEN]
}

fn sum8(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |a, b| a.wrapping_add(*b))
}

fn xor8(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |a, b| a ^ b)
}

/// The body index as the transform uses it: its low byte.
fn index_byte(i: usize) -> u8 {
    (i % 256) as u8
}

/// An 8-byte date field as text (NUL padding dropped, anything else kept as it reads).
fn date(field: &[u8]) -> String {
    String::from_utf8_lossy(field)
        .trim_end_matches('\0')
        .to_owned()
}

/// Decodes a container: header, lengths, body transform, then both checks.
///
/// # Errors
/// [`VendorCertError::TooLarge`] over [`MAX_LEN`] bytes, [`VendorCertError::TooShort`] under
/// 24, [`VendorCertError::BadLengths`] and [`VendorCertError::BadChecksum`]. The certificate and
/// key are not parsed here: [`VendorCert::to_tls_material`] does that.
pub fn decode_raa(bytes: &[u8]) -> Result<VendorCert, VendorCertError> {
    if bytes.len() > MAX_LEN {
        return Err(VendorCertError::TooLarge(bytes.len()));
    }
    if bytes.len() < HEADER_LEN {
        return Err(VendorCertError::TooShort(bytes.len()));
    }
    let (header, body) = bytes.split_at(HEADER_LEN);
    let cert = usize::from(u16::from_le_bytes([header[20], header[21]]));
    let key = usize::from(u16::from_le_bytes([header[22], header[23]]));
    if cert <= MIN_PART || key <= MIN_PART || cert + key != body.len() {
        return Err(VendorCertError::BadLengths {
            cert,
            key,
            body: body.len(),
        });
    }
    let plain: Vec<u8> = body
        .iter()
        .enumerate()
        .map(|(i, b)| (b ^ BODY_XOR).wrapping_sub(index_byte(i)) ^ key_byte(header, i))
        .collect();
    if sum8(&plain) != header[18] || xor8(&plain) != header[19] {
        return Err(VendorCertError::BadChecksum);
    }
    let (cert_der, key_der) = plain.split_at(cert);
    Ok(VendorCert {
        cert_der: cert_der.to_vec(),
        key_der: key_der.to_vec(),
        not_before: date(&header[8..16]),
        not_after: date(&header[0..8]),
    })
}

/// Builds a container, the inverse of [`decode_raa`] (for tests and fixtures). Dates are cut
/// or NUL-padded to 8 bytes; a part over 65535 bytes gets a saturated length, which
/// [`decode_raa`] then refuses.
pub fn encode_raa(cert_der: &[u8], key_der: &[u8], not_before: &str, not_after: &str) -> Vec<u8> {
    let field = |s: &str| {
        let mut f = [0u8; 8];
        let n = s.len().min(8);
        f[..n].copy_from_slice(&s.as_bytes()[..n]);
        f
    };
    let length = |n: usize| u16::try_from(n).unwrap_or(u16::MAX).to_le_bytes();
    let plain: Vec<u8> = cert_der.iter().chain(key_der).copied().collect();
    let mut header = [0u8; HEADER_LEN];
    header[0..8].copy_from_slice(&field(not_after));
    header[8..16].copy_from_slice(&field(not_before));
    header[18] = sum8(&plain);
    header[19] = xor8(&plain);
    header[20..22].copy_from_slice(&length(cert_der.len()));
    header[22..24].copy_from_slice(&length(key_der.len()));
    let mut out = header.to_vec();
    out.extend(
        plain
            .iter()
            .enumerate()
            .map(|(i, p)| (p ^ key_byte(&header, i)).wrapping_add(index_byte(i)) ^ BODY_XOR),
    );
    out
}

impl VendorCert {
    /// The pair as TLS material: the certificate may be X.509 v1, the key must be PKCS#8 and
    /// must belong to the certificate.
    ///
    /// # Errors
    /// [`VendorCertError::NotDer`] naming the part that does not parse, and
    /// [`VendorCertError::KeyMismatch`].
    pub fn to_tls_material(&self) -> Result<TlsMaterial, VendorCertError> {
        let not_der = |part: &str| VendorCertError::NotDer(part.to_owned());
        let cert =
            X509::from_der(&self.cert_der).map_err(|_| not_der("the certificate is not X.509"))?;
        let key = PKey::private_key_from_pkcs8(&self.key_der)
            .map_err(|_| not_der("the private key is not PKCS#8"))?;
        let public = cert
            .public_key()
            .map_err(|_| not_der("the certificate's public key does not parse"))?;
        if !public.public_eq(&key) {
            return Err(VendorCertError::KeyMismatch);
        }
        let cert_pem = cert
            .to_pem()
            .map_err(|_| not_der("the certificate cannot be written as PEM"))?;
        let key_pem = key
            .private_key_to_pem_pkcs8()
            .map_err(|_| not_der("the private key cannot be written as PEM"))?;
        TlsMaterial::from_pem(&cert_pem, &key_pem)
            .map_err(|e| VendorCertError::NotDer(e.to_string()))
    }
}
