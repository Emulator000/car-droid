//! The side channel over TCP: the companion's client and the key's per-connection handshake.
//!
//! Handshake: the companion sends `Hello` with its protocol version; the key answers with a
//! `Challenge` holding a fresh nonce; the companion proves it holds the pairing token with
//! `Auth` (HMAC-SHA256 of the nonce); the key answers `Welcome` with the stream it wants, as
//! soon as the car's video is known. A wrong version or token gets `Reject` and the key
//! closes the connection. An authenticated client replaces the key's current one; the
//! keep-alive rule is in [`crate::side`].

use std::io;
use std::net::SocketAddr;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::time::MissedTickBehavior;

use crate::side::{
    KEEPALIVE_EVERY, SIDE_VERSION, SideDecoder, SideError, SideMsg, StreamOffer, auth_mac, encode,
    new_nonce, verify_mac,
};

/// Why a side-channel connection failed.
#[derive(Debug, thiserror::Error)]
pub enum SideNetError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("side-channel protocol error: {0}")]
    Protocol(#[from] SideError),
    /// The key refused the connection.
    #[error("the key rejected the connection: {0}")]
    Rejected(String),
    #[error("the key closed the side channel")]
    Closed,
    #[error("unexpected message during the handshake: {0:?}")]
    Unexpected(SideMsg),
}

/// The companion's end of the side channel.
#[derive(Debug)]
pub struct SideClient {
    stream: TcpStream,
    decoder: SideDecoder,
    buf: Vec<u8>,
}

impl SideClient {
    /// Connects to the key at `addr` and authenticates with `token`. Returns once the key
    /// welcomes the client (which waits for the car's video to be known), with the stream
    /// the key asks for. While it waits it pings the key, as the keep-alive asks; from then
    /// on the caller must send something at least every [`KEEPALIVE_EVERY`]. There is no
    /// timeout here: wrap the call if the caller needs one.
    ///
    /// # Errors
    /// [`SideNetError::Rejected`] for a wrong token or version, otherwise an I/O or protocol
    /// error.
    pub async fn connect(
        addr: SocketAddr,
        token: &[u8],
        client: &str,
    ) -> Result<(SideClient, StreamOffer), SideNetError> {
        let stream = TcpStream::connect(addr).await?;
        stream.set_nodelay(true)?;
        let mut side = SideClient {
            stream,
            decoder: SideDecoder::new(),
            buf: vec![0; 64 * 1024],
        };
        side.send(&SideMsg::Hello {
            version: SIDE_VERSION,
            client: client.to_owned(),
        })
        .await?;
        let nonce = match side.recv().await? {
            SideMsg::Challenge { nonce } => nonce,
            other => return Err(refusal(other)),
        };
        side.send(&SideMsg::Auth {
            mac: auth_mac(token, &nonce),
        })
        .await?;
        let mut keepalive = tokio::time::interval(KEEPALIVE_EVERY / 2);
        keepalive.set_missed_tick_behavior(MissedTickBehavior::Delay);
        // The first tick is immediate: `Auth` was just sent.
        keepalive.tick().await;
        let mut pings = 0u64;
        loop {
            // `recv` is cancel-safe; the ping is sent after the race, never inside it.
            tokio::select! {
                msg = side.recv() => match msg? {
                    SideMsg::Welcome { offer } => return Ok((side, offer)),
                    SideMsg::Pong(_) => {}
                    other => return Err(refusal(other)),
                },
                _ = keepalive.tick() => {
                    pings += 1;
                    side.send(&SideMsg::Ping(pings)).await?;
                }
            }
        }
    }

    /// Sends one message.
    ///
    /// # Errors
    /// An I/O error when the connection is gone.
    pub async fn send(&mut self, msg: &SideMsg) -> Result<(), SideNetError> {
        let mut bytes = Vec::new();
        encode(msg, &mut bytes);
        self.stream.write_all(&bytes).await?;
        Ok(())
    }

