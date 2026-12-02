//! Video decoding on its own thread behind a small bounded queue.
//!
//! The backend pushes access units with a blocking send. When decoding falls behind, the
//! queue fills, the backend stops reading USB, the head unit stops acknowledging frames and
//! the phone slows down: the flow control Android Auto expects from a car. The UI only ever
//! takes the most recent decoded picture.

use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::stats::{Stats, StatsSnapshot};
use crate::video::{OpenH264Decoder, VideoDecoder, YuvFrame};

/// Work for the decoder thread.
#[derive(Debug)]
pub enum VideoJob {
    /// A new stream starts: drop decoder state and the pending picture.
    Reset,
    /// One Annex B access unit or codec configuration.
    Frame(Vec<u8>),
}

#[derive(Default)]
struct Shared {
    latest: Mutex<Option<YuvFrame>>,
    stats: Mutex<Stats>,
}

/// Handle to the decoder thread.
pub struct VideoWorker {
    tx: SyncSender<VideoJob>,
    shared: Arc<Shared>,
}

impl std::fmt::Debug for VideoWorker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("VideoWorker")
    }
}

impl VideoWorker {
    /// Starts the decoder thread with a queue of `capacity` jobs.
    pub fn spawn(capacity: usize) -> VideoWorker {
        let (tx, rx) = sync_channel(capacity.max(1));
        let shared = Arc::new(Shared::default());
        let s = shared.clone();
        std::thread::Builder::new()
            .name("cardroid-video".into())
            .spawn(move || run(rx, s))
            .expect("spawn video thread");
        VideoWorker { tx, shared }
    }

    /// A sender for the backend (blocking `send` gives backpressure).
    pub fn sender(&self) -> SyncSender<VideoJob> {
        self.tx.clone()
    }

    /// The newest decoded picture, if one arrived since the last call.
    pub fn take_latest(&self) -> Option<YuvFrame> {
        self.shared.latest.lock().ok()?.take()
    }

    /// Decoding statistics for the last second.
    pub fn stats(&self, now: Instant) -> StatsSnapshot {
        self.shared
            .stats
            .lock()
            .map(|mut s| s.snapshot(now))
            .unwrap_or_default()
    }
}

fn run(rx: Receiver<VideoJob>, shared: Arc<Shared>) {
    let mut decoder = match OpenH264Decoder::new() {
        Ok(d) => d,
        Err(e) => {
            tracing::error!(error = %e, "video decoder unavailable");
            return;
        }
    };
    while let Ok(job) = rx.recv() {
        match job {
            VideoJob::Reset => {
                decoder.reset();
                if let Ok(mut l) = shared.latest.lock() {
                    *l = None;
                }
                if let Ok(mut s) = shared.stats.lock() {
                    s.reset();
                }
            }
            VideoJob::Frame(data) => {
                let t0 = Instant::now();
                match decoder.decode(&data) {
                    Ok(Some(frame)) => {
                        if let Ok(mut s) = shared.stats.lock() {
                            s.on_frame(data.len(), t0.elapsed(), Instant::now());
                        }
                        if let Ok(mut l) = shared.latest.lock() {
                            *l = Some(frame);
                        }
                    }
                    Ok(None) => {}
                    Err(e) => tracing::warn!(error = %e, "dropping undecodable video"),
                }
            }
        }
    }
}
