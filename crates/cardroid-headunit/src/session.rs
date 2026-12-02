//! Async driver: runs a [`Link`] and a [`HeadUnit`] over any byte stream (USB, a test duplex).

use std::time::Duration;

use cardroid_protocol::aap;
use cardroid_protocol::ids::{PING_REQUEST, PING_RESPONSE};
use cardroid_protocol::link::{Link, LinkError, LinkEvent};
use cardroid_protocol::message::Message;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, WriteHalf};
use tokio::sync::mpsc;

use crate::channels::{ChannelKind, kind_of, message_name};
use crate::events::{HuCommand, HuEvent, Output};
use crate::headunit::HeadUnit;

/// One protocol message seen by the session (for traces and captures).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireRecord {
    /// Sent by the head unit (true) or received from the phone (false).
    pub outgoing: bool,
    /// Channel id.
    pub channel: u8,
    /// Message id.
    pub id: u16,
    /// Human-readable message name.
    pub name: &'static str,
    /// Body length in bytes.
    pub len: usize,
}

/// Callback receiving every [`WireRecord`].
pub type WireTap = Box<dyn FnMut(WireRecord) + Send>;

fn record(hu: &HeadUnit, outgoing: bool, m: &cardroid_protocol::message::Message) -> WireRecord {
    let name = kind_of(hu.profile(), m.channel).map_or("UNKNOWN", |k| message_name(k, m.id));
    WireRecord {
        outgoing,
        channel: m.channel,
        id: m.id,
        name,
        len: m.body.len(),
    }
}

fn observe_handshake(tap: &mut Option<WireTap>, link: &mut Link) {
    for h in link.take_handshake_log() {
        let r = WireRecord {
            outgoing: h.outgoing,
            channel: 0,
            id: h.id,
            name: message_name(ChannelKind::Control, h.id),
            len: h.len,
        };
        observe(tap, r);
    }
}

fn observe(tap: &mut Option<WireTap>, r: WireRecord) {
    tracing::debug!(target: "cardroid::wire", dir = if r.outgoing { ">" } else { "<" }, ch = r.channel, msg = r.name, len = r.len);
    if let Some(t) = tap.as_mut() {
        t(r);
    }
}

/// Timing knobs (from the device profile).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionTiming {
    /// Wait before sending the version request.
    pub settle_before_version: Duration,
    /// Give up when no version response arrives within this time.
    pub version_timeout: Duration,
    /// Give up when authentication has not completed within this time (from the start).
    pub handshake_timeout: Duration,
    /// After asking to quit, end anyway when the phone does not answer within this time.
    pub byebye_timeout: Duration,
    /// Ping the phone this often once authenticated, as a car's head unit does, and log the
    /// answers that come late or not at all (it never ends the session over them).
    pub ping_every: Option<Duration>,
}

/// An answer to a ping later than this is logged.
const PING_LATE: Duration = Duration::from_millis(300);
/// No answer to any ping for this long is logged.
const PING_SILENT: Duration = Duration::from_secs(3);

impl Default for SessionTiming {
    fn default() -> Self {
        SessionTiming {
            settle_before_version: Duration::ZERO,
            version_timeout: Duration::from_secs(10),
            handshake_timeout: Duration::from_secs(15),
            byebye_timeout: Duration::from_secs(2),
            ping_every: None,
        }
    }
}

/// How a session ended normally.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndReason {
    /// The phone said bye-bye.
    PhoneByeBye,
    /// The device went away (EOF or a transport error).
    Disconnected,
    /// No version response in time.
    Timeout,
    /// The app asked to quit and the bye-bye completed.
    Quit,
}