    /// The next message from the key. Cancel-safe: nothing is lost if the future is dropped.
    ///
    /// # Errors
    /// [`SideNetError::Closed`] once the key closed the connection, an I/O or protocol error
    /// otherwise.
    pub async fn recv(&mut self) -> Result<SideMsg, SideNetError> {
        loop {
            if let Some(msg) = self.decoder.next()? {
                return Ok(msg);
            }
            let n = self.stream.read(&mut self.buf).await?;
            if n == 0 {
                return Err(SideNetError::Closed);
            }
            self.decoder.push(&self.buf[..n]);
        }
    }
}

impl SideClient {
    /// Splits the connection so one task can send while another receives (a companion that
    /// streams video on a timer and listens for touches at the same time).
    ///
    /// Bytes the handshake already buffered stay with the reader.
    pub fn into_split(self) -> (SideReader, SideWriter) {
        let (read, write) = self.stream.into_split();
        (
            SideReader {
                stream: read,
                decoder: self.decoder,
                buf: self.buf,
            },
            SideWriter { stream: write },
        )
    }
}

/// The receiving half of a split [`SideClient`].
#[derive(Debug)]
pub struct SideReader {
    stream: OwnedReadHalf,
    decoder: SideDecoder,
    buf: Vec<u8>,
}

impl SideReader {
    /// The next message from the key. Cancel-safe: nothing is lost if the future is dropped,
    /// so it can race a timer in `select!`.
    ///
    /// # Errors
    /// [`SideNetError::Closed`] once the key closed the connection, an I/O or protocol error
    /// otherwise.
    pub async fn recv(&mut self) -> Result<SideMsg, SideNetError> {
        loop {
            if let Some(msg) = self.decoder.next()? {
                return Ok(msg);
            }
            let n = self.stream.read(&mut self.buf).await?;
            if n == 0 {
                return Err(SideNetError::Closed);
            }
            self.decoder.push(&self.buf[..n]);
        }
    }
}

/// The sending half of a split [`SideClient`].
#[derive(Debug)]
pub struct SideWriter {
    stream: OwnedWriteHalf,
}

impl SideWriter {
    /// Sends one message. Not cancel-safe: a dropped future can leave half a frame on the
    /// wire, so never race it in `select!`; await it to completion.
    ///
    /// # Errors
    /// An I/O error when the connection is gone.
    pub async fn send(&mut self, msg: &SideMsg) -> Result<(), SideNetError> {
        let mut bytes = Vec::new();
        encode(msg, &mut bytes);
        self.stream.write_all(&bytes).await?;
        Ok(())
    }
}

fn refusal(msg: SideMsg) -> SideNetError {
    match msg {
        SideMsg::Reject { reason } => SideNetError::Rejected(reason),
        other => SideNetError::Unexpected(other),
    }
}

/// Where a connection's handshake stands on the key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Handshake {
    AwaitHello,
    AwaitAuth { nonce: [u8; 16] },
    Done,
}

/// What the key does with a handshake message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Step {
    /// Send this and wait for the next message.
    Reply(SideMsg),
    /// The client proved it holds the token: hand it to the agent.
    Authenticated,
    /// Send this `Reject` and close the connection.
    Reject(String),
    /// Close the connection without an answer.
    Close,
}

