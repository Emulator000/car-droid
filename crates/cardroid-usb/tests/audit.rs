// SPDX-License-Identifier: GPL-3.0-or-later
//! The strict desk car: each USB transfer from the key checked as a strict radio reads it, one
//! whole Android Auto frame per transfer.

use cardroid_protocol::frame::{FrameFlags, fragment, wire_len};
use cardroid_usb::audit::TransferAudit;

/// The bytes of `payload` on the wire, split into frames as the link sends them.
fn frames(channel: u8, payload: &[u8]) -> Vec<Vec<u8>> {
    fragment(channel, FrameFlags::ENCRYPTED, payload)
        .into_iter()
        .map(|f| {
            let mut out = Vec::new();
            f.encode(&mut out);
            out
        })
        .collect()
}

#[test]
fn a_frames_length_comes_from_its_header() {
    let small = &frames(1, &[7; 10])[0];
    assert_eq!(wire_len(small), Some(4 + 10));
    let big = frames(1, &[7; 20_000]);
    // The first of several carries the total: an 8-byte header.
    assert_eq!(wire_len(&big[0]), Some(8 + 16_120));
    assert_eq!(wire_len(&big[1]), Some(4 + 20_000 - 16_120));
    assert_eq!(wire_len(&small[..3]), None);
}

#[test]
fn one_frame_per_transfer_is_clean() {
    let mut a = TransferAudit::default();
    for f in frames(1, &[1; 10])
        .into_iter()
        .chain(frames(1, &[2; 20_000]))
    {
        a.bytes(&f);
        assert_eq!(a.end(), None);
    }
    let c = a.counts();
    assert_eq!((c.transfers, c.frames, c.merged, c.split), (3, 3, 0, 0));
}

#[test]
fn several_frames_in_one_transfer_are_merged() {
    let mut a = TransferAudit::default();
    let ping = &frames(0, &[0, 0x0c, 1, 2])[0];
    let video = &frames(1, &[3; 100])[0];
    a.bytes(&[video.as_slice(), ping.as_slice()].concat());
    assert!(a.end().is_some_and(|v| v.contains("2 frames")));
    assert_eq!(a.counts().merged, 1);
}

#[test]
fn a_frame_cut_across_two_transfers_is_split() {
    let mut a = TransferAudit::default();
    let video = &frames(1, &[3; 100])[0];
    a.bytes(&video[..50]);
    assert!(a.end().is_some_and(|v| v.contains("cut")));
    a.bytes(&video[50..]);
    // The rest arrives in the next transfer: it does not start on a frame.
    assert!(a.end().is_some_and(|v| v.contains("starts inside")));
    let c = a.counts();
    assert_eq!((c.transfers, c.frames, c.split), (2, 1, 1));
}
