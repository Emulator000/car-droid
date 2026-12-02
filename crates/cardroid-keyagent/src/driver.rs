//! Async driver: runs the [`Agent`] over real byte streams.
//!
//! One task, one `tokio::select!` loop over the car link (the agent plays the phone: TLS
//! server, protocol version 1.7), the phone connections (the agent plays the head unit: TLS
//! client, version 1.1), the side-channel connections (TCP, token challenge-response) and a
//! tick every 20 ms. The agent core decides; the driver only moves bytes, carries out the
//! agent's [`Action`]s in order and keeps the connections' lifecycles. It returns when the
//! car link ends. Nothing a phone or a side client sends can end it.
//!
//! Phones and side clients come and go over Wi-Fi, where a dropped peer rarely closes its
//! connection. So each kind has one live connection and at most one newcomer still in its
//! handshake: a newcomer replaces the live one only once it has authenticated, a newer
//! newcomer replaces an older one, and a live peer that sends nothing for its silence limit
//! ([`Timing`]) counts as gone. The agent pings the phone every second; side protocol v1 asks
//! the companion for a message at least every two seconds.
//!
//! The car's writes run on a task of their own ([`car_writer`]): a car link that drains slower
//! than the agent sends (a car USB port behind a hub, a long cable) holds back only the car's
//! bytes, while the loop keeps reading the car's acknowledgements and answering the phone and
//! the companion.

use std::io;
use std::net::SocketAddr;
use std::time::Duration;

use cardroid_protocol::link::{Link, LinkError, LinkEvent};
use cardroid_protocol::message::Message;
use cardroid_protocol::tls::{OpenSslOptions, Role, TlsMaterial, TlsSession};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadHalf, WriteHalf};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::{broadcast, mpsc};
use tokio::time::{Instant, MissedTickBehavior};

use crate::agent::{Action, Agent, AgentEvent, Peer};
use crate::car::ChannelRole;
use crate::config::AgentConfig;
use crate::keylog::{self, KeyLog};
use crate::relay::Relay;
use crate::screens::ScreenSet;
use crate::side::{ControlCode, SideDecoder, SideError, SideMsg, encode};
use crate::side_net::{Handshake, Step};
use crate::wire::{CarWire, Dir};

/// How often the agent core is ticked.
const TICK: Duration = Duration::from_millis(20);
/// The protocol version the agent reports to the car (a current phone's).
const CAR_VERSION: (u16, u16) = (1, 7);
/// The protocol version the agent asks the phone for (the emulator's head unit).
const PHONE_VERSION: (u16, u16) = (1, 1);
/// A refused side connection is drained this long before it is dropped, so the client reads
/// the `Reject` instead of a reset.
const LINGER: Duration = Duration::from_secs(2);
/// Pause after a failed accept (for example out of file descriptors) so the loop does not spin.
const ACCEPT_BACKOFF: Duration = Duration::from_millis(100);
const BUF: usize = 64 * 1024;
/// At the end of a session the car's queued bytes (the bye-bye among them) get this long to
/// leave before the agent returns.
const CAR_DRAIN: Duration = Duration::from_secs(2);

/// A byte stream the agent can run a link over (USB, TCP, a test duplex).
pub trait AsyncIo: AsyncRead + AsyncWrite + Unpin + Send {}

impl<T: AsyncRead + AsyncWrite + Unpin + Send> AsyncIo for T {}

/// A boxed [`AsyncIo`].
pub type BoxIo = Box<dyn AsyncIo>;

/// How long the driver waits on its peers. The defaults are the protocol's; tests shorten
/// them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    /// A phone must finish the version exchange and TLS within this time (as the emulator).
    pub phone_handshake: Duration,
    /// An authenticated phone that sends nothing for this long is gone. The agent pings it
    /// every second, so a live phone always has something to answer.
    pub phone_silence: Duration,
    /// A side client must authenticate within this time.
    pub side_handshake: Duration,
    /// An authenticated side client that sends nothing for this long is gone (side protocol
    /// v1 asks for a message at least every [`crate::side::KEEPALIVE_EVERY`]).
    pub side_silence: Duration,
    /// A phone or side client that takes longer to accept a write counts as gone, so a stuck
    /// peer cannot stall the car.
    pub peer_write: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Timing {
            phone_handshake: Duration::from_secs(15),
            phone_silence: Duration::from_secs(5),
            side_handshake: Duration::from_secs(5),
            side_silence: crate::side::SILENCE_LIMIT,
            peer_write: Duration::from_secs(2),
        }
    }
}

impl Timing {
    /// On a key, where the phone link is the vendor service relaying a phone over Wi-Fi. It
    /// answers the agent's pings only as fast as that relay goes, and a busy key or a Wi-Fi
    /// hiccup can hold it up for seconds; a vendor service that is really gone closes its
    /// socket instead. So the phone link may stay silent for 30 s before the agent drops it.
    pub fn behind_vendor() -> Timing {
        Timing {
            phone_silence: Duration::from_secs(30),
            ..Timing::default()
        }
    }
}

