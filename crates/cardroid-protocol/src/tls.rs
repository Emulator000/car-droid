//! Role-agnostic, sans-IO TLS session over rustls (`ring` provider only).
//!
//! The head unit is the TLS client and presents its certificate; the phone is the TLS
//! server and requests one. Peer chains are logged, not rejected: the Google Automotive
//! Link root is an X.509 v1 certificate that stock webpki refuses. Real head-unit
//! certificates are X.509 v1 too, so certificates are never parsed with webpki here: our own
//! certificate is loaded as-is, and handshake signatures are checked against the public key
//! extracted with x509-parser (which understands v1).

use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, WebPkiSupportedAlgorithms};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};

use crate::tls_openssl::OpenSslSession;
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::sign::{CertifiedKey, SingleCertAndKey};
use rustls::{DigitallySignedStruct, DistinguishedName, SignatureScheme};

/// Which side of the TLS handshake this session plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// The car: TLS client.
    HeadUnit,
    /// The phone: TLS server.
    Phone,
}

/// Errors from the TLS layer.
#[derive(Debug, thiserror::Error)]
pub enum TlsError {
    /// A certificate or key file does not exist.
    #[error("missing TLS file: {}", .0.display())]
    MissingFile(PathBuf),
    /// A file or buffer is not valid PEM of the expected kind.
    #[error("invalid PEM{}: {reason}", .path.as_ref().map(|p| format!(" in {}", p.display())).unwrap_or_default())]
    BadPem {
        /// File the PEM came from, if any.
        path: Option<PathBuf>,
        /// What was wrong.
        reason: String,
    },
    /// rustls reported an error.
    #[error("TLS error: {0}")]
    Rustls(#[from] rustls::Error),
    /// OpenSSL reported an error.
    #[error("TLS error (OpenSSL): {0}")]
    OpenSsl(String),
    /// Application data was used before the handshake finished.
    #[error("TLS session not ready (handshake still in progress)")]
    NotReady,
}

/// A certificate chain and its private key.
#[derive(Debug)]
pub struct TlsMaterial {
    /// Certificate chain, leaf first.
    pub cert_chain: Vec<CertificateDer<'static>>,
    /// Private key of the leaf certificate.
    pub key: PrivateKeyDer<'static>,
}

impl Clone for TlsMaterial {
    fn clone(&self) -> Self {
        Self {
            cert_chain: self.cert_chain.clone(),
            key: self.key.clone_key(),
        }
    }
}

impl TlsMaterial {
    /// Parses a PEM certificate chain and a PEM private key.
    ///
    /// # Errors
    /// [`TlsError::BadPem`] when either buffer holds no usable item.
    pub fn from_pem(cert_pem: &[u8], key_pem: &[u8]) -> Result<Self, TlsError> {
        Self::parse(cert_pem, key_pem, None, None)
    }

    /// Loads `hu_cert.pem` + `hu_key.pem` (head unit) or `md_cert.pem` + `md_key.pem`
    /// (phone) from `dir` — the file names aa-proxy-rs uses.
    ///
    /// # Errors
    /// [`TlsError::MissingFile`] naming the first missing file, or [`TlsError::BadPem`].
    pub fn load_dir(dir: &Path, role: Role) -> Result<Self, TlsError> {
        let (cert_name, key_name) = match role {
            Role::HeadUnit => ("hu_cert.pem", "hu_key.pem"),
            Role::Phone => ("md_cert.pem", "md_key.pem"),
        };
        let cert_path = dir.join(cert_name);
        let key_path = dir.join(key_name);
        let read = |p: &Path| std::fs::read(p).map_err(|_| TlsError::MissingFile(p.to_path_buf()));
        let cert = read(&cert_path)?;
        let key = read(&key_path)?;
        Self::parse(&cert, &key, Some(&cert_path), Some(&key_path))
    }

    fn parse(
        cert_pem: &[u8],
        key_pem: &[u8],
        cert_path: Option<&Path>,
        key_path: Option<&Path>,
    ) -> Result<Self, TlsError> {
        let bad = |path: Option<&Path>, reason: String| TlsError::BadPem {
            path: path.map(Path::to_path_buf),
            reason,
        };
        let cert_chain = CertificateDer::pem_slice_iter(cert_pem)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| bad(cert_path, e.to_string()))?;
        if cert_chain.is_empty() {
            return Err(bad(cert_path, "no certificate found".into()));
        }
        let key =
            PrivateKeyDer::from_pem_slice(key_pem).map_err(|e| bad(key_path, e.to_string()))?;
        Ok(Self { cert_chain, key })
    }
}

fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

fn subject_of(cert: &CertificateDer<'_>) -> String {
    match x509_parser::parse_x509_certificate(cert.as_ref()) {
        Ok((_, c)) => c.subject().to_string(),
        Err(_) => format!("<unparsable certificate, {} bytes>", cert.len()),
    }
}

