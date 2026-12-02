//! Video statistics over a sliding one-second window.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Numbers shown in the overlay.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct StatsSnapshot {
    /// Decoded frames per second.
    pub fps: f32,
    /// Video bitrate in kbit/s.
    pub kbps: f32,
    /// Average decode time in milliseconds.
    pub avg_decode_ms: f32,
    /// Frames since the stream started.
    pub frames_total: u64,
}

/// Sliding-window video statistics.
#[derive(Debug, Default)]
pub struct Stats {
    window: VecDeque<(Instant, usize, Duration)>,
    total: u64,
}

impl Stats {
    /// Records one decoded frame of `bytes` that took `decode_time`.
    pub fn on_frame(&mut self, bytes: usize, decode_time: Duration, now: Instant) {
        self.window.push_back((now, bytes, decode_time));
        self.total += 1;
        self.trim(now);
    }

    /// Clears everything (new stream).
    pub fn reset(&mut self) {
        *self = Stats::default();
    }

    fn trim(&mut self, now: Instant) {
        while let Some(&(t, _, _)) = self.window.front() {
            if now.duration_since(t) > Duration::from_secs(1) {
                self.window.pop_front();
            } else {
                break;
            }
        }
    }

    /// The last second as numbers.
    pub fn snapshot(&mut self, now: Instant) -> StatsSnapshot {
        self.trim(now);
        let n = self.window.len();
        let bytes: usize = self.window.iter().map(|w| w.1).sum();
        let decode: Duration = self.window.iter().map(|w| w.2).sum();
        StatsSnapshot {
            fps: n as f32,
            kbps: bytes as f32 * 8.0 / 1000.0,
            avg_decode_ms: if n == 0 {
                0.0
            } else {
                decode.as_secs_f32() * 1000.0 / n as f32
            },
            frames_total: self.total,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn stats_window() {
        let mut s = Stats::default();
        let t0 = Instant::now();
        for i in 0..30u64 {
            s.on_frame(
                10_000,
                Duration::from_millis(4),
                t0 + Duration::from_millis(i * 33),
            );
        }
        let now = t0 + Duration::from_millis(990);
        let snap = s.snapshot(now);
        assert!((snap.fps - 30.0).abs() < 0.5, "{snap:?}");
        assert!((snap.kbps - 2400.0).abs() < 1.0, "{snap:?}");
        assert!((snap.avg_decode_ms - 4.0).abs() < 0.01, "{snap:?}");
        assert_eq!(snap.frames_total, 30);
        let later = s.snapshot(t0 + Duration::from_millis(2500));
        assert_eq!(later.fps, 0.0);
        assert_eq!(later.frames_total, 30);
    }
}