/// What the agent runs with.
pub struct AgentSetup {
    pub config: AgentConfig,
    /// Presented to the car (the phone role, TLS server). An RSA key serves every suite
    /// the server offers.
    pub car_tls: TlsMaterial,
    /// Presented to the phone (the head-unit role, TLS client).
    pub phone_tls: TlsMaterial,
    /// The side channel's pairing token; must not be empty when a side listener is given.
    pub token: Vec<u8>,
    pub screens: ScreenSet,
    /// Handshake deadlines and silence limits ([`Timing::default`] outside tests).
    pub timing: Timing,
    /// The key's log, for a companion that asks ([`crate::side::ControlCode::KeyLogOn`]).
    pub key_log: Option<KeyLog>,
}

/// How [`run_agent`] ended normally.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentEnd {
    /// The car ended the session with a bye-bye.
    CarByeBye,
    /// The car link went away (EOF or a transport error).
    CarDisconnected,
    /// The car started over in the middle of the session (a fresh version request: its head
    /// unit restarted while the link stayed up). The session ends at once so the car can
    /// reconnect cleanly.
    CarRestarted,
    /// The relayed phone's session ended (or a second phone came): the car's session was the
    /// phone's and ends with it ([`AgentConfig::relay`]).
    PhoneGone,
}