/// Verifies a handshake signature made with `cert`'s key, without webpki (works for v1).
fn verify_signature(
    algorithms: &WebPkiSupportedAlgorithms,
    cert: &CertificateDer<'_>,
    dss: &DigitallySignedStruct,
    message: &[u8],
) -> Result<HandshakeSignatureValid, rustls::Error> {
    let (_, parsed) = x509_parser::parse_x509_certificate(cert.as_ref())
        .map_err(|_| rustls::Error::InvalidCertificate(rustls::CertificateError::BadEncoding))?;
    let public_key = parsed.public_key().subject_public_key.data.as_ref();
    let candidates = algorithms
        .mapping
        .iter()
        .find(|(scheme, _)| *scheme == dss.scheme)
        .map(|(_, algs)| *algs)
        .ok_or_else(|| {
            rustls::Error::General(format!("unsupported signature scheme {:?}", dss.scheme))
        })?;
    if candidates.iter().any(|alg| {
        alg.verify_signature(public_key, message, dss.signature())
            .is_ok()
    }) {
        Ok(HandshakeSignatureValid::assertion())
    } else {
        Err(rustls::Error::InvalidCertificate(
            rustls::CertificateError::BadSignature,
        ))
    }
}

#[derive(Debug)]
struct LogOnlyVerifier {
    algorithms: WebPkiSupportedAlgorithms,
    peer: Arc<Mutex<Option<String>>>,
}

impl LogOnlyVerifier {
    fn record(&self, end_entity: &CertificateDer<'_>) {
        let subject = subject_of(end_entity);
        tracing::info!(peer = %subject, "TLS peer certificate (accepted without verification)");
        *self.peer.lock().expect("peer lock") = Some(subject);
    }
}

impl ServerCertVerifier for LogOnlyVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        self.record(end_entity);
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_signature(&self.algorithms, cert, dss, message)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_signature(&self.algorithms, cert, dss, message)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

impl ClientCertVerifier for LogOnlyVerifier {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _now: UnixTime,
    ) -> Result<ClientCertVerified, rustls::Error> {
        self.record(end_entity);
        Ok(ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_signature(&self.algorithms, cert, dss, message)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_signature(&self.algorithms, cert, dss, message)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

/// Options for [`TlsSession::new_openssl`].
#[derive(Debug, Clone, Default)]
pub struct OpenSslOptions {
    /// OpenSSL cipher list overriding the role's default (`@SECLEVEL=0` is appended when
    /// absent). `None` keeps the default: car-like offer for the client, ECDHE-first for the
    /// server.
    pub cipher_list: Option<String>,
}

/// One TLS session, driven with byte buffers.
///
/// [`TlsSession::new`] runs the head-unit role on OpenSSL (car-like ClientHello, including the
/// plain-RSA suites some wireless keys require) and the phone role on rustls;
/// [`TlsSession::new_openssl`] runs either role on OpenSSL.
pub struct TlsSession {
    role: Role,
    engine: Engine,
    peer: Arc<Mutex<Option<String>>>,
}

enum Engine {
    Rustls(Box<rustls::Connection>),
    OpenSsl(Box<OpenSslSession>),
}

impl std::fmt::Debug for TlsSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TlsSession")
            .field("role", &self.role)
            .field("handshaking", &self.is_handshaking())
            .finish()
    }
}

fn general(e: impl std::fmt::Display) -> TlsError {
    TlsError::Rustls(rustls::Error::General(e.to_string()))
}

fn rustls_feed(conn: &mut rustls::Connection, bytes: &[u8]) -> Result<(), TlsError> {
    let mut cursor = Cursor::new(bytes);
    while (cursor.position() as usize) < bytes.len() {
        let n = conn.read_tls(&mut cursor).map_err(general)?;
        conn.process_new_packets()?;
        if n == 0 {
            break;
        }
    }
    Ok(())
}

fn rustls_drain(conn: &mut rustls::Connection) -> Result<Vec<u8>, TlsError> {
    let mut out = Vec::new();
    while conn.wants_write() {
        conn.write_tls(&mut out).map_err(general)?;
    }
    Ok(out)
}

impl TlsSession {
    /// Creates a session for `role` presenting `material`.
    ///
    /// # Errors
    /// [`TlsError::OpenSsl`] / [`TlsError::Rustls`] when the TLS library rejects the
    /// configuration (for example an unreadable key).
    pub fn new(role: Role, material: TlsMaterial) -> Result<Self, TlsError> {
        if role == Role::HeadUnit {
            return Self::new_openssl(role, material, &OpenSslOptions::default());
        }
        let peer = Arc::new(Mutex::new(None));
        let provider = provider();
        let verifier = Arc::new(LogOnlyVerifier {
            algorithms: provider.signature_verification_algorithms,
            peer: peer.clone(),
        });
        // Load our certificate without parsing it (rustls' key/cert consistency check
        // uses webpki, which rejects X.509 v1 certificates).
        let signing_key = provider.key_provider.load_private_key(material.key)?;
        let identity = Arc::new(SingleCertAndKey::from(CertifiedKey::new(
            material.cert_chain,
            signing_key,
        )));
        let mut config = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()?
            .with_client_cert_verifier(verifier)
            .with_cert_resolver(identity);
        // No post-handshake session tickets: every handshake byte must travel
        // before AUTH_COMPLETE.
        config.send_tls13_tickets = 0;
        let engine = Engine::Rustls(Box::new(rustls::Connection::Server(
            rustls::ServerConnection::new(Arc::new(config))?,
        )));
        Ok(Self { role, engine, peer })
    }

