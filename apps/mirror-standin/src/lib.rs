//! The mirror stand-in: plays the companion app's part of the key agent's side channel so
//! mirror mode can be tried on a PC, without a phone.
//!
//! It authenticates with the pairing token, asks to start mirroring, streams a synthetic
//! H.264 pattern at the size and frame rate the key offers, answers keyframe requests and
//! prints what the car sends back (touches, keys, status). Its video keeps the side channel
//! alive; before the video starts it pings the key.

use std::io;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use cardroid_fakephone::synthetic_clip;
use cardroid_keyagent::side::{ControlCode, KEEPALIVE_EVERY, SideMsg};
use cardroid_keyagent::side_net::{SideClient, SideNetError, SideReader, SideWriter};
use tokio::sync::mpsc;
use tokio::task::{JoinError, JoinHandle};
use tokio::time::{MissedTickBehavior, interval, sleep, timeout};

/// The name the stand-in gives itself in `Hello`.
const CLIENT_NAME: &str = "cardroid-mirror-standin";
/// How long the stand-in waits for the key to close after `Bye`.
const CLOSE_WAIT: Duration = Duration::from_secs(1);

/// What a stand-in run saw and sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StandinReport {
    /// `Status` messages received.
    pub statuses: usize,
    /// `Touch` messages received.
    pub touches: usize,
    /// `Key` messages received.
    pub keys: usize,
    /// Video frames sent (codec configuration messages are not counted).
    pub frames_sent: usize,
}

/// Why a stand-in run failed.
#[derive(Debug, thiserror::Error)]
pub enum StandinError {
    /// The side channel failed.
    #[error(transparent)]
    Side(#[from] SideNetError),
    /// The pattern could not be generated.
    #[error("cannot generate the test pattern: {0}")]
    Pattern(String),
    /// The task that receives from the key failed.
    #[error("the receiving task failed: {0}")]
    Reader(String),
    /// Ctrl-C could not be watched.
    #[error("cannot watch for Ctrl-C: {0}")]
    Signal(io::Error),
}

/// Why the pairing token could not be read.
#[derive(Debug, thiserror::Error)]
pub enum TokenError {
    /// The file cannot be read.
    #[error("pairing token file {path}: {source}")]
    Io {
        /// The path.
        path: String,
        /// Underlying error.
        source: io::Error,
    },
    /// The file is empty: anyone could compute the side channel's HMAC.
    #[error("pairing token file {0} is empty")]
    Empty(String),
}

/// Reads the pairing token the key agent created.
///
/// # Errors
/// [`TokenError`] when the file cannot be read or is empty.
pub fn read_token(path: &Path) -> Result<Vec<u8>, TokenError> {
    let bytes = std::fs::read(path).map_err(|source| TokenError::Io {
        path: path.display().to_string(),
        source,
    })?;
    if bytes.is_empty() {
        return Err(TokenError::Empty(path.display().to_string()));
    }
    Ok(bytes)
}

#[derive(Debug, Default)]
struct Counters {
    statuses: AtomicUsize,
    touches: AtomicUsize,
    keys: AtomicUsize,
}

/// The test pattern: a codec configuration and access units that loop.
struct Pattern {
    config: Vec<u8>,
    frames: Vec<Vec<u8>>,
}

impl Pattern {
    fn new(width: u32, height: u32, fps: u8) -> Result<Pattern, StandinError> {
        let frames = usize::from(fps.max(1)) * 2;
        let mut clip = synthetic_clip(width, height, frames);
        if clip.len() < 2 || clip[0].is_empty() {
            return Err(StandinError::Pattern(
                "the encoder produced no frames".into(),
            ));
        }
        let config = clip.remove(0);
        Ok(Pattern {
            config,
            frames: clip,
        })
    }
}

/// True when the Annex B stream holds an IDR slice (NAL unit type 5).
pub fn contains_idr(data: &[u8]) -> bool {
    let mut i = 0;
    while i + 3 < data.len() {
        if data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 1 {
            if data[i + 3] & 0x1f == 5 {
                return true;
            }
            i += 3;
        } else {
            i += 1;
        }
    }
    false
}

/// Sends the pattern, one unit per call, with timestamps that only grow.
struct Streamer {
    writer: SideWriter,
    pattern: Pattern,
    next: usize,
    frame_us: u64,
    clock_us: u64,
    frames_sent: usize,
}

impl Streamer {
    async fn config(&mut self) -> Result<(), SideNetError> {
        self.writer
            .send(&SideMsg::Video {
                timestamp_us: self.clock_us,
                keyframe: false,
                codec_config: true,
                data: self.pattern.config.clone(),
            })
            .await
    }