/// Why [`run_agent`] failed.
#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    /// The car link failed (TLS, framing), or a TLS material is unusable.
    #[error(transparent)]
    Link(#[from] LinkError),
    /// The setup is invalid (for example an empty pairing token).
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// Runs the agent until the car link ends.
///
/// Phones arrive through `phones`, already connected; side clients connect to `side`. Of
/// each, one is served at a time. A new connection runs its handshake beside the live one
/// and replaces it only once it has authenticated, because a peer that dropped off Wi-Fi
/// leaves a half-open connection behind and its reconnect must get through, while a stray
/// connection must not end a working session. A newer connection still in its handshake
/// replaces an older one. A live phone or side client that sends nothing for its silence
/// limit is dropped. Agent events go to `events` without ever waiting: when the consumer is
/// slow they are dropped.
///
/// # Errors
/// [`AgentError::Io`] (`InvalidInput`) for a side listener with an empty token,
/// [`AgentError::Link`] for unusable TLS material or a car that breaks the protocol.
pub async fn run_agent(
    car: BoxIo,
    mut phones: mpsc::Receiver<BoxIo>,
    side: Option<TcpListener>,
    setup: AgentSetup,
    events: mpsc::Sender<AgentEvent>,
) -> Result<AgentEnd, AgentError> {
    let AgentSetup {
        config,
        car_tls,
        phone_tls,
        token,
        screens,
        timing,
        key_log,
    } = setup;
    if side.is_some() && token.is_empty() {
        let e = io::Error::new(
            io::ErrorKind::InvalidInput,
            "the side channel needs a pairing token: anyone can compute an HMAC with an empty key",
        );
        return Err(e.into());
    }
    // Material the phone link cannot use would fail every phone: fail now instead.
    phone_tls_session(&phone_tls)?;
    let tls = TlsSession::new_openssl(Role::Phone, car_tls, &OpenSslOptions::default())
        .map_err(LinkError::from)?;
    let mut car_link = Link::phone(tls, CAR_VERSION);
    let opening = car_link.start()?;
    let (mut car_rd, car_wr) = tokio::io::split(car);
    let (car_tx, mut car_writing) = car_writer(car_wr);
    let auto_pair = config.auto_pair;
    let mut d = Driver {
        agent: if config.relay {
            Core::Relay(Box::new(Relay::new(config)))
        } else {
            Core::Agent(Box::new(Agent::new(config, screens)))
        },
        started: Instant::now(),
        car_link,
        car_tx,
        phone: None,
        pending_phone: None,
        side: None,
        pending_side: None,
        phone_tls,
        token,
        auto_pair,
        events,
        timing,
        key_log,
        key_log_rx: None,
        wire: CarWire::new(),
        phone_wire: CarWire::phone(),
    };
    if d.car_tx.send(opening).is_err() {
        return Ok(AgentEnd::CarDisconnected);
    }

    let mut tick = tokio::time::interval(TICK);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut phones_open = true;
    let mut accept_after = Instant::now();
    let mut car_buf = vec![0u8; BUF];
    let mut phone_buf = vec![0u8; BUF];
    let mut pending_phone_buf = vec![0u8; BUF];
    let mut side_buf = vec![0u8; BUF];
    let mut pending_side_buf = vec![0u8; BUF];
    let mut car_written = false;
    // The loop runs in a block of its own so that every way out, an error included, passes
    // the session-end line below while the agent still holds its connections: on a key the
    // vendor service reboots once they close, and the black box must have the reason first.
    let outcome: Result<AgentEnd, AgentError> = async {
        loop {
            let phone_deadline = d.phone.as_ref().map(|p| p.deadline);
            let pending_phone_deadline = d.pending_phone.as_ref().map(|p| p.deadline);
            let side_deadline = d.side.as_ref().map(|s| s.deadline);
            let pending_side_deadline = d.pending_side.as_ref().map(|s| s.deadline);
            let far = Instant::now() + Duration::from_secs(3600);
            let accepting = side.is_some() && Instant::now() >= accept_after;
            let end = tokio::select! {
                // The writer ends only when a write to the car failed.
                _ = &mut car_writing => {
                    car_written = true;
                    Some(AgentEnd::CarDisconnected)
                }
                r = car_rd.read(&mut car_buf) => match r {
                    Ok(0) => {
                        tracing::info!("the car closed the link");
                        Some(AgentEnd::CarDisconnected)
                    }
                    Ok(n) => d.on_car_bytes(&car_buf[..n]).await?,
                    Err(e) => {
                        tracing::info!(error = %e, "car read failed, treating as disconnect");
                        Some(AgentEnd::CarDisconnected)
                    }
                },
                r = read_phone(&mut d.phone, &mut phone_buf) => match r {
                    Ok(0) => d.phone_gone("the phone closed the connection").await?,
                    Ok(n) => d.on_phone_bytes(&phone_buf[..n]).await?,
                    Err(e) => d.phone_gone(&format!("phone read failed: {e}")).await?,
                },
                r = read_phone(&mut d.pending_phone, &mut pending_phone_buf) => match r {
                    Ok(0) => {
                        d.pending_phone_failed("the phone closed the connection during its handshake".into());
                        None
                    }
                    Ok(n) => d.on_pending_phone_bytes(&pending_phone_buf[..n]).await?,
                    Err(e) => {
                        d.pending_phone_failed(format!("phone read failed: {e}"));
                        None
                    }
                },
                r = read_side(&mut d.side, &mut side_buf) => match r {
                    Ok(0) => d.side_gone("the side client closed the connection").await?,
                    Ok(n) => d.on_side_bytes(&side_buf[..n]).await?,
                    Err(e) => d.side_gone(&format!("side read failed: {e}")).await?,
                },
                r = recv_key_log(&mut d.key_log_rx) => d.on_key_log(r).await?,
                r = read_side(&mut d.pending_side, &mut pending_side_buf) => match r {
                    Ok(n) if n > 0 => d.on_pending_side_bytes(&pending_side_buf[..n]).await?,
                    _ => {
                        tracing::info!("side client left during its handshake");
                        d.pending_side = None;
                        None
                    }
                },
                conn = phones.recv(), if phones_open => {
                    match conn {
                        Some(io) => d.on_new_phone(io).await,
                        None => phones_open = false,
                    }
                    None
                },
                r = accept(side.as_ref()), if accepting => {
                    match r {
                        Ok((stream, addr)) => d.on_new_side(stream, addr),
                        Err(e) => {
                            tracing::warn!(error = %e, "side-channel accept failed");
                            accept_after = Instant::now() + ACCEPT_BACKOFF;
                        }
                    }
                    None
                },
                _ = tick.tick() => {
                    let now = d.now();
                    for line in [d.wire.summary(now), d.phone_wire.summary(now)].into_iter().flatten() {
                        tracing::info!("{line}");
                    }
                    let actions = d.agent.on_tick(now);
                    d.perform(actions).await?
                },
                () = tokio::time::sleep_until(phone_deadline.unwrap_or(far)), if phone_deadline.is_some() => {
                    let reason = format!("the phone sent nothing for {:?}", d.timing.phone_silence);
                    d.phone_failed(reason).await?
                },
                () = tokio::time::sleep_until(pending_phone_deadline.unwrap_or(far)), if pending_phone_deadline.is_some() => {
                    d.pending_phone_failed("the phone did not finish its handshake in time".into());
                    None
                },
                () = tokio::time::sleep_until(side_deadline.unwrap_or(far)), if side_deadline.is_some() => {
                    tracing::info!(silence = ?d.timing.side_silence, "the side client went silent");
                    d.side_silent().await?
                },
                () = tokio::time::sleep_until(pending_side_deadline.unwrap_or(far)), if pending_side_deadline.is_some() => {
                    tracing::info!("side client did not authenticate in time");
                    if let Some(conn) = d.pending_side.take() {
                        close_conn(conn, Vec::new());
                    }
                    None
                },
            };
            if let Some(end) = end {
                return Ok(end);
            }
        }
    }
    .await;
    match &outcome {
        Ok(end) => tracing::info!(session_end = true, ?end, "the session ended"),
        Err(e) => tracing::warn!(session_end = true, error = %e, "the session failed"),
    }
    // What the agent still had for the car (the bye-bye's answer among it) goes out first.
    drop(d.car_tx);
    if !car_written
        && tokio::time::timeout(CAR_DRAIN, &mut car_writing)
            .await
            .is_err()
    {
        tracing::info!("the car did not take the session's last bytes in time");
    }
    outcome
}

/// The car's writer, on a task of its own: the bytes it is handed go to the car in order, and
/// the task ends once every sender is gone and all is written, or at the first failed write.
/// The agent cannot drop a slow car as it drops a slow phone, and must not wait on it either;
/// what waits here stays bounded because media toward the car stays within the car's
/// acknowledgement window.
fn car_writer(
    mut wr: WriteHalf<BoxIo>,
) -> (mpsc::UnboundedSender<Vec<u8>>, tokio::task::JoinHandle<()>) {
    let (tx, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();
    let task = tokio::spawn(async move {
        while let Some(bytes) = rx.recv().await {
            if !write(&mut wr, &bytes, None, "car").await {
                return;
            }
        }
    });
    (tx, task)
}

fn phone_tls_session(material: &TlsMaterial) -> Result<TlsSession, LinkError> {
    Ok(TlsSession::new_openssl(
        Role::HeadUnit,
        material.clone(),
        &OpenSslOptions::default(),
    )?)
}

async fn read_phone(phone: &mut Option<PhoneConn>, buf: &mut [u8]) -> io::Result<usize> {
    match phone {
        Some(p) => p.rd.read(buf).await,
        None => std::future::pending().await,
    }
}

async fn read_side(side: &mut Option<SideConn>, buf: &mut [u8]) -> io::Result<usize> {
    match side {
        Some(s) => s.rd.read(buf).await,
        None => std::future::pending().await,
    }
}

async fn recv_key_log(
    rx: &mut Option<broadcast::Receiver<String>>,
) -> Result<String, broadcast::error::RecvError> {
    match rx {
        Some(rx) => rx.recv().await,
        None => std::future::pending().await,
    }
}

async fn accept(listener: Option<&TcpListener>) -> io::Result<(TcpStream, SocketAddr)> {
    match listener {
        Some(l) => l.accept().await,
        None => std::future::pending().await,
    }
}

/// Writes and flushes; `false` when the peer is gone or, with a `limit`, too slow.
async fn write<W: AsyncWrite + Unpin>(
    w: &mut W,
    bytes: &[u8],
    limit: Option<Duration>,
    peer: &str,
) -> bool {
    if bytes.is_empty() {
        return true;
    }
    let written = async {
        w.write_all(bytes).await?;
        w.flush().await
    };
    let result = match limit {
        Some(limit) => tokio::time::timeout(limit, written)
            .await
            .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into())),
        None => written.await,
    };
    match result {
        Ok(()) => true,
        Err(e) => {
            tracing::info!(peer, error = %e, "write failed, treating as disconnect");
            false
        }
    }
}

