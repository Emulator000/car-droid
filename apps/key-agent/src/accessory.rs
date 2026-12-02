//! The car link on a key: the kernel's USB accessory device (`/dev/usb_accessory`).
//!
//! The accessory function has no `poll`, so the device cannot join the async runtime. One OS
//! thread reads it (blocking, [`READ_CHUNK`] at a time, as the vendor service does) and one
//! writes it; they meet the agent through an in-memory duplex stream. The device admits a
//! single opener, so a new session must not open it while the previous session's threads
//! still hold it: [`spawn`] hands back a thread handle that finishes only once both threads
//! have let go, and [`Accessory::open`] waits on it.

use std::fs::{File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::path::PathBuf;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use cardroid_keyagent::BoxIo;
use cardroid_protocol::frame::FrameSplitter;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::runtime::Handle;

/// Bytes per read of the device: the accessory function's own transfer size.
pub const READ_CHUNK: usize = 16384;
/// Capacity of the in-memory stream between the device threads and the agent.
const BRIDGE: usize = 256 * 1024;
/// Bytes taken from the agent at a time (written to the device frame by frame).
const WRITE_CHUNK: usize = 64 * 1024;
/// How often [`Accessory::open`] looks whether the previous session let go.
const POLL: Duration = Duration::from_millis(20);

/// Runs the device behind a reader and a writer thread. Returns the agent's end of the
/// stream, and the reader thread's handle, which finishes once both threads have closed
/// their descriptors of the device.
///
/// The reader stops when the device reports an end or an error (the car went away) and then
/// ends the agent's stream; the writer stops when the agent drops its end or a write fails.
/// A reader blocked in `read` notices that the agent is gone with the next thing the device
/// delivers, or when the device reports an error (the gadget was unbound).
///
/// # Errors
/// Duplicating the descriptor or starting a thread failed.
pub fn spawn(file: File, handle: Handle) -> io::Result<(BoxIo, JoinHandle<()>)> {
    let mut device_out = file.try_clone()?;
    let mut device_in = file;
    let (agent_end, bridge) = tokio::io::duplex(BRIDGE);
    let (mut from_agent, mut to_agent) = tokio::io::split(bridge);

    let write_handle = handle.clone();
    let writer = std::thread::Builder::new()
        .name("accessory-write".into())
        .spawn(move || {
            let mut buf = vec![0u8; WRITE_CHUNK];
            // One Android Auto frame per write, as a phone writes over a cable (one frame per
            // USB transfer): the accessory function makes each write one USB transfer, and some
            // head units read one frame per transfer. Writing whatever was waiting glues frames
            // together and cuts them across transfers, and such a head unit then drops Android
            // Auto.
            let mut frames = FrameSplitter::default();
            'stream: loop {
                let n = match write_handle.block_on(from_agent.read(&mut buf)) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                for frame in frames.push(&buf[..n]) {
                    if let Err(e) = device_out.write_all(&frame) {
                        tracing::debug!(error = %e, "accessory write ended");
                        break 'stream;
                    }
                }
            }
        })?;

    let reader = std::thread::Builder::new()
        .name("accessory-read".into())
        .spawn(move || {
            let mut buf = vec![0u8; READ_CHUNK];
            loop {
                let n = match device_in.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => n,
                    Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                    Err(e) => {
                        tracing::debug!(error = %e, "accessory read ended");
                        break;
                    }
                };
                if handle.block_on(to_agent.write_all(&buf[..n])).is_err() {
                    break;
                }
            }
            drop(device_in);
            let _ = handle.block_on(to_agent.shutdown());
            drop(to_agent);
            // The writer keeps its descriptor until the agent lets go of the stream; the
            // device is free only when both are closed.
            let _ = writer.join();
        })?;

    Ok((Box::new(agent_end), reader))
}

/// Opens the accessory device for one session at a time.
pub struct Accessory {
    open: Box<dyn FnMut() -> io::Result<File> + Send>,
    held: Option<JoinHandle<()>>,
}

impl Accessory {
    /// The device at `path`, opened read-write and blocking, as the vendor service opens it.
    pub fn new(path: PathBuf) -> Self {
        Self::with_opener(Box::new(move || {
            OpenOptions::new().read(true).write(true).open(&path)
        }))
    }

    /// A device produced by `open` (tests hand in socket pairs).
    pub fn with_opener(open: Box<dyn FnMut() -> io::Result<File> + Send>) -> Self {
        Accessory { open, held: None }
    }

    /// Opens the device for a new session, waiting up to `wait` for the previous session to
    /// let go of it. Must run inside a tokio runtime.
    ///
    /// The open itself runs inline: the accessory device opens at once, and the opener stays
    /// with `self` across calls.
    ///
    /// # Errors
    /// `ResourceBusy` when the previous session still holds the device after `wait`; the
    /// opener's error; or a failure to start the device threads.
    pub async fn open(&mut self, wait: Duration) -> io::Result<BoxIo> {
        if let Some(held) = &self.held {
            let deadline = Instant::now() + wait;
            while !held.is_finished() {
                if Instant::now() >= deadline {
                    return Err(io::Error::new(
                        ErrorKind::ResourceBusy,
                        "the accessory device is still held by the previous session",
                    ));
                }
                tokio::time::sleep(POLL).await;
            }
        }
        if let Some(held) = self.held.take() {
            let _ = held.join();
        }
        let file = (self.open)()?;
        let (io, held) = spawn(file, Handle::current())?;
        self.held = Some(held);
        Ok(io)
    }
}
