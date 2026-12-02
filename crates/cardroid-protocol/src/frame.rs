//! Frame layer: the 4-byte (or 8-byte) header, fragmentation and per-channel reassembly.
//!
//! Wire format: `[channel u8][flags u8][payload_len u16 BE]`, followed by
//! `[total_len u32 BE]` only on the first fragment of a multi-fragment message
//! (`flags & 0x03 == FIRST`). `total_len` is the plaintext length of the whole message.

use std::collections::HashMap;

bitflags::bitflags! {
    /// Frame header flags.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub struct FrameFlags: u8 {
        /// First fragment of a message.
        const FIRST = 0x01;
        /// Last fragment of a message (`FIRST | LAST` = unfragmented).
        const LAST = 0x02;
        /// A control-type message travelling on a non-control channel.
        const CONTROL = 0x04;
        /// The payload is a TLS record.
        const ENCRYPTED = 0x08;
    }
}

/// Largest payload carried by one fragment: where Android Auto on a phone cuts a large message
/// (always 16120 bytes first), so that each fragment, with its header and TLS record, stays
/// under 16 KB on the wire (16157 bytes), one USB transfer that a radio reading 16 KB at a time
/// takes whole.
pub const MAX_FRAGMENT: usize = 16_120;
/// Largest reassembled message accepted from a peer.
pub const MAX_MESSAGE: usize = 16 * 1024 * 1024;

const FRAGMENT_MASK: FrameFlags = FrameFlags::FIRST.union(FrameFlags::LAST);

/// One frame as it travels on the wire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    /// Channel id.
    pub channel: u8,
    /// Header flags.
    pub flags: FrameFlags,
    /// Total plaintext length, present only on the first of several fragments.
    pub total_len: Option<u32>,
    /// Frame payload (plaintext or one TLS record).
    pub payload: Vec<u8>,
}

impl Frame {
    /// Appends the encoded frame to `out`.
    ///
    /// # Panics
    /// If the payload is longer than `u16::MAX`; [`fragment`] never produces such frames.
    pub fn encode(&self, out: &mut Vec<u8>) {
        let len = u16::try_from(self.payload.len()).expect("frame payload fits in u16");
        out.push(self.channel);
        out.push(self.flags.bits());
        out.extend_from_slice(&len.to_be_bytes());
        if let Some(total) = self.total_len {
            out.extend_from_slice(&total.to_be_bytes());
        }
        out.extend_from_slice(&self.payload);
    }

    fn is_first_of_many(flags: FrameFlags) -> bool {
        flags & FRAGMENT_MASK == FrameFlags::FIRST
    }
}

/// Errors from the frame layer.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FrameError {
    /// A middle or last fragment arrived with no first fragment before it.
    #[error("continuation fragment without a first fragment on channel {channel}")]
    ContinuationWithoutFirst {
        /// Channel id.
        channel: u8,
    },
    /// The announced or accumulated message length exceeds [`MAX_MESSAGE`].
    #[error("message on channel {channel} too large: {len} bytes")]
    TooLarge {
        /// Channel id.
        channel: u8,
        /// Offending length.
        len: usize,
    },
    /// The reassembled length differs from the announced total.
    #[error("message on channel {channel} has {got} bytes, header announced {expected}")]
    LengthMismatch {
        /// Channel id.
        channel: u8,
        /// Announced total length.
        expected: u32,
        /// Bytes actually received.
        got: usize,
    },
}

/// Incremental frame decoder: push bytes in any chunking, pull complete frames.
#[derive(Debug, Default)]
pub struct FrameDecoder {
    buf: Vec<u8>,
}

impl FrameDecoder {
    /// Creates an empty decoder.
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends received bytes.
    pub fn push(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    /// Returns the next complete frame, or `None` when more bytes are needed.
    ///
    /// # Errors
    /// Never fails today; the `Result` leaves room for header validation.
    pub fn next_frame(&mut self) -> Result<Option<Frame>, FrameError> {
        if self.buf.len() < 4 {
            return Ok(None);
        }
        let channel = self.buf[0];
        let flags = FrameFlags::from_bits_retain(self.buf[1]);
        let payload_len = usize::from(u16::from_be_bytes([self.buf[2], self.buf[3]]));
        let (header_len, total_len) = if Frame::is_first_of_many(flags) {
            if self.buf.len() < 8 {
                return Ok(None);
            }
            let total = u32::from_be_bytes([self.buf[4], self.buf[5], self.buf[6], self.buf[7]]);
            (8, Some(total))
        } else {
            (4, None)
        };
        if self.buf.len() < header_len + payload_len {
            return Ok(None);
        }
        let payload = self.buf[header_len..header_len + payload_len].to_vec();
        self.buf.drain(..header_len + payload_len);
        Ok(Some(Frame {
            channel,
            flags,
            total_len,
            payload,
        }))
    }
}

/// The length on the wire (header and payload) of the frame whose first bytes are `bytes`,
/// once its first 4 bytes are there: a first fragment of several has an 8-byte header.
pub fn wire_len(bytes: &[u8]) -> Option<usize> {
    let header = bytes.get(..4)?;
    let flags = FrameFlags::from_bits_retain(header[1]);
    let payload = usize::from(u16::from_be_bytes([header[2], header[3]]));
    Some(if Frame::is_first_of_many(flags) { 8 } else { 4 } + payload)
}

/// Cuts a byte stream of frames back into whole frames, each as its own buffer: a link's
/// output written one frame per USB transfer, as a phone writes it (a radio may read one frame
/// per transfer). Bytes of a frame not yet complete wait for the next push.
#[derive(Debug, Default)]
pub struct FrameSplitter {
    buf: Vec<u8>,
}

impl FrameSplitter {
    /// Adds `bytes`; returns the frames now complete, in order.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<Vec<u8>> {
        self.buf.extend_from_slice(bytes);
        let mut frames = Vec::new();
        let mut start = 0;
        while let Some(len) = wire_len(&self.buf[start..]) {
            if self.buf.len() - start < len {
                break;
            }
            frames.push(self.buf[start..start + len].to_vec());
            start += len;
        }
        self.buf.drain(..start);
        frames
    }
}

