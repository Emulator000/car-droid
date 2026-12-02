//! Audio out (one SDL stream per Android Auto sink) and microphone capture.

use std::collections::HashMap;

use cardroid_headunit::channels::AudioStream;
use sdl3::AudioSubsystem;
use sdl3::audio::{AudioFormat, AudioSpec, AudioStreamOwner};

/// Microphone packet size: 20 ms of 16 kHz mono S16LE (provisional).
pub const MIC_PACKET_BYTES: usize = 640;
/// Drop queued playback beyond this much audio to keep latency bounded. Must stay above what
/// the phone may send ahead (`audio_max_unacked` packets, ~430 ms by default).
const MAX_QUEUED_MS: u32 = 1000;

/// Splits captured microphone bytes into [`MIC_PACKET_BYTES`] packets, keeping the rest
/// in `buffer` for the next call.
pub fn mic_packets(buffer: &mut Vec<u8>, incoming: &[u8]) -> Vec<Vec<u8>> {
    buffer.extend_from_slice(incoming);
    let whole = buffer.len() / MIC_PACKET_BYTES * MIC_PACKET_BYTES;
    let packets = buffer[..whole]
        .chunks(MIC_PACKET_BYTES)
        .map(<[u8]>::to_vec)
        .collect();
    buffer.drain(..whole);
    packets
}

fn spec(rate: u32, channels: u8) -> AudioSpec {
    AudioSpec::new(
        Some(rate as i32),
        Some(i32::from(channels)),
        Some(AudioFormat::S16LE),
    )
}

struct Sink {
    stream: AudioStreamOwner,
    bytes_per_ms: u32,
}

/// Playback of the Android Auto audio sinks.
pub struct AudioOut {
    audio: AudioSubsystem,
    sinks: HashMap<AudioStream, Sink>,
}

impl std::fmt::Debug for AudioOut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioOut")
            .field("open", &self.sinks.len())
            .finish()
    }
}

impl AudioOut {
    /// Creates the player (no device is opened until a stream starts).
    pub fn new(audio: AudioSubsystem) -> Self {
        AudioOut {
            audio,
            sinks: HashMap::new(),
        }
    }

    /// Opens playback for `stream` (S16LE at the given rate and channel count).
    pub fn start(&mut self, stream: AudioStream, rate: u32, channels: u8) {
        self.sinks.remove(&stream);
        let device = self.audio.default_playback_device();
        match device.open_device_stream(Some(&spec(rate, channels))) {
            Ok(s) => {
                if let Err(e) = s.resume() {
                    tracing::warn!(?stream, error = %e, "cannot start audio playback");
                }
                let bytes_per_ms = rate / 1000 * u32::from(channels) * 2;
                self.sinks.insert(
                    stream,
                    Sink {
                        stream: s,
                        bytes_per_ms,
                    },
                );
            }
            Err(e) => tracing::warn!(?stream, error = %e, "cannot open audio playback"),
        }
    }

    /// Queues PCM for `stream`.
    pub fn push(&mut self, stream: AudioStream, pcm: &[u8]) {
        let Some(sink) = self.sinks.get(&stream) else {
            return;
        };
        if let Ok(queued) = sink.stream.queued_bytes()
            && queued as u32 > sink.bytes_per_ms * MAX_QUEUED_MS
        {
            let _ = sink.stream.clear();
        }
        if let Err(e) = sink.stream.put_data(pcm) {
            tracing::warn!(?stream, error = %e, "audio queue error");
        }
    }

    /// Stops playback for `stream`.
    pub fn stop(&mut self, stream: AudioStream) {
        self.sinks.remove(&stream);
    }

    /// Stops everything.
    pub fn stop_all(&mut self) {
        self.sinks.clear();
    }
}

/// Microphone capture at 16 kHz mono S16LE.
pub struct MicIn {
    stream: AudioStreamOwner,
    buffer: Vec<u8>,
}

impl std::fmt::Debug for MicIn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MicIn")
    }
}

impl MicIn {
    /// Opens the default recording device.
    ///
    /// # Errors
    /// SDL errors (no microphone, permission denied).
    pub fn open(audio: &AudioSubsystem) -> Result<Self, sdl3::Error> {
        let stream = audio
            .default_recording_device()
            .open_device_stream(Some(&spec(16_000, 1)))?;
        stream.resume()?;
        Ok(MicIn {
            stream,
            buffer: Vec::new(),
        })
    }

    /// Captured audio as ready-to-send packets.
    pub fn packets(&mut self) -> Vec<Vec<u8>> {
        let available = self.stream.available_bytes().unwrap_or(0).max(0) as usize;
        if available < 2 {
            return Vec::new();
        }
        let mut samples = vec![0i16; available / 2];
        let n = match self.stream.read_i16_samples(&mut samples) {
            Ok(n) => n,
            Err(e) => {
                tracing::warn!(error = %e, "microphone read error");
                return Vec::new();
            }
        };
        let bytes: Vec<u8> = samples[..n].iter().flat_map(|s| s.to_le_bytes()).collect();
        mic_packets(&mut self.buffer, &bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mic_packets_split_and_keep_remainder() {
        let mut buf = Vec::new();
        let packets = mic_packets(&mut buf, &[1u8; 1500]);
        assert_eq!(packets.len(), 2);
        assert!(packets.iter().all(|p| p.len() == 640));
        assert_eq!(buf.len(), 220);
        let packets = mic_packets(&mut buf, &[2u8; 420]);
        assert_eq!(packets.len(), 1);
        assert_eq!(&packets[0][..220], &[1u8; 220]);
        assert_eq!(&packets[0][220..], &[2u8; 420]);
        assert!(buf.is_empty());
    }

    #[test]
    fn mic_packets_empty_input() {
        let mut buf = Vec::new();
        assert!(mic_packets(&mut buf, &[]).is_empty());
        assert!(buf.is_empty());
    }
}