/// Sends `bytes` (a `Reject`, or nothing), closes the sending side and drains what the
/// client still sends before dropping the connection, so the client reads the answer instead
/// of a reset. Runs on its own task: a slow client never holds up the driver.
fn linger_close(mut stream: TcpStream, bytes: Vec<u8>) {
    tokio::spawn(async move {
        let _ = tokio::time::timeout(LINGER, async {
            stream.write_all(&bytes).await?;
            stream.shutdown().await?;
            let mut sink = [0u8; 1024];
            while stream.read(&mut sink).await? > 0 {}
            io::Result::Ok(())
        })
        .await;
    });
}

/// Closes a side connection after sending `bytes`.
fn close_conn(conn: SideConn, bytes: Vec<u8>) {
    match conn.rd.reunite(conn.wr) {
        Ok(stream) => linger_close(stream, bytes),
        Err(e) => tracing::debug!(error = %e, "side halves did not reunite"),
    }
}

/// A phone connection.
struct PhoneConn {
    rd: ReadHalf<BoxIo>,
    wr: WriteHalf<BoxIo>,
    link: Link,
    /// The handshake deadline while pending; once live, when its silence limit runs out.
    deadline: Instant,
}

/// A side-channel connection.
struct SideConn {
    rd: OwnedReadHalf,
    wr: OwnedWriteHalf,
    decoder: SideDecoder,
    handshake: Handshake,
    /// The handshake deadline while pending; once live, when its silence limit runs out.
    deadline: Instant,
}

/// Bytes for each live peer from one batch of actions, and the connections to close after.
#[derive(Default)]
struct Out {
    car: Vec<u8>,
    phone: Vec<u8>,
    side: Vec<u8>,
    /// The agent ended the phone (after its bye-bye).
    end_phone: bool,
    /// The phone link cannot encode any more.
    phone_broken: bool,
    /// After a `Reject`, a `Bye` or a fatal framing error.
    close_side: bool,
}

/// What a pending side connection's bytes led to.
enum Pending {
    /// Still in its handshake.
    Continue,
    /// Authenticated: it becomes the live side.
    Authenticated,
    /// Refused or broken: close it after the reply.
    Close,
}

/// The agent's core: its own session with the car, or the relay of the phone's
/// ([`AgentConfig::relay`]).
#[derive(Debug)]
enum Core {
    Agent(Box<Agent>),
    Relay(Box<Relay>),
}

macro_rules! either {
    ($core:expr, $c:ident => $e:expr) => {
        match $core {
            Core::Agent($c) => $e,
            Core::Relay($c) => $e,
        }
    };
}

impl Core {
    fn on_car_authenticated(&mut self, now: Duration) -> Vec<Action> {
        either!(self, c => c.on_car_authenticated(now))
    }

    fn on_car_message(&mut self, msg: Message, now: Duration) -> Vec<Action> {
        either!(self, c => c.on_car_message(msg, now))
    }

    fn on_phone_authenticated(&mut self, now: Duration) -> Vec<Action> {
        either!(self, c => c.on_phone_authenticated(now))
    }

    fn on_phone_message(&mut self, msg: Message, now: Duration) -> Vec<Action> {
        either!(self, c => c.on_phone_message(msg, now))
    }

    fn on_phone_disconnected(&mut self, now: Duration) -> Vec<Action> {
        either!(self, c => c.on_phone_disconnected(now))
    }

