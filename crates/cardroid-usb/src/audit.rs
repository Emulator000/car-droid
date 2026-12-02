// SPDX-License-Identifier: GPL-3.0-or-later
//! The strict desk car's check of the USB link: how a device's Android Auto frames are cut into
//! USB transfers (each ends with a short packet).
//!
//! A phone, the stock wireless key and other dongles write each Android Auto frame on its own,
//! so a transfer holds exactly one whole frame, and a head unit may read it that way. A device
//! that glues several frames into one transfer, or cuts one across two, works with a reader of
//! a plain byte stream (this emulator's) but not with such a head unit. The audit counts both.

/// The length on the wire of the frame whose first bytes are `bytes`, once 4 are known: a
/// header of 4 bytes (channel, flags, payload length), 8 for the first fragment of several
/// (flags `& 3 == 1`, its total after the length); as `cardroid_protocol::frame::wire_len`,
/// without the protocol crate's TLS for this crate's other users.
fn wire_len(bytes: &[u8]) -> Option<usize> {
    let header = bytes.get(..4)?;
    let payload = usize::from(u16::from_be_bytes([header[2], header[3]]));
    Some(if header[1] & 0x03 == 0x01 { 8 } else { 4 } + payload)
}

/// What the audit counted so far.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct AuditCounts {
    /// USB transfers ended.
    pub transfers: u64,
    /// Frames begun.
    pub frames: u64,
    /// Transfers holding more than one frame.
    pub merged: u64,
    /// Transfers that ended inside a frame.
    pub split: u64,
}

/// Follows a device's bytes frame by frame and checks each transfer's end.
#[derive(Debug, Default)]
pub struct TransferAudit {
    counts: AuditCounts,
    /// The current frame's first bytes while fewer than 4 are known.
    header: Vec<u8>,
    /// Bytes still to come of the current frame.
    remaining: usize,
    /// Frames begun in the current transfer.
    frames_here: u32,
    /// The current transfer began inside a frame.
    started_inside: bool,
    /// No byte of the current transfer yet.
    started: bool,
}

impl TransferAudit {
    /// Bytes of the current transfer, in order.
    pub fn bytes(&mut self, mut data: &[u8]) {
        if !self.started && !data.is_empty() {
            self.started = true;
            self.started_inside = self.remaining > 0 || !self.header.is_empty();
        }
        while !data.is_empty() {
            if self.remaining > 0 {
                let take = self.remaining.min(data.len());
                self.remaining -= take;
                data = &data[take..];
                continue;
            }
            self.header.push(data[0]);
            data = &data[1..];
            if let Some(len) = wire_len(&self.header) {
                self.counts.frames += 1;
                self.frames_here += 1;
                self.remaining = len - self.header.len();
                self.header.clear();
            }
        }
    }

    /// The current transfer ended (a short packet): what was wrong with it, if anything.
    pub fn end(&mut self) -> Option<String> {
        self.counts.transfers += 1;
        let mut problems = Vec::new();
        if self.started_inside {
            problems.push("it starts inside a frame".to_string());
        }
        if self.remaining > 0 || !self.header.is_empty() {
            self.counts.split += 1;
            problems.push(format!(
                "a frame is cut: {} more bytes of it come in the next transfer",
                self.remaining
            ));
        }
        if self.frames_here > 1 {
            self.counts.merged += 1;
            problems.push(format!("{} frames in one transfer", self.frames_here));
        }
        self.frames_here = 0;
        self.started = false;
        self.started_inside = false;
        (!problems.is_empty()).then(|| problems.join("; "))
    }

    /// The counts so far.
    pub fn counts(&self) -> AuditCounts {
        self.counts
    }
}
