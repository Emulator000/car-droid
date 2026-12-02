//! H.264 decoding behind a small trait (openh264 today; FFmpeg/VAAPI can be added later).

use openh264::formats::YUVSource;

/// One decoded picture in I420 (planar Y, U, V).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YuvFrame {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Luma plane.
    pub y: Vec<u8>,
    /// Cb plane.
    pub u: Vec<u8>,
    /// Cr plane.
    pub v: Vec<u8>,
    /// Row strides of the Y, U and V planes.
    pub strides: (usize, usize, usize),
}

/// Decoding failures.
#[derive(Debug, thiserror::Error)]
pub enum DecodeError {
    /// The decoder could not be created.
    #[error("cannot create video decoder: {0}")]
    Init(String),
    /// The bitstream could not be decoded.
    #[error("video decode error: {0}")]
    Decode(String),
}

/// A video decoder fed with Annex B access units.
pub trait VideoDecoder {
    /// Decodes one access unit (or codec configuration); returns a picture when one is ready.
    ///
    /// # Errors
    /// [`DecodeError::Decode`] for a broken bitstream.
    fn decode(&mut self, annexb: &[u8]) -> Result<Option<YuvFrame>, DecodeError>;
    /// Drops all state, for a new stream.
    fn reset(&mut self);
}

/// Software H.264 decoder (Cisco openh264, built from source).
pub struct OpenH264Decoder {
    inner: openh264::decoder::Decoder,
}

impl std::fmt::Debug for OpenH264Decoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OpenH264Decoder")
    }
}

impl OpenH264Decoder {
    /// Creates a decoder.
    ///
    /// # Errors
    /// [`DecodeError::Init`] when openh264 cannot be initialised.
    pub fn new() -> Result<Self, DecodeError> {
        let inner =
            openh264::decoder::Decoder::new().map_err(|e| DecodeError::Init(e.to_string()))?;
        Ok(Self { inner })
    }
}

impl VideoDecoder for OpenH264Decoder {
    fn decode(&mut self, annexb: &[u8]) -> Result<Option<YuvFrame>, DecodeError> {
        let mut latest = None;
        for nal in openh264::nal_units(annexb) {
            match self.inner.decode(nal) {
                Ok(Some(pic)) => {
                    let (w, h) = pic.dimensions();
                    latest = Some(YuvFrame {
                        width: w as u32,
                        height: h as u32,
                        y: pic.y().to_vec(),
                        u: pic.u().to_vec(),
                        v: pic.v().to_vec(),
                        strides: pic.strides(),
                    });
                }
                Ok(None) => {}
                Err(e) => return Err(DecodeError::Decode(e.to_string())),
            }
        }
        Ok(latest)
    }

    fn reset(&mut self) {
        if let Ok(fresh) = openh264::decoder::Decoder::new() {
            self.inner = fresh;
        }
    }
}