    fn on_side_connected(&mut self, now: Duration) -> Vec<Action> {
        either!(self, c => c.on_side_connected(now))
    }

    fn on_side_message(&mut self, msg: SideMsg, now: Duration) -> Vec<Action> {
        either!(self, c => c.on_side_message(msg, now))
    }

    fn on_side_disconnected(&mut self, now: Duration) -> Vec<Action> {
        either!(self, c => c.on_side_disconnected(now))
    }

    fn on_tick(&mut self, now: Duration) -> Vec<Action> {
        either!(self, c => c.on_tick(now))
    }

    fn channel_role(&self, channel: u8) -> Option<ChannelRole> {
        either!(self, c => c.channel_role(channel))
    }

    /// The session's end, once the core decided it.
    fn ended(&self) -> Option<AgentEnd> {
        match self {
            Core::Agent(a) => a.car_ended().then_some(AgentEnd::CarByeBye),
            Core::Relay(r) if r.car_ended() => Some(AgentEnd::CarByeBye),
            Core::Relay(r) => r.phone_gone().then_some(AgentEnd::PhoneGone),
        }
    }
}

struct Driver {
    agent: Core,
    started: Instant,
    car_link: Link,
    /// To the car's writer ([`car_writer`]).
    car_tx: mpsc::UnboundedSender<Vec<u8>>,
    /// The live phone: authenticated, known to the agent.
    phone: Option<PhoneConn>,
    /// A phone connection still in its handshake.
    pending_phone: Option<PhoneConn>,
    /// The live side client: authenticated, known to the agent.
    side: Option<SideConn>,
    /// A side connection still in its handshake.
    pending_side: Option<SideConn>,
    phone_tls: TlsMaterial,
    token: Vec<u8>,
    /// Hand the token to a companion that asks (`AgentConfig::auto_pair`).
    auto_pair: bool,
    events: mpsc::Sender<AgentEvent>,
    timing: Timing,
    key_log: Option<KeyLog>,
    /// The key's lines as they come, while the live side client asks for them.
    key_log_rx: Option<broadcast::Receiver<String>>,
    /// What crosses the car's link, for the black box.
    wire: CarWire,
    /// What crosses the phone's link (on a key, the vendor service's): beside the car's, it
    /// shows what the agent changes on the way.
    phone_wire: CarWire,
}

type Handled = Result<Option<AgentEnd>, AgentError>;

impl Driver {
    fn now(&self) -> Duration {
        self.started.elapsed()
    }

    fn emit(&self, event: AgentEvent) {
        if let Err(TrySendError::Full(event)) = self.events.try_send(event) {
            tracing::debug!(?event, "agent event dropped: the consumer is slow");
        }
    }

    // The car.

    /// A line in the log (and the key's black box) for a phone message worth one.
    fn note_phone_wire(&mut self, dir: Dir, m: &Message) {
        if let Some(line) = self
            .phone_wire
            .note(dir, m, self.agent.channel_role(m.channel))
        {
            tracing::info!("{line}");
        }
    }

    /// A line in the log (and the key's black box) for a car message worth one.
    fn note_wire(&mut self, dir: Dir, m: &Message) {
        if let Some(line) = self.wire.note(dir, m, self.agent.channel_role(m.channel)) {
            tracing::info!("{line}");
        }
    }

    async fn on_car_bytes(&mut self, bytes: &[u8]) -> Handled {
        let now = self.now();
        let received = match self.car_link.receive(bytes) {
            Err(LinkError::PeerRestarted) => {
                tracing::info!("the car started over: ending this session so it can reconnect");
                return Ok(Some(AgentEnd::CarRestarted));
            }
            other => other,
        };
        // The handshake replies go first.
        let out = Out {
            car: self.car_link.take_outgoing(),
            ..Out::default()
        };
        let mut actions = Vec::new();
        for event in received? {
            match event {
                LinkEvent::VersionAgreed { major, minor } => {
                    tracing::info!(major, minor, "car link: version agreed");
                }
                LinkEvent::Authenticated => {
                    let cipher = self.car_link.cipher().unwrap_or_default();
                    tracing::info!(%cipher, "car link authenticated");
                    actions.extend(self.agent.on_car_authenticated(now));
                }
                LinkEvent::Message(m) => {
                    self.note_wire(Dir::FromCar, &m);
                    actions.extend(self.agent.on_car_message(m, now));
                }
            }
        }
        self.flush(actions, out).await
    }

    // The phone.

    /// A new phone connection starts its handshake beside the live phone; it replaces a
    /// connection still in its handshake.
    async fn on_new_phone(&mut self, io: BoxIo) {
        if self.pending_phone.take().is_some() {
            tracing::info!("a newer phone connection replaces one still in its handshake");
        }
        let mut link = match phone_tls_session(&self.phone_tls) {
            Ok(tls) => Link::headunit(tls, PHONE_VERSION),
            Err(e) => {
                self.emit(phone_error(format!("cannot start the phone link: {e}")));
                return;
            }
        };
        let opening = match link.start() {
            Ok(bytes) => bytes,
            Err(e) => {
                self.emit(phone_error(format!("cannot start the phone link: {e}")));
                return;
            }
        };
        let (rd, mut wr) = tokio::io::split(io);
        if !write(&mut wr, &opening, Some(self.timing.peer_write), "phone").await {
            return;
        }
        tracing::info!("phone connected, starting its handshake");
        self.pending_phone = Some(PhoneConn {
            rd,
            wr,
            link,
            deadline: Instant::now() + self.timing.phone_handshake,
        });
    }

