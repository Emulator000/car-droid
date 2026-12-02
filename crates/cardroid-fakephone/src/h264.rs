//! Synthetic H.264 video: a moving bar, encoded with openh264.

use openh264::OpenH264API;
use openh264::encoder::{Encoder, EncoderConfig, FrameRate};
use openh264::formats::YUVBuffer;

fn nal_type(nal: &[u8]) -> u8 {
    let start = if nal.starts_with(&[0, 0, 0, 1]) {
        4
    } else if nal.starts_with(&[0, 0, 1]) {
        3
    } else {
        0
    };
    nal.get(start).map_or(0, |b| b & 0x1f)
}

fn frame(width: u32, height: u32, index: usize) -> YUVBuffer {
    let (w, h) = (width as usize, height as usize);
    let mut yuv = vec![128u8; w * h * 3 / 2];
    let bar_w = (w / 10).max(1);
    let x0 = (index * bar_w / 2) % w;
    for row in yuv[..w * h].chunks_mut(w) {
        for px in row.iter_mut().skip(x0).take(bar_w) {
            *px = 235;
        }
    }
    YUVBuffer::from_vec(yuv, w, h)
}

/// Encodes `frames` frames of `width`×`height`. Item 0 is the codec configuration
/// (SPS + PPS, Annex B); items 1..=frames are access units.
///
/// # Panics
/// If openh264 cannot be initialised (test tool only).
pub fn synthetic_clip(width: u32, height: u32, frames: usize) -> Vec<Vec<u8>> {
    let config = EncoderConfig::new()
        .skip_frames(false)
        .max_frame_rate(FrameRate::from_hz(30.0));
    let mut encoder =
        Encoder::with_api_config(OpenH264API::from_source(), config).expect("openh264 encoder");
    let mut codec_config = Vec::new();
    let mut units = Vec::with_capacity(frames);
    for i in 0..frames {
        let bitstream = encoder
            .encode(&frame(width, height, i))
            .expect("encode frame")
            .to_vec();
        let mut au = Vec::new();
        for nal in openh264::nal_units(&bitstream) {
            match nal_type(nal) {
                7 | 8 if i == 0 => codec_config.extend_from_slice(nal),
                _ => au.extend_from_slice(nal),
            }
        }
        units.push(au);
    }
    let mut clip = Vec::with_capacity(frames + 1);
    clip.push(codec_config);
    clip.extend(units);
    clip
}
