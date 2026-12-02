//! Message envelope (`[id u16 BE][body]`) and the few bodies with a fixed binary layout.

use crate::frame::FrameFlags;
use crate::ids::MEDIA_DATA;

/// One plaintext message on a channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// Channel id.
    pub channel: u8,
    /// Control-type message on a service channel (`CONTROL` frame flag).
    pub control: bool,
    /// Sent encrypted (after the TLS handshake).
    pub encrypted: bool,
    /// Message id.
    pub id: u16,
    /// Message body (protobuf or fixed layout), without the id.
    pub body: Vec<u8>,
}

/// Errors decoding a message.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MessageError {
    /// The payload is shorter than its fixed layout requires.
    #[error("payload too short: need {needed} bytes, got {got}")]
    TooShort {
        /// Bytes required.
        needed: usize,
        /// Bytes available.
        got: usize,
    },
    /// The protobuf body did not decode.
    #[error("protobuf decode error: {0}")]
    Decode(#[from] prost::DecodeError),
}

fn need(bytes: &[u8], needed: usize) -> Result<(), MessageError> {
    if bytes.len() < needed {
        Err(MessageError::TooShort {
            needed,
            got: bytes.len(),
        })
    } else {
        Ok(())
    }
}

impl Message {
    /// An encrypted, non-control message with a raw body.
    pub fn raw(channel: u8, id: u16, body: Vec<u8>) -> Message {
        Message {
            channel,
            control: false,
            encrypted: true,
            id,
            body,
        }
    }

    /// An encrypted, non-control message with a protobuf body.
    pub fn proto<M: prost::Message>(channel: u8, id: u16, msg: &M) -> Message {
        Message::raw(channel, id, msg.encode_to_vec())
    }

    /// Marks the message as a control-type message (sets the `CONTROL` frame flag).
    #[must_use]
    pub fn control(mut self) -> Self {
        self.control = true;
        self
    }

    /// Marks the message as sent in the clear.
    #[must_use]
    pub fn plain(mut self) -> Self {
        self.encrypted = false;
        self
    }

    /// Frame flags this message travels with (without `FIRST`/`LAST`).
    pub fn frame_flags(&self) -> FrameFlags {
        let mut f = FrameFlags::empty();
        f.set(FrameFlags::CONTROL, self.control);
        f.set(FrameFlags::ENCRYPTED, self.encrypted);
        f
    }

    /// `[id u16 BE][body]`.
    pub fn to_payload(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(2 + self.body.len());
        out.extend_from_slice(&self.id.to_be_bytes());
        out.extend_from_slice(&self.body);
        out
    }

    /// Parses a reassembled plaintext payload.
    ///
    /// # Errors
    /// [`MessageError::TooShort`] when the payload has no room for the id.
    pub fn from_payload(
        channel: u8,
        flags: FrameFlags,
        payload: &[u8],
    ) -> Result<Message, MessageError> {
        need(payload, 2)?;
        Ok(Message {
            channel,
            control: flags.contains(FrameFlags::CONTROL),
            encrypted: flags.contains(FrameFlags::ENCRYPTED),
            id: u16::from_be_bytes([payload[0], payload[1]]),
            body: payload[2..].to_vec(),
        })
    }

    /// Decodes the body as protobuf message `M`.
    ///
    /// # Errors
    /// [`MessageError::Decode`] when the body is not a valid `M`.
    pub fn decode<M: prost::Message + Default>(&self) -> Result<M, MessageError> {
        Ok(M::decode(self.body.as_slice())?)
    }
}

/// `VERSION_REQUEST` body: `[major u16 BE][minor u16 BE]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VersionRequest {
    /// Major protocol version.
    pub major: u16,
    /// Minor protocol version.
    pub minor: u16,
}

impl VersionRequest {
    /// Encodes the body.
    pub fn encode(&self) -> Vec<u8> {
        [self.major.to_be_bytes(), self.minor.to_be_bytes()].concat()
    }

    /// Decodes the body.
    ///
    /// # Errors
    /// [`MessageError::TooShort`] for fewer than 4 bytes.
    pub fn decode(body: &[u8]) -> Result<Self, MessageError> {
        need(body, 4)?;
        Ok(Self {
            major: u16::from_be_bytes([body[0], body[1]]),
            minor: u16::from_be_bytes([body[2], body[3]]),
        })
    }
}

/// `VERSION_RESPONSE` body: `[major u16 BE][minor u16 BE][status u16 BE]`; status 0 = ok.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VersionResponse {
    /// Major protocol version.
    pub major: u16,
    /// Minor protocol version.
    pub minor: u16,
    /// 0 when the versions are compatible, `0xFFFF` on mismatch.
    pub status: u16,
}

impl VersionResponse {
    /// Encodes the body.
    pub fn encode(&self) -> Vec<u8> {
        [
            self.major.to_be_bytes(),
            self.minor.to_be_bytes(),
            self.status.to_be_bytes(),
        ]
        .concat()
    }

    /// Decodes the body.
    ///
    /// # Errors
    /// [`MessageError::TooShort`] for fewer than 6 bytes.
    pub fn decode(body: &[u8]) -> Result<Self, MessageError> {
        need(body, 6)?;
        Ok(Self {
            major: u16::from_be_bytes([body[0], body[1]]),
            minor: u16::from_be_bytes([body[2], body[3]]),
            status: u16::from_be_bytes([body[4], body[5]]),
        })
    }
}

/// Media payload: `MEDIA_DATA` carries `[timestamp_us u64 BE][data]`; any other id
/// (`MEDIA_CODEC_CONFIG`) carries data only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaPayload {
    /// Presentation timestamp in microseconds (`MEDIA_DATA` only).
    pub timestamp_us: Option<u64>,
    /// Encoded media (H.264 access unit, PCM, ...).
    pub data: Vec<u8>,
}

impl MediaPayload {
    /// Parses a media message body for message `id`.
    ///
    /// # Errors
    /// [`MessageError::TooShort`] when a `MEDIA_DATA` body has no timestamp.
    pub fn parse(id: u16, body: &[u8]) -> Result<Self, MessageError> {
        if id == MEDIA_DATA {
            need(body, 8)?;
            let ts = u64::from_be_bytes(body[..8].try_into().expect("8 bytes"));
            Ok(Self {
                timestamp_us: Some(ts),
                data: body[8..].to_vec(),
            })
        } else {
            Ok(Self {
                timestamp_us: None,
                data: body.to_vec(),
            })
        }
    }

    /// Encodes a `MEDIA_DATA` body.
    pub fn encode_data(timestamp_us: u64, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + data.len());
        out.extend_from_slice(&timestamp_us.to_be_bytes());
        out.extend_from_slice(data);
        out
    }
}
