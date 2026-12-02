//! Head-unit TLS client and phone-role TLS server on OpenSSL, driven with in-memory buffers.
//!
//! Real head units run OpenSSL and offer, next to modern ECDHE suites, the plain-RSA key
//! exchange suites. Some wireless Android Auto keys (the smartBox) accept only those
//! (`AES256-GCM-SHA384`), which rustls does not implement, so the head-unit role uses
//! OpenSSL. Like a car: TLS 1.2, no SNI, peer certificate logged and accepted.

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

use openssl::pkey::PKey;
use openssl::ssl::{
    ErrorCode, Ssl, SslContext, SslMethod, SslOptions, SslSessionCacheMode, SslStream,
    SslVerifyMode, SslVersion,
};
use openssl::x509::{X509, X509NameRef};

use crate::tls::{TlsError, TlsMaterial};

/// ECDHE first (phones), then the plain-RSA suites wireless keys need; old certificates allowed.
const CIPHERS: &str = "ECDHE+AESGCM:ECDHE+CHACHA20:AES256-GCM-SHA384:AES128-GCM-SHA256:AES256-SHA256:AES128-SHA256:AES256-SHA:AES128-SHA:@SECLEVEL=0";

#[derive(Debug, Default)]
struct Mem {
    inbound: VecDeque<u8>,
    outbound: Vec<u8>,
}