    /// Bytes from the phone still in its handshake. Once authenticated it becomes the live
    /// phone, replacing the old one; what it sent after the handshake goes to the agent.
    async fn on_pending_phone_bytes(&mut self, bytes: &[u8]) -> Handled {
        let now = self.now();
        let peer_write = self.timing.peer_write;
        let Some(pending) = self.pending_phone.as_mut() else {
            return Ok(None);
        };
        let received = pending.link.receive(bytes);
        let replies = pending.link.take_outgoing();
        let events = match received {
            Ok(events) => events,
            Err(e) => {
                self.pending_phone_failed(format!("phone link failed: {e}"));
                return Ok(None);
            }
        };
        if !write(&mut pending.wr, &replies, Some(peer_write), "phone").await {
            self.pending_phone = None;
            return Ok(None);
        }
        let mut actions = Vec::new();
        let mut live = false;
        for event in events {
            match event {
                LinkEvent::VersionAgreed { major, minor } => {
                    tracing::info!(major, minor, "phone link: version agreed");
                }
                LinkEvent::Authenticated => {
                    let Some(mut conn) = self.pending_phone.take() else {
                        continue;
                    };
                    let cipher = conn.link.cipher().unwrap_or_default();
                    tracing::info!(%cipher, "phone link authenticated");
                    conn.deadline = Instant::now() + self.timing.phone_silence;
                    if self.phone.replace(conn).is_some() {
                        tracing::info!("the new phone replaces the live one");
                    }
                    live = true;
                    // The agent lets any previous phone go first.
                    actions.extend(self.agent.on_phone_authenticated(now));
                }
                LinkEvent::Message(m) if live => {
                    actions.extend(self.agent.on_phone_message(m, now));
                }
                LinkEvent::Message(m) => {
                    tracing::debug!(channel = m.channel, id = m.id, "phone message before TLS");
                }
            }
        }
        self.flush(actions, Out::default()).await
    }

    async fn on_phone_bytes(&mut self, bytes: &[u8]) -> Handled {
        let now = self.now();
        let silence = self.timing.phone_silence;
        let Some(phone) = self.phone.as_mut() else {
            return Ok(None);
        };
        phone.deadline = Instant::now() + silence;
        let received = phone.link.receive(bytes);
        let out = Out {
            phone: phone.link.take_outgoing(),
            ..Out::default()
        };
        let events = match received {
            Ok(events) => events,
            Err(e) => return self.phone_failed(format!("phone link failed: {e}")).await,
        };
        let mut actions = Vec::new();
        for event in events {
            match event {
                LinkEvent::Message(m) => {
                    self.note_phone_wire(Dir::FromPhone, &m);
                    actions.extend(self.agent.on_phone_message(m, now));
                }
                other => tracing::debug!(?other, "phone link event after authentication"),
            }
        }
        self.flush(actions, out).await
    }

    /// The phone still in its handshake failed: reported as an error, then dropped. The
    /// agent never knew it.
    fn pending_phone_failed(&mut self, reason: String) {
        if self.pending_phone.take().is_some() {
            tracing::info!(%reason, "phone handshake failed");
            self.emit(phone_error(reason));
        }
    }

    /// The live phone broke or went silent: reported as an error, then dropped.
    async fn phone_failed(&mut self, reason: String) -> Handled {
        tracing::info!(%reason, "phone connection failed");
        self.emit(phone_error(reason.clone()));
        self.phone_gone(&reason).await
    }

    /// Drops the live phone; the agent lets it go.
    async fn phone_gone(&mut self, reason: &str) -> Handled {
        if self.phone.take().is_none() {
            return Ok(None);
        }
        tracing::info!(reason, "phone connection ended");
        let actions = self.agent.on_phone_disconnected(self.now());
        self.perform(actions).await
    }

    // The side channel.

    /// A new side connection starts its handshake; it replaces a connection still in its
    /// handshake, never the live side.
    fn on_new_side(&mut self, stream: TcpStream, addr: SocketAddr) {
        if let Some(old) = self.pending_side.take() {
            tracing::info!("a newer side connection replaces one still in its handshake");
            let mut bytes = Vec::new();
            let reason = "replaced by a newer connection".to_owned();
            encode(&SideMsg::Reject { reason }, &mut bytes);
            close_conn(old, bytes);
        }
        tracing::info!(%addr, "side client connected");
        if let Err(e) = stream.set_nodelay(true) {
            tracing::debug!(error = %e, "side channel: TCP_NODELAY not set");
        }
        let (rd, wr) = stream.into_split();
        self.pending_side = Some(SideConn {
            rd,
            wr,
            decoder: SideDecoder::new(),
            handshake: Handshake::AwaitHello,
            deadline: Instant::now() + self.timing.side_handshake,
        });
    }