    /// Creates a session on OpenSSL for either role (`Role::Phone` is the TLS server).
    ///
    /// The server is TLS 1.2 only, prefers ECDHE suites, still accepts plain-RSA key
    /// exchange (`AES256-GCM-SHA384`), requests the client certificate and records its
    /// subject without ever rejecting it (X.509 v1 included), and issues no session tickets.
    ///
    /// # Errors
    /// [`TlsError::OpenSsl`] when the configuration is rejected (bad key, bad cipher list).
    pub fn new_openssl(
        role: Role,
        material: TlsMaterial,
        opts: &OpenSslOptions,
    ) -> Result<Self, TlsError> {
        let peer = Arc::new(Mutex::new(None));
        let list = opts.cipher_list.as_deref();
        let session = match role {
            Role::HeadUnit => OpenSslSession::new(material, peer.clone(), list)?,
            Role::Phone => OpenSslSession::new_server(material, peer.clone(), list)?,
        };
        Ok(Self {
            role,
            engine: Engine::OpenSsl(Box::new(session)),
            peer,
        })
    }

    /// Negotiated cipher suite. OpenSSL sessions return OpenSSL's standard name (for example
    /// `AES256-GCM-SHA384`, `ECDHE-RSA-AES128-GCM-SHA256`); the rustls engine returns rustls'
    /// suite name (for example `TLS13_AES_256_GCM_SHA384`). `None` before the handshake has
    /// chosen one.
    pub fn cipher(&self) -> Option<String> {
        match &self.engine {
            Engine::Rustls(c) => c
                .negotiated_cipher_suite()
                .map(|s| format!("{:?}", s.suite())),
            Engine::OpenSsl(c) => c.cipher(),
        }
    }

    /// The role of this session.
    pub fn role(&self) -> Role {
        self.role
    }

    /// Starts the handshake: the ClientHello for the head unit, nothing for the phone.
    ///
    /// # Errors
    /// A TLS error if the first flight cannot be produced.
    pub fn start(&mut self) -> Result<Vec<u8>, TlsError> {
        match &mut self.engine {
            Engine::Rustls(c) => rustls_drain(c),
            Engine::OpenSsl(c) => c.handshake(&[]),
        }
    }

    /// Feeds handshake bytes from the peer and returns the bytes to send back (may be empty).
    ///
    /// # Errors
    /// A TLS error when the peer's handshake is invalid.
    pub fn handshake(&mut self, incoming: &[u8]) -> Result<Vec<u8>, TlsError> {
        match &mut self.engine {
            Engine::Rustls(c) => {
                rustls_feed(c, incoming)?;
                rustls_drain(c)
            }
            Engine::OpenSsl(c) => c.handshake(incoming),
        }
    }

    /// True until the handshake has completed.
    pub fn is_handshaking(&self) -> bool {
        match &self.engine {
            Engine::Rustls(c) => c.is_handshaking(),
            Engine::OpenSsl(c) => c.is_handshaking(),
        }
    }

    /// Encrypts one chunk of application data into self-contained TLS record(s).
    ///
    /// # Errors
    /// [`TlsError::NotReady`] before the handshake completes, a TLS error otherwise.
    pub fn encrypt(&mut self, plain: &[u8]) -> Result<Vec<u8>, TlsError> {
        if self.is_handshaking() {
            return Err(TlsError::NotReady);
        }
        match &mut self.engine {
            Engine::Rustls(c) => {
                c.writer().write_all(plain).map_err(general)?;
                rustls_drain(c)
            }
            Engine::OpenSsl(c) => c.encrypt(plain),
        }
    }

    /// Decrypts TLS record(s) received in one frame.
    ///
    /// # Errors
    /// [`TlsError::NotReady`] before the handshake completes, a TLS error when the records
    /// do not authenticate.
    pub fn decrypt(&mut self, record: &[u8]) -> Result<Vec<u8>, TlsError> {
        if self.is_handshaking() {
            return Err(TlsError::NotReady);
        }
        match &mut self.engine {
            Engine::Rustls(c) => {
                rustls_feed(c, record)?;
                let mut plain = Vec::new();
                match c.reader().read_to_end(&mut plain) {
                    Ok(_) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                    Err(e) => return Err(general(e)),
                }
                Ok(plain)
            }
            Engine::OpenSsl(c) => c.decrypt(record),
        }
    }

    /// Subject of the peer's leaf certificate, once seen.
    pub fn peer_subject(&self) -> Option<String> {
        self.peer.lock().expect("peer lock").clone()
    }
}