impl Handshake {
    /// Advances the handshake with one message from the client. With `auto_pair`, a client
    /// that asks for the token after the challenge gets it (see [`SideMsg::PairRequest`]).
    pub(crate) fn on_message(&mut self, msg: SideMsg, token: &[u8], auto_pair: bool) -> Step {
        match (*self, msg) {
            (Handshake::AwaitHello, SideMsg::Hello { version, .. }) if version != SIDE_VERSION => {
                Step::Reject(format!(
                    "side-channel version {version} is not supported (the key speaks {SIDE_VERSION})"
                ))
            }
            (Handshake::AwaitHello, SideMsg::Hello { .. }) => match new_nonce() {
                Some(nonce) => {
                    *self = Handshake::AwaitAuth { nonce };
                    Step::Reply(SideMsg::Challenge { nonce })
                }
                // No random source: a predictable challenge would be replayable.
                None => Step::Close,
            },
            (Handshake::AwaitAuth { nonce }, SideMsg::Auth { mac })
                if verify_mac(token, &nonce, &mac) =>
            {
                *self = Handshake::Done;
                Step::Authenticated
            }
            (Handshake::AwaitAuth { .. }, SideMsg::Auth { .. }) => Step::Reject("bad token".into()),
            (Handshake::AwaitAuth { .. }, SideMsg::PairRequest) if auto_pair => {
                tracing::info!("side channel: a companion on the key's network asked to pair");
                Step::Reply(SideMsg::Paired {
                    token: token.to_vec(),
                })
            }
            (Handshake::AwaitAuth { .. }, SideMsg::PairRequest) => {
                Step::Reject("pairing needs the QR code from cardroid-key pairing-qr".into())
            }
            (Handshake::Done, _) => Step::Close,
            (Handshake::AwaitHello, _) => Step::Reject("expected Hello".into()),
            (Handshake::AwaitAuth { .. }, _) => Step::Reject("expected Auth".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &[u8] = b"token";

    fn hello(version: u16) -> SideMsg {
        SideMsg::Hello {
            version,
            client: "test".into(),
        }
    }

    fn challenge(h: &mut Handshake) -> [u8; 16] {
        match h.on_message(hello(SIDE_VERSION), TOKEN, false) {
            Step::Reply(SideMsg::Challenge { nonce }) => nonce,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn right_token_authenticates() {
        let mut h = Handshake::AwaitHello;
        let nonce = challenge(&mut h);
        let mac = auth_mac(TOKEN, &nonce);
        assert_eq!(
            h.on_message(SideMsg::Auth { mac }, TOKEN, false),
            Step::Authenticated
        );
        assert_eq!(h, Handshake::Done);
    }

    #[test]
    fn wrong_token_or_version_or_order_is_rejected() {
        let mut h = Handshake::AwaitHello;
        let nonce = challenge(&mut h);
        let mac = auth_mac(b"other", &nonce);
        assert_eq!(
            h.on_message(SideMsg::Auth { mac }, TOKEN, false),
            Step::Reject("bad token".into())
        );
        let mut h = Handshake::AwaitHello;
        assert!(matches!(
            h.on_message(hello(SIDE_VERSION + 1), TOKEN, false),
            Step::Reject(_)
        ));
        let mut h = Handshake::AwaitHello;
        assert!(matches!(
            h.on_message(SideMsg::Auth { mac: [0; 32] }, TOKEN, false),
            Step::Reject(_)
        ));
        let mut h = Handshake::AwaitHello;
        challenge(&mut h);
        assert!(matches!(
            h.on_message(hello(SIDE_VERSION), TOKEN, false),
            Step::Reject(_)
        ));
    }

    #[test]
    fn a_mac_for_another_nonce_is_rejected() {
        let mut h = Handshake::AwaitHello;
        let nonce = challenge(&mut h);
        let mut stale = nonce;
        stale[0] ^= 1;
        let mac = auth_mac(TOKEN, &stale);
        assert_eq!(
            h.on_message(SideMsg::Auth { mac }, TOKEN, false),
            Step::Reject("bad token".into())
        );
    }

    #[test]
    fn pair_request_gets_the_token_when_auto_pair_is_on() {
        let mut h = Handshake::AwaitHello;
        let nonce = challenge(&mut h);
        assert_eq!(
            h.on_message(SideMsg::PairRequest, TOKEN, true),
            Step::Reply(SideMsg::Paired {
                token: TOKEN.to_vec()
            })
        );
        // The companion then answers the same challenge with the token it got.
        let mac = auth_mac(TOKEN, &nonce);
        assert_eq!(
            h.on_message(SideMsg::Auth { mac }, TOKEN, true),
            Step::Authenticated
        );
    }

    #[test]
    fn pair_request_is_refused_when_auto_pair_is_off() {
        let mut h = Handshake::AwaitHello;
        challenge(&mut h);
        assert_eq!(
            h.on_message(SideMsg::PairRequest, TOKEN, false),
            Step::Reject("pairing needs the QR code from cardroid-key pairing-qr".into())
        );
        // Before the challenge it is out of order either way.
        let mut h = Handshake::AwaitHello;
        assert!(matches!(
            h.on_message(SideMsg::PairRequest, TOKEN, true),
            Step::Reject(_)
        ));
    }
}