    /// Bytes from the side connection still in its handshake. Once authenticated it becomes
    /// the live side, replacing the old one (which the agent lets go and is closed).
    async fn on_pending_side_bytes(&mut self, bytes: &[u8]) -> Handled {
        let now = self.now();
        let Some(pending) = self.pending_side.as_mut() else {
            return Ok(None);
        };
        pending.decoder.push(bytes);
        let mut reply = Vec::new();
        let mut outcome = Pending::Continue;
        loop {
            match pending.decoder.next() {
                Ok(Some(msg)) => {
                    match pending
                        .handshake
                        .on_message(msg, &self.token, self.auto_pair)
                    {
                        Step::Reply(r) => encode(&r, &mut reply),
                        Step::Authenticated => {
                            outcome = Pending::Authenticated;
                            break;
                        }
                        Step::Reject(reason) => {
                            tracing::info!(%reason, "side client rejected");
                            encode(&SideMsg::Reject { reason }, &mut reply);
                            outcome = Pending::Close;
                            break;
                        }
                        Step::Close => {
                            outcome = Pending::Close;
                            break;
                        }
                    }
                }
                Ok(None) => break,
                Err(e) => {
                    tracing::info!(error = %e, "side-channel framing failed, closing");
                    let reason = format!("{e}");
                    encode(&SideMsg::Reject { reason }, &mut reply);
                    outcome = Pending::Close;
                    break;
                }
            }
        }
        match outcome {
            Pending::Close => {
                if let Some(conn) = self.pending_side.take() {
                    close_conn(conn, reply);
                }
                Ok(None)
            }
            Pending::Continue => {
                if !write(
                    &mut pending.wr,
                    &reply,
                    Some(self.timing.peer_write),
                    "side",
                )
                .await
                {
                    self.pending_side = None;
                }
                Ok(None)
            }
            Pending::Authenticated => {
                if !write(
                    &mut pending.wr,
                    &reply,
                    Some(self.timing.peer_write),
                    "side",
                )
                .await
                {
                    self.pending_side = None;
                    return Ok(None);
                }
                let Some(mut conn) = self.pending_side.take() else {
                    return Ok(None);
                };
                tracing::info!("side client authenticated");
                conn.deadline = Instant::now() + self.timing.side_silence;
                let mut actions = Vec::new();
                self.key_log_rx = None;
                if let Some(old) = self.side.replace(conn) {
                    tracing::info!("the new side client replaces the live one");
                    close_conn(old, Vec::new());
                    actions.extend(self.agent.on_side_disconnected(now));
                }
                actions.extend(self.agent.on_side_connected(now));
                if let Some(end) = self.perform(actions).await? {
                    return Ok(Some(end));
                }
                // Whatever the client sent right after `Auth`.
                self.on_side_bytes(&[]).await
            }
        }
    }

    /// Bytes from the live side client.
    async fn on_side_bytes(&mut self, bytes: &[u8]) -> Handled {
        let now = self.now();
        let silence = self.timing.side_silence;
        let Some(side) = self.side.as_mut() else {
            return Ok(None);
        };
        if !bytes.is_empty() {
            side.deadline = Instant::now() + silence;
        }
        side.decoder.push(bytes);
        let mut out = Out::default();
        let mut actions = Vec::new();
        let mut key_log_wanted = None;
        loop {
            let msg = match side.decoder.next() {
                Ok(Some(msg)) => msg,
                Ok(None) => break,
                // The frame was consumed: the client goes on.
                Err(e @ (SideError::UnknownType(_) | SideError::Malformed(_))) => {
                    tracing::debug!(error = %e, "side-channel frame skipped");
                    continue;
                }
                Err(e) => {
                    tracing::info!(error = %e, "side-channel framing failed, closing");
                    out.close_side = true;
                    break;
                }
            };
            if let SideMsg::Control(code @ (ControlCode::KeyLogOn | ControlCode::KeyLogOff)) = msg {
                key_log_wanted = Some(code == ControlCode::KeyLogOn);
                continue;
            }
            let bye = msg == SideMsg::Bye;
            actions.extend(self.agent.on_side_message(msg, now));
            if bye {
                out.close_side = true;
                break;
            }
        }
        if let Some(on) = key_log_wanted {
            self.key_log_switch(on, &mut out);
        }
        self.flush(actions, out).await
    }

    /// The live side client asks for the key's log, or no longer: what the key kept goes
    /// first, then its lines as they come ([`Driver::on_key_log`]).
    fn key_log_switch(&mut self, on: bool, out: &mut Out) {
        if !on {
            self.key_log_rx = None;
            return;
        }
        let Some(log) = self.key_log.as_ref() else {
            encode(
                &SideMsg::KeyLog {
                    text: "(this key keeps no log)\n".into(),
                },
                &mut out.side,
            );
            return;
        };
        self.key_log_rx = Some(log.subscribe());
        for text in keylog::chunks(&log.kept()) {
            encode(&SideMsg::KeyLog { text }, &mut out.side);
        }
    }