/// Splits a plaintext message payload into frames of at most [`MAX_FRAGMENT`] bytes.
///
/// `base` carries the `CONTROL`/`ENCRYPTED` bits; `FIRST`/`LAST` and `total_len` are set
/// here. Encryption, when needed, is applied per returned frame by the caller.
pub fn fragment(channel: u8, base: FrameFlags, payload: &[u8]) -> Vec<Frame> {
    let base = base - FRAGMENT_MASK;
    if payload.len() <= MAX_FRAGMENT {
        return vec![Frame {
            channel,
            flags: base | FRAGMENT_MASK,
            total_len: None,
            payload: payload.to_vec(),
        }];
    }
    let total = u32::try_from(payload.len()).expect("message length fits in u32");
    let chunks: Vec<&[u8]> = payload.chunks(MAX_FRAGMENT).collect();
    let last = chunks.len() - 1;
    chunks
        .into_iter()
        .enumerate()
        .map(|(i, chunk)| {
            let (flags, total_len) = match i {
                0 => (base | FrameFlags::FIRST, Some(total)),
                i if i == last => (base | FrameFlags::LAST, None),
                _ => (base, None),
            };
            Frame {
                channel,
                flags,
                total_len,
                payload: chunk.to_vec(),
            }
        })
        .collect()
}

/// A complete message payload put back together from its fragments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assembled {
    /// Channel id.
    pub channel: u8,
    /// Flags of the first fragment, with `FIRST`/`LAST` cleared.
    pub flags: FrameFlags,
    /// Plaintext message payload.
    pub payload: Vec<u8>,
}

#[derive(Debug)]
struct Partial {
    flags: FrameFlags,
    total: u32,
    data: Vec<u8>,
}

/// Per-channel reassembly. Fragments of different channels may interleave.
///
/// Push frames whose payloads are already plaintext (decrypt encrypted frames first).
#[derive(Debug, Default)]
pub struct Reassembler {
    partial: HashMap<u8, Partial>,
}

impl Reassembler {
    /// Creates an empty reassembler.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds one plaintext frame; returns a message when it is complete.
    ///
    /// # Errors
    /// [`FrameError`] for orphan continuations, oversized or inconsistent messages. The
    /// offending channel's partial state is dropped; other channels are unaffected.
    pub fn push(&mut self, frame: Frame) -> Result<Option<Assembled>, FrameError> {
        let channel = frame.channel;
        let fragment_bits = frame.flags & FRAGMENT_MASK;
        let flags = frame.flags - FRAGMENT_MASK;

        if fragment_bits == FRAGMENT_MASK {
            return Ok(Some(Assembled {
                channel,
                flags,
                payload: frame.payload,
            }));
        }

        if fragment_bits == FrameFlags::FIRST {
            let total = frame.total_len.unwrap_or(0);
            if total as usize > MAX_MESSAGE {
                self.partial.remove(&channel);
                return Err(FrameError::TooLarge {
                    channel,
                    len: total as usize,
                });
            }
            let mut data = Vec::with_capacity(total as usize);
            data.extend_from_slice(&frame.payload);
            self.partial.insert(channel, Partial { flags, total, data });
            return Ok(None);
        }

        let Some(partial) = self.partial.get_mut(&channel) else {
            return Err(FrameError::ContinuationWithoutFirst { channel });
        };
        partial.data.extend_from_slice(&frame.payload);
        if partial.data.len() > MAX_MESSAGE {
            let len = partial.data.len();
            self.partial.remove(&channel);
            return Err(FrameError::TooLarge { channel, len });
        }
        if fragment_bits != FrameFlags::LAST {
            return Ok(None);
        }
        let partial = self.partial.remove(&channel).expect("partial exists");
        if partial.data.len() != partial.total as usize {
            return Err(FrameError::LengthMismatch {
                channel,
                expected: partial.total,
                got: partial.data.len(),
            });
        }
        Ok(Some(Assembled {
            channel,
            flags: partial.flags,
            payload: partial.data,
        }))
    }
}