/// Failures that end a session abnormally.
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    /// Protocol failure.
    #[error(transparent)]
    Link(#[from] LinkError),
    /// I/O failure outside the read/write path (reserved).
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

struct Writer<T> {
    half: WriteHalf<T>,
}

impl<T: AsyncWrite> Writer<T> {
    /// Writes and flushes; `false` when the transport is gone.
    async fn write(&mut self, bytes: &[u8]) -> bool {
        if bytes.is_empty() {
            return true;
        }
        if let Err(e) = self.half.write_all(bytes).await {
            tracing::info!(error = %e, "write failed, treating as disconnect");
            return false;
        }
        if let Err(e) = self.half.flush().await {
            tracing::info!(error = %e, "flush failed, treating as disconnect");
            return false;
        }
        true
    }
}

/// Runs one head-unit session until it ends.
///
/// Commands received before authentication are dropped (except `Quit`, which ends the
/// session right away).
///
/// # Errors
/// [`SessionError::Link`] when the phone violates the protocol.
pub async fn run_session<T: AsyncRead + AsyncWrite + Unpin + Send>(
    io: T,
    link: Link,
    headunit: HeadUnit,
    commands: mpsc::Receiver<HuCommand>,
    events: mpsc::Sender<HuEvent>,
    timing: SessionTiming,
) -> Result<EndReason, SessionError> {
    run_session_with_tap(io, link, headunit, commands, events, timing, None).await
}

/// [`run_session`] that also reports every protocol message to `tap`.
///
/// # Errors
/// [`SessionError::Link`] when the phone violates the protocol.
pub async fn run_session_with_tap<T: AsyncRead + AsyncWrite + Unpin + Send>(
    io: T,
    mut link: Link,
    mut headunit: HeadUnit,
    mut commands: mpsc::Receiver<HuCommand>,
    events: mpsc::Sender<HuEvent>,
    timing: SessionTiming,
    mut tap: Option<WireTap>,
) -> Result<EndReason, SessionError> {
    let (mut rd, wr) = tokio::io::split(io);
    let mut wr = Writer { half: wr };
    if !timing.settle_before_version.is_zero() {
        tokio::time::sleep(timing.settle_before_version).await;
    }
    let opening = link.start()?;
    observe_handshake(&mut tap, &mut link);
    if !wr.write(&opening).await {
        return Ok(EndReason::Disconnected);
    }
    let started = tokio::time::Instant::now();
    let version_deadline = started + timing.version_timeout;
    let handshake_deadline = started + timing.handshake_timeout;
    let mut byebye_deadline = started;
    let mut version_ok = false;
    let mut quitting = false;
    let mut commands_open = true;
    let mut buf = vec![0u8; 64 * 1024];
    let mut pinger = tokio::time::interval(timing.ping_every.unwrap_or(Duration::from_secs(3600)));
    pinger.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // The last answered ping (or the first ping sent), once pinging started.
    let mut last_answer: Option<tokio::time::Instant> = None;

    loop {
        tokio::select! {
            r = rd.read(&mut buf) => {
                let n = match r {
                    Ok(0) => return Ok(EndReason::Disconnected),
                    Ok(n) => n,
                    Err(e) => {
                        tracing::info!(error = %e, "read failed, treating as disconnect");
                        return Ok(EndReason::Disconnected);
                    }
                };
                let mut outputs = Vec::new();
                let received = link.receive(&buf[..n]);
                observe_handshake(&mut tap, &mut link);
                for ev in received? {
                    match ev {
                        LinkEvent::VersionAgreed { major, minor } => {
                            tracing::info!(major, minor, "protocol version agreed");
                            version_ok = true;
                        }
                        LinkEvent::Authenticated => tracing::info!("authenticated"),
                        LinkEvent::Message(m) if timing.ping_every.is_some() && m.channel == 0 && m.id == PING_RESPONSE => {
                            observe(&mut tap, record(&headunit, false, &m));
                            let now = tokio::time::Instant::now();
                            last_answer = Some(now);
                            if let Ok(resp) = m.decode::<aap::PingResponse>() {
                                let sent = Duration::from_micros(u64::try_from(resp.timestamp).unwrap_or(0));
                                let late = now.duration_since(started).saturating_sub(sent);
                                if late > PING_LATE {
                                    tracing::info!(late_ms = late.as_millis() as u64, "the phone answered a ping late");
                                }
                            }
                        }
                        LinkEvent::Message(m) => {
                            observe(&mut tap, record(&headunit, false, &m));
                            outputs.extend(headunit.on_message(m));
                        }
                    }
                }
                let mut bytes = link.take_outgoing();
                let mut ended = None;
                for out in outputs {
                    match out {
                        Output::Send(m) => {
                            observe(&mut tap, record(&headunit, true, &m));
                            bytes.extend(link.send(&m)?);
                        }
                        Output::Event(e) => {
                            if let HuEvent::SessionEnded { .. } = e {
                                ended = Some(if quitting { EndReason::Quit } else { EndReason::PhoneByeBye });
                            }
                            let _ = events.send(e).await;
                        }
                    }
                }
                if !wr.write(&bytes).await {
                    return Ok(ended.unwrap_or(EndReason::Disconnected));
                }
                if let Some(reason) = ended {
                    return Ok(reason);
                }
            }
            cmd = commands.recv(), if commands_open => {
                let Some(cmd) = cmd else {
                    commands_open = false;
                    continue;
                };
                if !link.is_authenticated() {
                    if cmd == HuCommand::Quit {
                        return Ok(EndReason::Quit);
                    }
                    continue;
                }
                if cmd == HuCommand::Quit {
                    quitting = true;
                    byebye_deadline = tokio::time::Instant::now() + timing.byebye_timeout;
                }
                let mut bytes = Vec::new();
                for out in headunit.on_command(cmd) {
                    match out {
                        Output::Send(m) => {
                            observe(&mut tap, record(&headunit, true, &m));
                            bytes.extend(link.send(&m)?);
                        }
                        Output::Event(e) => {
                            let _ = events.send(e).await;
                        }
                    }
                }
                if !wr.write(&bytes).await {
                    return Ok(EndReason::Disconnected);
                }
            }
            _ = pinger.tick(), if timing.ping_every.is_some() && link.is_authenticated() => {
                let now = tokio::time::Instant::now();
                let since = *last_answer.get_or_insert(now);
                if now.duration_since(since) > PING_SILENT {
                    tracing::warn!(silent_ms = now.duration_since(since).as_millis() as u64, "the phone has not answered a ping");
                }
                let req = aap::PingRequest {
                    timestamp: i64::try_from(now.duration_since(started).as_micros()).unwrap_or(i64::MAX),
                    bug_report: None,
                    data: None,
                };
                let m = Message::proto(0, PING_REQUEST, &req);
                observe(&mut tap, record(&headunit, true, &m));
                let bytes = link.send(&m)?;
                if !wr.write(&bytes).await {
                    return Ok(EndReason::Disconnected);
                }
            }
            () = tokio::time::sleep_until(version_deadline), if !version_ok => {
                return Ok(EndReason::Timeout);
            }
            () = tokio::time::sleep_until(handshake_deadline), if !link.is_authenticated() => {
                tracing::info!("handshake did not complete in time");
                return Ok(EndReason::Timeout);
            }
            () = tokio::time::sleep_until(byebye_deadline), if quitting => {
                tracing::info!("no bye-bye answer, ending anyway");
                return Ok(EndReason::Quit);
            }
        }
    }
}
