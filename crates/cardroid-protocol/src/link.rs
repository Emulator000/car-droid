//! Link: one Android Auto connection, from the version exchange through TLS to plaintext
//! messages. Works in both roles and is relay-ready: after authentication every message,
//! known or not, is surfaced with its raw body.

use crate::aap;
use crate::frame::{FrameDecoder, FrameError, FrameFlags, Reassembler, fragment};
use crate::ids::{
    AUTH_COMPLETE, CONTROL_CHANNEL, ENCAPSULATED_SSL, VERSION_REQUEST, VERSION_RESPONSE,
};
use crate::message::{Message, MessageError, VersionRequest, VersionResponse};
use crate::tls::{TlsError, TlsSession};

/// What a link reports while receiving.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkEvent {
    /// The version exchange succeeded (the version reported by the phone side).
    VersionAgreed {
        /// Major protocol version.
        major: u16,
        /// Minor protocol version.
        minor: u16,
    },
    /// TLS finished and `AUTH_COMPLETE` was exchanged; messages are encrypted from now on.
    Authenticated,
    /// A message after authentication.
    Message(Message),
}

/// Errors that end a link.
#[derive(Debug, thiserror::Error)]
pub enum LinkError {
    /// Malformed framing.
    #[error(transparent)]
    Frame(#[from] FrameError),
    /// Malformed message.
    #[error(transparent)]
    Message(#[from] MessageError),
    /// TLS failure.
    #[error(transparent)]
    Tls(#[from] TlsError),
    /// The phone rejected our protocol version.
    #[error("protocol version rejected (status {status:#06x})")]
    VersionMismatch {
        /// Status from `VERSION_RESPONSE`.
        status: u16,
    },
    /// The peer started over: a head unit sent a fresh version request on a link that was
    /// already authenticated (its own session restarted while this one stayed up).
    #[error("the peer started a new session on a link that was already authenticated")]
    PeerRestarted,
    /// A message arrived that is not valid in the current handshake state.
    #[error("unexpected message id {id:#06x} while {state}")]
    Unexpected {
        /// Handshake state name.
        state: &'static str,
        /// Message id.
        id: u16,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    AwaitVersion,
    Handshaking,
    Authenticated,
}

impl State {
    fn name(self) -> &'static str {
        match self {
            State::AwaitVersion => "awaiting the version exchange",
            State::Handshaking => "in the TLS handshake",
            State::Authenticated => "authenticated",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    HeadUnit,
    Phone,
}

/// One handshake message (before authentication), for traces and captures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HandshakeRecord {
    /// Sent by this side (true) or received (false).
    pub outgoing: bool,
    /// Message id (on the control channel).
    pub id: u16,
    /// Body length in bytes.
    pub len: usize,
}

/// One connection, sans-IO.
#[derive(Debug)]
pub struct Link {
    side: Side,
    version: (u16, u16),
    state: State,
    tls: TlsSession,
    decoder: FrameDecoder,
    reassembler: Reassembler,
    outgoing: Vec<u8>,
    handshake_log: Vec<HandshakeRecord>,
}

impl Link {
    /// A head-unit link that will send `version` in its `VERSION_REQUEST`.
    pub fn headunit(tls: TlsSession, version: (u16, u16)) -> Link {
        Self::new(Side::HeadUnit, tls, version)
    }

    /// A phone link that answers version requests with `version`.
    pub fn phone(tls: TlsSession, version: (u16, u16)) -> Link {
        Self::new(Side::Phone, tls, version)
    }

    fn new(side: Side, tls: TlsSession, version: (u16, u16)) -> Link {
        Link {
            side,
            version,
            state: State::AwaitVersion,
            tls,
            decoder: FrameDecoder::new(),
            reassembler: Reassembler::new(),
            outgoing: Vec::new(),
            handshake_log: Vec::new(),
        }
    }

    /// Opening bytes: the version request for a head unit, nothing for a phone.
    ///
    /// # Errors
    /// Never fails today; kept fallible for symmetry with the other entry points.
    pub fn start(&mut self) -> Result<Vec<u8>, LinkError> {
        if self.side == Side::HeadUnit {
            let (major, minor) = self.version;
            let req = Message::raw(
                CONTROL_CHANNEL,
                VERSION_REQUEST,
                VersionRequest { major, minor }.encode(),
            )
            .plain();
            self.queue(&req)?;
        }
        Ok(self.take_outgoing())
    }

    /// True once `AUTH_COMPLETE` has been exchanged.
    pub fn is_authenticated(&self) -> bool {
        self.state == State::Authenticated
    }

    /// The negotiated cipher suite ([`TlsSession::cipher`]); `None` before the handshake has
    /// chosen one.
    pub fn cipher(&self) -> Option<String> {
        self.tls.cipher()
    }

    /// Feeds received bytes; returns what happened. Replies produced while handling them
    /// (version response, handshake records, `AUTH_COMPLETE`) wait in [`Link::take_outgoing`].
    ///
    /// # Errors
    /// Any [`LinkError`] ends the link.
    pub fn receive(&mut self, bytes: &[u8]) -> Result<Vec<LinkEvent>, LinkError> {
        self.decoder.push(bytes);
        let mut events = Vec::new();
        while let Some(mut frame) = self.decoder.next_frame()? {
            trace_frame("<", &frame);
            if frame.flags.contains(FrameFlags::ENCRYPTED) {
                frame.payload = self.tls.decrypt(&frame.payload)?;
            }
            if let Some(assembled) = self.reassembler.push(frame)? {
                let msg =
                    Message::from_payload(assembled.channel, assembled.flags, &assembled.payload)?;
                self.handle(msg, &mut events)?;
            }
        }
        Ok(events)
    }

    /// Encodes `msg` for the wire (fragmenting, and encrypting each fragment when needed).
    ///
    /// # Errors
    /// [`LinkError::Tls`] when an encrypted message is sent before authentication.
    pub fn send(&mut self, msg: &Message) -> Result<Vec<u8>, LinkError> {
        let mut out = Vec::new();
        self.encode_into(msg, &mut out)?;
        Ok(out)
    }

    /// Bytes produced while receiving, to be written to the peer.
    pub fn take_outgoing(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.outgoing)
    }

    /// Handshake messages sent and received since the last call (version exchange, TLS
    /// records, `AUTH_COMPLETE`). Post-authentication traffic is reported as events instead.
    pub fn take_handshake_log(&mut self) -> Vec<HandshakeRecord> {
        std::mem::take(&mut self.handshake_log)
    }

    /// Queues a handshake message (every queued message is part of the handshake).
    fn queue(&mut self, msg: &Message) -> Result<(), LinkError> {
        self.handshake_log.push(HandshakeRecord {
            outgoing: true,
            id: msg.id,
            len: msg.body.len(),
        });
        let mut out = std::mem::take(&mut self.outgoing);
        let result = self.encode_into(msg, &mut out);
        self.outgoing = out;
        result
    }

    fn encode_into(&mut self, msg: &Message, out: &mut Vec<u8>) -> Result<(), LinkError> {
        for mut frame in fragment(msg.channel, msg.frame_flags(), &msg.to_payload()) {
            if msg.encrypted {
                frame.payload = self.tls.encrypt(&frame.payload)?;
            }
            trace_frame(">", &frame);
            frame.encode(out);
        }
        Ok(())
    }

    fn send_ssl(&mut self, records: Vec<u8>) -> Result<(), LinkError> {
        if records.is_empty() {
            return Ok(());
        }
        self.queue(&Message::raw(CONTROL_CHANNEL, ENCAPSULATED_SSL, records).plain())
    }

    fn handle(&mut self, msg: Message, events: &mut Vec<LinkEvent>) -> Result<(), LinkError> {
        let unexpected = |state: State, id: u16| LinkError::Unexpected {
            state: state.name(),
            id,
        };
        if self.state != State::Authenticated {
            self.handshake_log.push(HandshakeRecord {
                outgoing: false,
                id: msg.id,
                len: msg.body.len(),
            });
        }
        match (self.side, self.state, msg.id) {
            (Side::Phone, State::Authenticated, VERSION_REQUEST)
                if !msg.encrypted && msg.channel == CONTROL_CHANNEL =>
            {
                return Err(LinkError::PeerRestarted);
            }
            (_, State::Authenticated, _) => events.push(LinkEvent::Message(msg)),

            (Side::HeadUnit, State::AwaitVersion, VERSION_RESPONSE) => {
                let resp = VersionResponse::decode(&msg.body)?;
                if resp.status != 0 {
                    return Err(LinkError::VersionMismatch {
                        status: resp.status,
                    });
                }
                events.push(LinkEvent::VersionAgreed {
                    major: resp.major,
                    minor: resp.minor,
                });
                let hello = self.tls.start()?;
                self.send_ssl(hello)?;
                self.state = State::Handshaking;
            }
            (Side::HeadUnit, State::Handshaking, ENCAPSULATED_SSL) => {
                let reply = self.tls.handshake(&msg.body)?;
                self.send_ssl(reply)?;
                if !self.tls.is_handshaking() {
                    let auth = aap::AuthResponse { status: 0 };
                    self.queue(&Message::proto(CONTROL_CHANNEL, AUTH_COMPLETE, &auth).plain())?;
                    self.state = State::Authenticated;
                    events.push(LinkEvent::Authenticated);
                }
            }

            (Side::Phone, State::AwaitVersion, VERSION_REQUEST) => {
                VersionRequest::decode(&msg.body)?;
                let (major, minor) = self.version;
                let resp = VersionResponse {
                    major,
                    minor,
                    status: 0,
                };
                self.queue(
                    &Message::raw(CONTROL_CHANNEL, VERSION_RESPONSE, resp.encode()).plain(),
                )?;
                events.push(LinkEvent::VersionAgreed { major, minor });
                self.state = State::Handshaking;
            }
            (Side::Phone, State::Handshaking, ENCAPSULATED_SSL) => {
                let reply = self.tls.handshake(&msg.body)?;
                self.send_ssl(reply)?;
            }
            (Side::Phone, State::Handshaking, AUTH_COMPLETE) if !self.tls.is_handshaking() => {
                self.state = State::Authenticated;
                events.push(LinkEvent::Authenticated);
            }

            (_, state, id) => return Err(unexpected(state, id)),
        }
        Ok(())
    }
}

/// Logs a frame of a message split in several, or a large one, as it crosses the wire (target
/// `cardroid::frames`, debug): how a peer splits large messages and how many TLS records each
/// fragment carries, to compare with what a real car accepts.
fn trace_frame(dir: &str, frame: &crate::frame::Frame) {
    let whole = frame.flags.contains(FrameFlags::FIRST) && frame.flags.contains(FrameFlags::LAST);
    if whole && frame.payload.len() < 8192 {
        return;
    }
    if !tracing::enabled!(target: "cardroid::frames", tracing::Level::DEBUG) {
        return;
    }
    let mut records = Vec::new();
    if frame.flags.contains(FrameFlags::ENCRYPTED) {
        let p = &frame.payload;
        let mut i = 0;
        while i + 5 <= p.len() {
            let len = usize::from(u16::from_be_bytes([p[i + 3], p[i + 4]]));
            records.push(len);
            i += 5 + len;
        }
    }
    tracing::debug!(
        target: "cardroid::frames",
        dir,
        ch = frame.channel,
        flags = frame.flags.bits(),
        len = frame.payload.len(),
        total = ?frame.total_len,
        tls_records = ?records,
    );
}