impl Read for Mem {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.inbound.is_empty() {
            return Err(std::io::ErrorKind::WouldBlock.into());
        }
        let n = buf.len().min(self.inbound.len());
        for (slot, b) in buf.iter_mut().zip(self.inbound.drain(..n)) {
            *slot = b;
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

fn ossl(e: impl std::fmt::Display) -> TlsError {
    TlsError::OpenSsl(e.to_string())
}

/// `C=US, O=CarService, ...` from an X.509 name.
pub(crate) fn format_name(name: &X509NameRef) -> String {
    name.entries()
        .map(|e| {
            let key = e.object().nid().short_name().unwrap_or("?");
            let value = e.data().to_string().unwrap_or_default();
            format!("{key}={value}")
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Default cipher list of the server role: ECDHE first so modern peers get forward secrecy,
/// then the plain-RSA suites that wireless keys and some cars need; old certificates allowed.
const SERVER_CIPHERS: &str = "ECDHE-RSA-AES128-GCM-SHA256:ECDHE-RSA-AES256-GCM-SHA384:AES256-GCM-SHA384:AES128-GCM-SHA256:@SECLEVEL=0";

/// Appends `@SECLEVEL=0` to a caller-provided list so old certificates keep working.
fn with_seclevel(list: &str) -> String {
    if list.contains("@SECLEVEL") {
        list.to_string()
    } else {
        format!("{list}:@SECLEVEL=0")
    }
}

/// One OpenSSL session (client or server), driven with in-memory buffers.
pub(crate) struct OpenSslSession {
    stream: SslStream<Mem>,
    done: bool,
}

impl std::fmt::Debug for OpenSslSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenSslSession")
            .field("done", &self.done)
            .finish()
    }
}

impl OpenSslSession {
    /// Car-like client (head-unit role). `cipher_list` overrides the default offer.
    pub(crate) fn new(
        material: TlsMaterial,
        peer: Arc<Mutex<Option<String>>>,
        cipher_list: Option<&str>,
    ) -> Result<Self, TlsError> {
        Self::build(false, material, peer, cipher_list)
    }

    /// Phone-role server: requests the client certificate, logs it and never rejects it.
    /// Server cipher preference is on, so ECDHE wins whenever the client offers it.
    pub(crate) fn new_server(
        material: TlsMaterial,
        peer: Arc<Mutex<Option<String>>>,
        cipher_list: Option<&str>,
    ) -> Result<Self, TlsError> {
        Self::build(true, material, peer, cipher_list)
    }

    fn build(
        server: bool,
        material: TlsMaterial,
        peer: Arc<Mutex<Option<String>>>,
        cipher_list: Option<&str>,
    ) -> Result<Self, TlsError> {
        let method = if server {
            SslMethod::tls_server()
        } else {
            SslMethod::tls_client()
        };
        let mut ctx = SslContext::builder(method).map_err(ossl)?;
        ctx.set_min_proto_version(Some(SslVersion::TLS1_2))
            .map_err(ossl)?;
        ctx.set_max_proto_version(Some(SslVersion::TLS1_2))
            .map_err(ossl)?;
        let default = if server { SERVER_CIPHERS } else { CIPHERS };
        let list = cipher_list.map_or_else(|| default.to_string(), with_seclevel);
        ctx.set_cipher_list(&list).map_err(ossl)?;
        if server {
            ctx.set_options(SslOptions::CIPHER_SERVER_PREFERENCE | SslOptions::NO_TICKET);
            ctx.set_session_cache_mode(SslSessionCacheMode::OFF);
        }
        let mut chain = material.cert_chain.iter();
        let leaf = chain
            .next()
            .ok_or_else(|| ossl("empty certificate chain"))?;
        let leaf = X509::from_der(leaf.as_ref()).map_err(ossl)?;
        ctx.set_certificate(&leaf).map_err(ossl)?;
        for extra in chain {
            ctx.add_extra_chain_cert(X509::from_der(extra.as_ref()).map_err(ossl)?)
                .map_err(ossl)?;
        }
        let key = PKey::private_key_from_der(material.key.secret_der()).map_err(ossl)?;
        ctx.set_private_key(&key).map_err(ossl)?;
        ctx.set_verify_callback(SslVerifyMode::PEER, move |_preverified, store| {
            if store.error_depth() == 0
                && let Some(cert) = store.current_cert()
            {
                let subject = format_name(cert.subject_name());
                tracing::info!(peer = %subject, "TLS peer certificate (accepted without verification)");
                if let Ok(mut p) = peer.lock() {
                    *p = Some(subject);
                }
            }
            true
        });
        let mut ssl = Ssl::new(&ctx.build()).map_err(ossl)?;
        if server {
            ssl.set_accept_state();
        } else {
            ssl.set_connect_state();
        }
        let stream = SslStream::new(ssl, Mem::default()).map_err(ossl)?;
        Ok(OpenSslSession {
            stream,
            done: false,
        })
    }

    fn take_out(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.stream.get_mut().outbound)
    }

    pub(crate) fn handshake(&mut self, incoming: &[u8]) -> Result<Vec<u8>, TlsError> {
        self.stream
            .get_mut()
            .inbound
            .extend(incoming.iter().copied());
        if !self.done {
            match self.stream.do_handshake() {
                Ok(()) => self.done = true,
                Err(e) if matches!(e.code(), ErrorCode::WANT_READ | ErrorCode::WANT_WRITE) => {}
                Err(e) => return Err(ossl(e)),
            }
        }
        Ok(self.take_out())
    }

    /// OpenSSL's name of the negotiated cipher suite, once the handshake has chosen one.
    pub(crate) fn cipher(&self) -> Option<String> {
        self.stream
            .ssl()
            .current_cipher()
            .map(|c| c.name().to_string())
    }

    pub(crate) fn is_handshaking(&self) -> bool {
        !self.done
    }

    pub(crate) fn encrypt(&mut self, plain: &[u8]) -> Result<Vec<u8>, TlsError> {
        if !self.done {
            return Err(TlsError::NotReady);
        }
        let mut written = 0;
        while written < plain.len() {
            written += self.stream.ssl_write(&plain[written..]).map_err(ossl)?;
        }
        Ok(self.take_out())
    }

    pub(crate) fn decrypt(&mut self, record: &[u8]) -> Result<Vec<u8>, TlsError> {
        if !self.done {
            return Err(TlsError::NotReady);
        }
        self.stream.get_mut().inbound.extend(record.iter().copied());
        let mut plain = Vec::new();
        let mut buf = [0u8; 16 * 1024];
        loop {
            match self.stream.ssl_read(&mut buf) {
                Ok(0) => break,
                Ok(n) => plain.extend_from_slice(&buf[..n]),
                Err(e) if matches!(e.code(), ErrorCode::WANT_READ | ErrorCode::ZERO_RETURN) => {
                    break;
                }
                Err(e) => return Err(ossl(e)),
            }
        }
        Ok(plain)
    }
}
