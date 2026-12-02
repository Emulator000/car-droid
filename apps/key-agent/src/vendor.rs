//! Vendor mode: the agent on a key, behind the key's own Android Auto service.
//!
//! The preload shim (`contrib/key/cardroid-shim.c`) turns the vendor service's `open` of the
//! accessory device into a connection to a Unix socket. The agent answers each connection
//! with one byte: [`ACCEPT`] once it holds the car's accessory device for the session (the
//! connection then carries the vendor service's side of Android Auto, which the agent's
//! head-unit role treats as the phone), or [`REFUSE`] followed by a close, which makes the
//! shim open the real device so the key works as stock.

use std::fs::Permissions;
use std::future::Future;
use std::io::{self, ErrorKind};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::pin::pin;
use std::time::Duration;

use cardroid_keyagent::{AgentEnd, AgentEvent, AgentSetup, BoxIo, run_agent};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, UnixListener, UnixStream};
use tokio::sync::mpsc;

use crate::accessory::Accessory;

/// The agent holds the car's device for this connection.
pub const ACCEPT: u8 = b'A';
/// The agent cannot take this session: the shim opens the real device.
pub const REFUSE: u8 = b'R';
/// How long a new session waits for the previous one to release the device (the shim waits
/// 3 s for an answer).
pub const DEVICE_WAIT: Duration = Duration::from_millis(2000);
/// Pause after a failed accept, so the loop does not spin.
const ACCEPT_BACKOFF: Duration = Duration::from_millis(200);
/// Vendor connections that may queue for a live session.
const PHONE_QUEUE: usize = 2;

/// Opens the car's link for one session.
pub trait CarOpener: Send {
    /// The car's byte stream for a new session.
    fn open(&mut self) -> impl Future<Output = io::Result<BoxIo>> + Send;
}

impl CarOpener for Accessory {
    fn open(&mut self) -> impl Future<Output = io::Result<BoxIo>> + Send {
        Accessory::open(self, DEVICE_WAIT)
    }
}

/// Listens on `path` for the shim, mode 0600. A socket file left by a previous run is
/// replaced; any other file there (a regular file, a directory, a symlink, a FIFO) is left
/// alone.
///
/// Nothing here asks the file system about `path` by name: on some keys' kernels (the
/// smartBox's 4.9) every `stat` by name from a static musl 1.2 binary fails with `EINVAL`, so
/// the binary binds first and only when the address is taken looks at what holds it, by
/// opening it.
///
/// # Errors
/// `AlreadyExists` when `path` is not a socket, or the bind and permission errors.
pub fn bind(path: &Path) -> io::Result<UnixListener> {
    let listener = match UnixListener::bind(path) {
        Ok(listener) => listener,
        Err(e) if e.kind() == ErrorKind::AddrInUse => {
            if !is_socket_file(path)? {
                return Err(io::Error::new(
                    ErrorKind::AlreadyExists,
                    format!("{} exists and is not a socket", path.display()),
                ));
            }
            std::fs::remove_file(path)?;
            UnixListener::bind(path)?
        }
        Err(e) => return Err(e),
    };
    std::fs::set_permissions(path, Permissions::from_mode(0o600))?;
    Ok(listener)
}

/// Whether `path` is a Unix socket, found without `stat`: opening a socket fails with `ENXIO`,
/// a symlink is not followed (`ELOOP`), and a FIFO opens at once without blocking.
fn is_socket_file(path: &Path) -> io::Result<bool> {
    let opened = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path);
    match opened {
        Ok(_) => Ok(false),
        Err(e) if e.raw_os_error() == Some(libc::ENXIO) => Ok(true),
        Err(e) if e.raw_os_error() == Some(libc::ELOOP) => Ok(false),
        Err(e) => Err(e),
    }
}

/// Serves the vendor service's connections, one car session at a time, until the side
/// listener cannot be shared any more.
///
/// A connection with no live session opens the car and starts a session with the connection
/// as its phone; a failed open or setup refuses it. A connection during a live session joins
/// it as a new phone (the agent replaces the old one once the new one authenticates). When
/// the session ends, every vendor connection of it is closed.
///
/// # Errors
/// Cloning the side listener failed.
pub async fn serve(
    listener: UnixListener,
    car: &mut impl CarOpener,
    setup: &(dyn Fn() -> anyhow::Result<AgentSetup> + Sync),
    side: Option<&std::net::TcpListener>,
    events: mpsc::Sender<AgentEvent>,
) -> io::Result<()> {
    loop {
        let vendor = accept(&listener).await;
        let setup = match setup() {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!(error = %e, "cannot set up a session: the key runs stock");
                refuse(vendor).await;
                continue;
            }
        };
        let car_io = match car.open().await {
            Ok(io) => io,
            Err(e) => {
                tracing::warn!(error = %e, "cannot open the car's device: the key runs stock");
                refuse(vendor).await;
                continue;
            }
        };
        let Some(vendor) = accepted(vendor).await else {
            continue;
        };
        let side = match side {
            Some(s) => Some(TcpListener::from_std(s.try_clone()?)?),
            None => None,
        };
        let (phones, phones_rx) = mpsc::channel::<BoxIo>(PHONE_QUEUE);
        let _ = phones.try_send(vendor);
        tracing::info!("vendor service connected: session started");
        let mut session = pin!(run_agent(car_io, phones_rx, side, setup, events.clone()));
        let end = loop {
            tokio::select! {
                end = &mut session => break end,
                conn = accept(&listener) => {
                    if let Some(vendor) = accepted(conn).await
                        && phones.try_send(vendor).is_err()
                    {
                        tracing::warn!("vendor connection dropped: too many waiting");
                    }
                }
            }
        };
        match end {
            Ok(AgentEnd::CarByeBye) => tracing::info!("the car said bye-bye"),
            Ok(AgentEnd::CarDisconnected) => tracing::info!("the car disconnected"),
            Ok(AgentEnd::CarRestarted) => tracing::info!("the car started over"),
            Ok(AgentEnd::PhoneGone) => tracing::info!("the phone's session ended"),
            Err(e) => tracing::warn!(error = %e, "the session failed"),
        }
    }
}

async fn accept(listener: &UnixListener) -> UnixStream {
    loop {
        match listener.accept().await {
            Ok((stream, _)) => return stream,
            Err(e) => {
                tracing::warn!(error = %e, "vendor accept failed");
                tokio::time::sleep(ACCEPT_BACKOFF).await;
            }
        }
    }
}

/// Tells the shim the agent holds the device; `None` when the shim is already gone.
async fn accepted(mut vendor: UnixStream) -> Option<BoxIo> {
    match vendor.write_all(&[ACCEPT]).await {
        Ok(()) => Some(Box::new(vendor)),
        Err(e) => {
            tracing::warn!(error = %e, "the vendor service left before the session started");
            None
        }
    }
}

/// Tells the shim to open the real device, then closes.
async fn refuse(mut vendor: UnixStream) {
    let _ = vendor.write_all(&[REFUSE]).await;
}