    async fn unit(&mut self, index: usize) -> Result<(), SideNetError> {
        let data = self.pattern.frames[index].clone();
        let msg = SideMsg::Video {
            timestamp_us: self.clock_us,
            keyframe: contains_idr(&data),
            codec_config: false,
            data,
        };
        self.writer.send(&msg).await?;
        self.frames_sent += 1;
        self.clock_us += self.frame_us;
        Ok(())
    }

    /// The next frame of the loop; the configuration goes first when the loop restarts, so
    /// each pass begins like a fresh stream.
    async fn tick(&mut self) -> Result<(), SideNetError> {
        let index = self.next;
        self.next = (self.next + 1) % self.pattern.frames.len();
        if index == 0 {
            self.config().await?;
        }
        self.unit(index).await
    }

    /// The configuration and the first frame (an IDR) again, on the key's request.
    async fn keyframe(&mut self) -> Result<(), SideNetError> {
        self.config().await?;
        self.unit(0).await?;
        self.next = 1 % self.pattern.frames.len();
        Ok(())
    }
}

fn print_received(msg: &SideMsg, counters: &Counters) {
    match msg {
        SideMsg::Touch {
            timestamp_us,
            kind,
            action_index,
            pointers,
        } => {
            counters.touches.fetch_add(1, Ordering::Relaxed);
            let points: Vec<String> = pointers
                .iter()
                .map(|p| format!("#{} ({}, {})", p.id, p.x, p.y))
                .collect();
            println!(
                "touch {kind:?} index {action_index} at {timestamp_us} us: {}",
                points.join(" ")
            );
        }
        SideMsg::Key {
            keycode,
            down,
            longpress,
        } => {
            counters.keys.fetch_add(1, Ordering::Relaxed);
            let state = if *down { "down" } else { "up" };
            let long = if *longpress { " (long press)" } else { "" };
            println!("key {keycode} {state}{long}");
        }
        SideMsg::Status {
            mode,
            mirror_allowed,
            driving,
            night,
        } => {
            counters.statuses.fetch_add(1, Ordering::Relaxed);
            println!(
                "status: mode {mode:?}, mirror allowed {mirror_allowed}, driving {driving}, night {night}"
            );
        }
        _ => {}
    }
}

/// Receives until the key closes the channel; asks the sender for a keyframe on request.
fn spawn_reader(
    mut reader: SideReader,
    counters: Arc<Counters>,
    keyframes: mpsc::UnboundedSender<()>,
) -> JoinHandle<Result<(), SideNetError>> {
    tokio::spawn(async move {
        loop {
            match reader.recv().await {
                Ok(SideMsg::Control(ControlCode::RequestKeyframe)) => {
                    println!("the key asked for a keyframe");
                    let _ = keyframes.send(());
                }
                Ok(SideMsg::Ping(_)) | Ok(SideMsg::Pong(_)) => {}
                Ok(msg) => print_received(&msg, &counters),
                Err(SideNetError::Closed) => return Ok(()),
                Err(e) => return Err(e),
            }
        }
    })
}

/// Encodes the test pattern on a blocking thread, pinging the key while it runs.
async fn pattern_with_keepalive(
    writer: &mut SideWriter,
    width: u32,
    height: u32,
    fps: u8,
) -> Result<Pattern, StandinError> {
    let encoding = tokio::task::spawn_blocking(move || Pattern::new(width, height, fps));
    tokio::pin!(encoding);
    let mut keepalive = interval(KEEPALIVE_EVERY / 2);
    keepalive.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut pings = 0u64;
    loop {
        // Only cancel-safe futures race here; the ping is sent after the race.
        tokio::select! {
            done = &mut encoding => {
                return done.map_err(|e| StandinError::Pattern(e.to_string()))?;
            }
            _ = keepalive.tick() => {
                pings += 1;
                writer.send(&SideMsg::Ping(pings)).await?;
            }
        }
    }
}

/// Waits for Ctrl-C, or forever when the run has a fixed length.
async fn until_stopped(seconds: u64) -> io::Result<()> {
    if seconds == 0 {
        tokio::signal::ctrl_c().await
    } else {
        sleep(Duration::from_secs(seconds)).await;
        Ok(())
    }
}

/// Connects to the key's side channel at `addr`, mirrors the test pattern for `seconds`
/// seconds (0 means until Ctrl-C), then sends `StopMirror` and `Bye` and closes.
///
/// There is no timeout while connecting: the key welcomes only once the car's video is known.
///
/// # Errors
/// [`StandinError`] when the key refuses the connection or the channel fails.
pub async fn run_standin(
    addr: SocketAddr,
    token: &[u8],
    seconds: u64,
) -> Result<StandinReport, StandinError> {
    let (client, offer) = SideClient::connect(addr, token, CLIENT_NAME).await?;
    println!(
        "connected: the key wants {}x{} at {} fps",
        offer.width, offer.height, offer.fps
    );
    let width = offer.width;
    let height = offer.height;
    let fps = offer.fps.max(1);

    let (reader, mut writer) = client.into_split();
    let counters = Arc::new(Counters::default());
    let (keyframes_tx, mut keyframes) = mpsc::unbounded_channel();
    let mut reader = spawn_reader(reader, Arc::clone(&counters), keyframes_tx);
    // Encoding the pattern can take seconds; the key drops a companion that stays silent,
    // so it is pinged meanwhile.
    let pattern = match pattern_with_keepalive(&mut writer, width, height, fps).await {
        Ok(pattern) => pattern,
        Err(e) => {
            reader.abort();
            return Err(e);
        }
    };
    let mut streamer = Streamer {
        writer,
        pattern,
        next: 0,
        frame_us: 1_000_000 / u64::from(fps),
        clock_us: 0,
        frames_sent: 0,
    };

    let mut result: Result<(), SideNetError> = Ok(());
    let mut failure = None;
    'run: {
        if let Err(e) = streamer
            .writer
            .send(&SideMsg::Control(ControlCode::StartMirror))
            .await
        {
            result = Err(e);
            break 'run;
        }
        let mut ticker = interval(Duration::from_micros(streamer.frame_us));
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let stop = until_stopped(seconds);
        tokio::pin!(stop);
        loop {
            // Only cancel-safe futures race here; the sends happen after the race.
            enum Event {
                Tick,
                Keyframe,
                Stop(io::Result<()>),
                ReaderEnded(Result<Result<(), SideNetError>, JoinError>),
            }
            let event = tokio::select! {
                _ = ticker.tick() => Event::Tick,
                Some(()) = keyframes.recv() => Event::Keyframe,
                done = &mut stop => Event::Stop(done),
                joined = &mut reader => Event::ReaderEnded(joined),
            };
            let sent = match event {
                Event::Tick => streamer.tick().await,
                Event::Keyframe => streamer.keyframe().await,
                Event::Stop(done) => {
                    failure = done.err();
                    break 'run;
                }
                Event::ReaderEnded(joined) => {
                    reader_outcome(joined)?;
                    println!("the key closed the side channel");
                    return Ok(report(&counters, streamer.frames_sent));
                }
            };
            if let Err(e) = sent {
                result = Err(e);
                break 'run;
            }
        }
    }

