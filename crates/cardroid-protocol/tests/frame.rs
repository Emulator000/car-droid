use cardroid_protocol::frame::{
    Assembled, Frame, FrameDecoder, FrameError, FrameFlags, MAX_FRAGMENT, MAX_MESSAGE, Reassembler,
    fragment,
};

fn encode_all(frames: &[Frame]) -> Vec<u8> {
    let mut out = Vec::new();
    for f in frames {
        f.encode(&mut out);
    }
    out
}

fn decode_all(bytes: &[u8]) -> Vec<Frame> {
    let mut d = FrameDecoder::new();
    d.push(bytes);
    let mut frames = Vec::new();
    while let Some(f) = d.next_frame().unwrap() {
        frames.push(f);
    }
    frames
}

#[test]
fn single_frame_round_trip() {
    let frames = fragment(0, FrameFlags::empty(), &[0, 1, 0, 1, 0, 1]);
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0].flags, FrameFlags::FIRST | FrameFlags::LAST);
    let bytes = encode_all(&frames);
    assert_eq!(
        bytes,
        [0x00, 0x03, 0x00, 0x06, 0x00, 0x01, 0x00, 0x01, 0x00, 0x01]
    );
    assert_eq!(decode_all(&bytes), frames);
}

#[test]
fn fragments_large_payload() {
    let payload: Vec<u8> = (0..40_000u32).map(|i| i as u8).collect();
    let frames = fragment(2, FrameFlags::ENCRYPTED, &payload);
    assert_eq!(frames.len(), 3);
    assert_eq!(frames[0].flags, FrameFlags::ENCRYPTED | FrameFlags::FIRST);
    assert_eq!(frames[0].total_len, Some(40_000));
    assert_eq!(frames[1].flags, FrameFlags::ENCRYPTED);
    assert_eq!(frames[1].total_len, None);
    assert_eq!(frames[2].flags, FrameFlags::ENCRYPTED | FrameFlags::LAST);
    let sizes: Vec<usize> = frames.iter().map(|f| f.payload.len()).collect();
    assert_eq!(
        sizes,
        [MAX_FRAGMENT, MAX_FRAGMENT, 40_000 - 2 * MAX_FRAGMENT]
    );
    assert!(frames.iter().all(|f| f.channel == 2));
}

#[test]
fn a_large_message_is_cut_where_android_auto_cuts_it() {
    // A phone's Android Auto starts every message over the limit with 16120 bytes, so each
    // fragment with its header and TLS record stays under 16 KB on the wire (16157 bytes): a
    // 19854-byte keyframe goes as 16120 + 3734.
    assert_eq!(MAX_FRAGMENT, 16_120);
    let frames = fragment(1, FrameFlags::ENCRYPTED, &vec![0u8; 19_854]);
    let sizes: Vec<usize> = frames.iter().map(|f| f.payload.len()).collect();
    assert_eq!(sizes, [16_120, 3_734]);
    // Up to the limit a message stays whole.
    assert_eq!(
        fragment(1, FrameFlags::ENCRYPTED, &vec![0u8; 16_120]).len(),
        1
    );
    assert_eq!(
        fragment(1, FrameFlags::ENCRYPTED, &vec![0u8; 16_121]).len(),
        2
    );
}

#[test]
fn glued_frames_come_apart_whole() {
    let mut bytes = Vec::new();
    let mut wanted = Vec::new();
    for payload in [vec![1u8; 10], vec![2u8; 20_000], vec![3u8; 3]] {
        for f in fragment(1, FrameFlags::ENCRYPTED, &payload) {
            let mut one = Vec::new();
            f.encode(&mut one);
            bytes.extend_from_slice(&one);
            wanted.push(one);
        }
    }
    let mut s = cardroid_protocol::frame::FrameSplitter::default();
    // As they come from a byte stream: in two arbitrary pieces.
    let cut = 10_000;
    let mut got = s.push(&bytes[..cut]);
    assert_eq!(got.len(), 1, "only the first frame is whole so far");
    got.extend(s.push(&bytes[cut..]));
    assert_eq!(got, wanted);
    assert!(s.push(&[]).is_empty());
}

#[test]
fn decoder_accepts_byte_at_a_time() {
    let payload: Vec<u8> = (0..20_000u32).map(|i| (i * 7) as u8).collect();
    let frames = fragment(4, FrameFlags::empty(), &payload);
    let bytes = encode_all(&frames);
    let mut d = FrameDecoder::new();
    let mut got = Vec::new();
    for b in &bytes {
        d.push(std::slice::from_ref(b));
        while let Some(f) = d.next_frame().unwrap() {
            got.push(f);
        }
    }
    assert_eq!(got, frames);
}

#[test]
fn reassembles_interleaved_channels() {
    let a: Vec<u8> = (0..30_000u32).map(|i| i as u8).collect();
    let b: Vec<u8> = (0..20_000u32).map(|i| (i ^ 0x55) as u8).collect();
    let fa = fragment(3, FrameFlags::empty(), &a);
    let fb = fragment(5, FrameFlags::CONTROL, &b);
    let mut r = Reassembler::new();
    let mut out: Vec<Assembled> = Vec::new();
    let interleaved = [&fa[0], &fb[0], &fa[1], &fb[1]];
    for f in interleaved {
        if let Some(m) = r.push((*f).clone()).unwrap() {
            out.push(m);
        }
    }
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].channel, 3);
    assert_eq!(out[0].payload, a);
    assert_eq!(out[0].flags, FrameFlags::empty());
    assert_eq!(out[1].channel, 5);
    assert_eq!(out[1].payload, b);
    assert_eq!(out[1].flags, FrameFlags::CONTROL);
}

#[test]
fn zero_length_payload_frame() {
    let frames = fragment(7, FrameFlags::empty(), &[]);
    let bytes = encode_all(&frames);
    assert_eq!(bytes, [0x07, 0x03, 0x00, 0x00]);
    let decoded = decode_all(&bytes);
    assert_eq!(decoded, frames);
    let mut r = Reassembler::new();
    let m = r.push(decoded[0].clone()).unwrap().unwrap();
    assert!(m.payload.is_empty());
}

#[test]
fn continuation_without_first_is_error() {
    let mut r = Reassembler::new();
    let orphan = Frame {
        channel: 9,
        flags: FrameFlags::LAST,
        total_len: None,
        payload: vec![1, 2, 3],
    };
    assert_eq!(
        r.push(orphan),
        Err(FrameError::ContinuationWithoutFirst { channel: 9 })
    );
    let ok = fragment(9, FrameFlags::empty(), &[4, 5]);
    let m = r.push(ok[0].clone()).unwrap().unwrap();
    assert_eq!(m.payload, [4, 5]);
}

#[test]
fn oversized_total_is_error() {
    let mut r = Reassembler::new();
    let first = Frame {
        channel: 2,
        flags: FrameFlags::FIRST,
        total_len: Some(MAX_MESSAGE as u32 + 1),
        payload: vec![0; 16],
    };
    assert!(matches!(
        r.push(first),
        Err(FrameError::TooLarge { channel: 2, .. })
    ));
}