    /// Lines of the key's log for the side client: this one and whatever else is waiting, in
    /// pieces of at most [`keylog::KEY_LOG_CHUNK`].
    async fn on_key_log(&mut self, first: Result<String, broadcast::error::RecvError>) -> Handled {
        use broadcast::error::{RecvError, TryRecvError};
        let mut text = String::new();
        let mut next = first;
        loop {
            match next {
                Ok(line) => {
                    text.push_str(&line);
                    text.push('\n');
                }
                Err(RecvError::Lagged(n)) => {
                    text.push_str(&format!("({n} lines skipped)\n"));
                }
                Err(RecvError::Closed) => {
                    self.key_log_rx = None;
                    break;
                }
            }
            if text.len() >= keylog::KEY_LOG_CHUNK {
                break;
            }
            let Some(rx) = self.key_log_rx.as_mut() else {
                break;
            };
            next = match rx.try_recv() {
                Ok(line) => Ok(line),
                Err(TryRecvError::Lagged(n)) => Err(RecvError::Lagged(n)),
                Err(TryRecvError::Closed) => Err(RecvError::Closed),
                Err(TryRecvError::Empty) => break,
            };
        }
        if text.is_empty() || self.side.is_none() {
            return Ok(None);
        }
        let mut out = Out::default();
        for text in keylog::chunks(&text) {
            encode(&SideMsg::KeyLog { text }, &mut out.side);
        }
        self.flush(Vec::new(), out).await
    }

    /// The live side client went away; the agent lets it go.
    async fn side_gone(&mut self, reason: &str) -> Handled {
        if self.side.take().is_none() {
            return Ok(None);
        }
        self.key_log_rx = None;
        tracing::info!(reason, "side connection ended");
        let actions = self.agent.on_side_disconnected(self.now());
        self.perform(actions).await
    }

    /// The live side client sent nothing for its silence limit: closed and let go.
    async fn side_silent(&mut self) -> Handled {
        if !self.close_side() {
            return Ok(None);
        }
        let actions = self.agent.on_side_disconnected(self.now());
        self.perform(actions).await
    }

    /// Closes the live side connection (what was due is written already); returns whether
    /// there was one.
    fn close_side(&mut self) -> bool {
        let Some(side) = self.side.take() else {
            return false;
        };
        self.key_log_rx = None;
        close_conn(side, Vec::new());
        true
    }

    // Actions.

    async fn perform(&mut self, actions: Vec<Action>) -> Handled {
        self.flush(actions, Out::default()).await
    }

    /// Carries out `actions` after the bytes already in `out`, then whatever the agent
    /// answers to connections that broke meanwhile. Ends with the car's bye-bye once every
    /// answer is written.
    async fn flush(&mut self, mut actions: Vec<Action>, mut out: Out) -> Handled {
        let peer_write = Some(self.timing.peer_write);
        loop {
            self.route(actions, &mut out)?;
            actions = Vec::new();
            if !out.car.is_empty() && self.car_tx.send(std::mem::take(&mut out.car)).is_err() {
                return Ok(Some(AgentEnd::CarDisconnected));
            }
            if let Some(phone) = self.phone.as_mut() {
                let ok = !out.phone_broken
                    && write(&mut phone.wr, &out.phone, peer_write, "phone").await;
                if !ok || out.end_phone {
                    self.phone = None;
                    tracing::info!("phone connection closed");
                    if !ok {
                        actions.extend(self.agent.on_phone_disconnected(self.now()));
                    }
                }
            }
            if let Some(side) = self.side.as_mut() {
                let ok = write(&mut side.wr, &out.side, peer_write, "side").await;
                if (!ok || out.close_side) && self.close_side() {
                    actions.extend(self.agent.on_side_disconnected(self.now()));
                }
            }
            out = Out::default();
            if actions.is_empty() {
                break;
            }
        }
        Ok(self.agent.ended())
    }

    /// Encodes each action for its peer, in order.
    fn route(&mut self, actions: Vec<Action>, out: &mut Out) -> Result<(), AgentError> {
        for action in actions {
            match action {
                Action::ToCar(m) => {
                    if self.car_link.is_authenticated() {
                        self.note_wire(Dir::ToCar, &m);
                        out.car.extend(self.car_link.send(&m)?);
                    } else {
                        tracing::debug!(channel = m.channel, id = m.id, "car link not ready");
                    }
                }
                Action::ToPhone(m) => match self.phone.as_mut() {
                    Some(phone) if phone.link.is_authenticated() && !out.phone_broken => {
                        if let Some(line) = self.phone_wire.note(
                            Dir::ToPhone,
                            &m,
                            self.agent.channel_role(m.channel),
                        ) {
                            tracing::info!("{line}");
                        }
                        match phone.link.send(&m) {
                            Ok(bytes) => out.phone.extend(bytes),
                            Err(e) => {
                                self.emit(phone_error(format!("phone link failed: {e}")));
                                out.phone_broken = true;
                            }
                        }
                    }
                    _ => tracing::debug!(channel = m.channel, id = m.id, "no phone for it"),
                },
                Action::ToSide(msg) => {
                    if !out.close_side && self.side.is_some() {
                        out.close_side = matches!(msg, SideMsg::Reject { .. });
                        encode(&msg, &mut out.side);
                    }
                }
                Action::EndPhone => out.end_phone = true,
                Action::Event(e) => self.emit(e),
            }
        }
        Ok(())
    }
}

fn phone_error(reason: String) -> AgentEvent {
    AgentEvent::Error {
        from: Peer::Phone,
        channel: 0,
        id: 0,
        reason,
    }
}