    // The way out: tell the key, then give it a moment to close.
    if result.is_ok() {
        let _ = streamer
            .writer
            .send(&SideMsg::Control(ControlCode::StopMirror))
            .await;
        let _ = streamer.writer.send(&SideMsg::Bye).await;
    }
    drop(streamer.writer);
    let closed_by_key = match timeout(CLOSE_WAIT, &mut reader).await {
        Ok(joined) => match reader_outcome(joined) {
            Ok(()) => true,
            // The stand-in said bye and the key hung up hard: not worth failing a finished run.
            Err(StandinError::Side(SideNetError::Io(_))) if result.is_ok() => true,
            Err(e) => return Err(e),
        },
        Err(_) => {
            reader.abort();
            false
        }
    };
    if let Err(e) = result {
        // A write that failed because the key had already closed is the same outcome as the
        // reader's clean close: `Ok` with the report.
        if !closed_by_key {
            return Err(StandinError::Side(e));
        }
    }
    if let Some(e) = failure {
        return Err(StandinError::Signal(e));
    }
    Ok(report(&counters, streamer.frames_sent))
}

/// What the reader task's end means: a clean close is `Ok`; a protocol or I/O error, or a
/// panic in the task, is an error. A key that closes the channel is always `Ok` with the
/// report, whichever half of the connection notices first.
fn reader_outcome(joined: Result<Result<(), SideNetError>, JoinError>) -> Result<(), StandinError> {
    match joined {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e)) => Err(StandinError::Side(e)),
        Err(e) => Err(StandinError::Reader(e.to_string())),
    }
}

fn report(counters: &Counters, frames_sent: usize) -> StandinReport {
    StandinReport {
        statuses: counters.statuses.load(Ordering::Relaxed),
        touches: counters.touches.load(Ordering::Relaxed),
        keys: counters.keys.load(Ordering::Relaxed),
        frames_sent,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idr_is_found_by_nal_type() {
        assert!(contains_idr(&[0, 0, 0, 1, 0x65, 1, 2]));
        assert!(contains_idr(&[0, 0, 0, 1, 0x67, 1, 0, 0, 1, 0x65, 9]));
        assert!(!contains_idr(&[0, 0, 0, 1, 0x41, 0xe2, 1]));
        assert!(!contains_idr(&[]));
    }

    #[test]
    fn an_empty_token_file_is_refused() {
        let dir = std::env::temp_dir().join(format!("standin-token-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("empty.token");
        std::fs::write(&path, b"").unwrap();
        assert!(matches!(read_token(&path), Err(TokenError::Empty(_))));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
