//! The whole chain in memory: the emulator's head unit (the car) ⇄ the agent ⇄ a fake phone,
//! plus a side-channel client on localhost TCP.

use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::task::{Context, Poll};
use std::time::Duration;

use cardroid_fakephone::{
    FakePhone, FakePhoneError, FakeReport, Script, synthetic_clip, test_tls_pair,
};
use cardroid_headunit::events::{HuCommand, HuEvent, TouchAction};
use cardroid_headunit::headunit::HeadUnit;
use cardroid_headunit::profile::CarProfile;
use cardroid_headunit::session::{EndReason, SessionError, SessionTiming, run_session};
use cardroid_keyagent::driver::{AgentEnd, AgentError, AgentSetup, BoxIo, Timing, run_agent};
use cardroid_keyagent::keylog::KeyLog;
use cardroid_keyagent::side::{
    ControlCode, Pointer, SIDE_VERSION, SideDecoder, SideMsg, StreamOffer, TouchKind, encode,
};
use cardroid_keyagent::side_net::{SideClient, SideNetError};
use cardroid_keyagent::{AgentConfig, AgentEvent, Mode, Screen, ScreenKind, ScreenSet};
use cardroid_protocol::link::{Link, LinkEvent};
use cardroid_protocol::tls::{Role, TlsMaterial, TlsSession};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, DuplexStream, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::{Instant, timeout};

const TOKEN: &[u8] = b"e2e pairing token";
/// Longest wait for anything; a hang fails the test instead of blocking it.
const WAIT: Duration = Duration::from_secs(10);
/// Access units in the fake phone's clip.
const FRAMES: usize = 10;
/// The side's codec configuration and frames, distinct from the phone's and the screens'.
const SIDE_CONFIG: &[u8] = &[
    0, 0, 0, 1, 0x67, 0x64, 0x00, 0x28, 0, 0, 0, 1, 0x68, 0xee, 0x3c,
];
const SIDE_IDR: &[u8] = &[0, 0, 0, 1, 0x65, 0xb8, 0x40];
/// Markers that tell the screens apart.
const WAITING: u8 = b'W';
const PAUSED: u8 = b'P';

/// An RSA certificate for the agent's car-facing TLS server (its default suites are RSA:
/// ECDHE-RSA and plain RSA; rcgen makes ECDSA keys). Generated once per test binary.
fn car_material() -> TlsMaterial {
    static MATERIAL: OnceLock<TlsMaterial> = OnceLock::new();
    MATERIAL
        .get_or_init(|| {
            use openssl::asn1::Asn1Time;
            use openssl::hash::MessageDigest;
            use openssl::pkey::PKey;
            use openssl::rsa::Rsa;
            use openssl::x509::{X509, X509NameBuilder};
            let key = PKey::from_rsa(Rsa::generate(2048).unwrap()).unwrap();
            let mut name = X509NameBuilder::new().unwrap();
            name.append_entry_by_text("CN", "cardroid-test-agent-phone")
                .unwrap();
            let name = name.build();
            let mut cert = X509::builder().unwrap();
            cert.set_version(2).unwrap();
            cert.set_subject_name(&name).unwrap();
            cert.set_issuer_name(&name).unwrap();
            cert.set_pubkey(&key).unwrap();
            cert.set_not_before(&Asn1Time::days_from_now(0).unwrap())
                .unwrap();
            cert.set_not_after(&Asn1Time::days_from_now(1).unwrap())
                .unwrap();
            cert.sign(&key, MessageDigest::sha256()).unwrap();
            TlsMaterial::from_pem(
                &cert.build().to_pem().unwrap(),
                &key.private_key_to_pem_pkcs8().unwrap(),
            )
            .unwrap()
        })
        .clone()
}

/// The fake phone's clip: codec configuration, then `FRAMES` access units.
fn clip() -> &'static [Vec<u8>] {
    static CLIP: OnceLock<Vec<Vec<u8>>> = OnceLock::new();
    CLIP.get_or_init(|| synthetic_clip(1280, 720, FRAMES))
}

/// A still for the generic car; a filler NAL unit (decoders skip it) carries `marker`.
fn screen(marker: u8) -> Screen {
    static STILL: OnceLock<Vec<Vec<u8>>> = OnceLock::new();
    let still = STILL.get_or_init(|| synthetic_clip(1280, 720, 1));
    let mut codec_config = still[0].clone();
    codec_config.extend_from_slice(&[0, 0, 0, 1, 0x0c, marker, 0xff, 0x80]);
    Screen {
        fps: 10,
        codec_config,
        frames: vec![still[1].clone()],
    }
}

fn screen_config(marker: u8) -> Vec<u8> {
    screen(marker).codec_config
}

fn screens() -> ScreenSet {
    let mut set = ScreenSet::new();
    set.insert(ScreenKind::Waiting, 1280, 720, false, screen(WAITING));
    set.insert(ScreenKind::Paused, 1280, 720, false, screen(PAUSED));
    set
}

fn config() -> AgentConfig {
    AgentConfig {
        phone_name: "e2e agent".into(),
        ..AgentConfig::default()
    }
}

fn passenger() -> AgentConfig {
    AgentConfig {
        video_while_driving: true,
        ..config()
    }
}

/// A P slice the side sends, told apart by `n`.
fn side_p(n: u8) -> Vec<u8> {
    vec![0, 0, 0, 1, 0x41, 0xe2, n]
}

fn side_video(codec_config: bool, keyframe: bool, data: &[u8]) -> SideMsg {
    SideMsg::Video {
        timestamp_us: 0,
        keyframe,
        codec_config,
        data: data.to_vec(),
    }
}

/// The car, the agent between it and the phones, and the agent's side-channel address.
struct Rig {
    car_commands: mpsc::Sender<HuCommand>,
    car_events: mpsc::UnboundedReceiver<HuEvent>,
    car: JoinHandle<Result<EndReason, SessionError>>,
    agent: JoinHandle<Result<AgentEnd, AgentError>>,
    agent_events: mpsc::Receiver<AgentEvent>,
    phones: mpsc::Sender<BoxIo>,
    side: SocketAddr,
}

async fn rig(config: AgentConfig) -> Rig {
    rig_with(config, Timing::default()).await
}

/// Silence limits short enough for a test, still longer than the agent's 1 s phone ping.
fn short_silence() -> Timing {
    Timing {
        phone_silence: Duration::from_secs(2),
        side_silence: Duration::from_secs(2),
        ..Timing::default()
    }
}

async fn rig_with(config: AgentConfig, timing: Timing) -> Rig {
    rig_held(config, timing, Arc::new(Hold::default())).await
}

/// A rig whose car stops draining the agent's writes while [`Hold::hold`] is on: a car USB
/// port behind a hub or on a long cable that takes less than the agent sends.
async fn rig_held(config: AgentConfig, timing: Timing, hold: Arc<Hold>) -> Rig {
    rig_car(config, timing, hold, generic_car()).await
}

fn generic_car() -> CarProfile {
    CarProfile::builtin("generic-1280x720").unwrap()
}

/// A rig with the car of `car`'s profile.
async fn rig_car(config: AgentConfig, timing: Timing, hold: Arc<Hold>, car: CarProfile) -> Rig {
    rig_full(config, timing, hold, car, None).await
}

/// A rig whose key keeps `log` (its black box and its lines as they come) for the companion's
/// debug page.
async fn rig_logged(log: KeyLog) -> Rig {
    rig_full(
        config(),
        Timing::default(),
        Arc::new(Hold::default()),
        generic_car(),
        Some(log),
    )
    .await
}

async fn rig_full(
    config: AgentConfig,
    timing: Timing,
    hold: Arc<Hold>,
    car: CarProfile,
    key_log: Option<KeyLog>,
) -> Rig {
    let (hu_tls, _) = test_tls_pair();
    let (car_io, agent_car_io) = tokio::io::duplex(1 << 20);
    let agent_car_io = Held {
        inner: agent_car_io,
        hold,
    };
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let side = listener.local_addr().unwrap();
    let (phones, phones_rx) = mpsc::channel(4);
    let (agent_tx, agent_events) = mpsc::channel(1024);
    let setup = AgentSetup {
        config,
        car_tls: car_material(),
        phone_tls: hu_tls.clone(),
        token: TOKEN.to_vec(),
        screens: screens(),
        timing,
        key_log,
    };
    let agent = tokio::spawn(run_agent(
        Box::new(agent_car_io),
        phones_rx,
        Some(listener),
        setup,
        agent_tx,
    ));

    let link = Link::headunit(TlsSession::new(Role::HeadUnit, hu_tls).unwrap(), (1, 1));
    let headunit = HeadUnit::new(car);
    let (car_commands, commands_rx) = mpsc::channel(16);
    let (hu_tx, mut hu_rx) = mpsc::channel(64);
    // The car never waits on the test: its events go to an unbounded queue.
    let (forward, car_events) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Some(e) = hu_rx.recv().await {
            if forward.send(e).is_err() {
                break;
            }
        }
    });
    let car = tokio::spawn(run_session(
        car_io,
        link,
        headunit,
        commands_rx,
        hu_tx,
        SessionTiming::default(),
    ));
    Rig {
        car_commands,
        car_events,
        car,
        agent,
        agent_events,
        phones,
        side,
    }
}

type Phone = JoinHandle<Result<FakeReport, FakePhoneError>>;

/// Holds a stream's writes while on: they wait, as on a link that is not drained, and go on
/// once it is off. Reads are untouched.
#[derive(Default)]
struct Hold {
    on: AtomicBool,
    waiting: std::sync::Mutex<Option<std::task::Waker>>,
}

impl Hold {
    fn hold(&self, on: bool) {
        self.on.store(on, Ordering::SeqCst);
        if !on && let Some(w) = self.waiting.lock().unwrap().take() {
            w.wake();
        }
    }
}

struct Held<T> {
    inner: T,
    hold: Arc<Hold>,
}

impl<T> Held<T> {
    fn held(&self, cx: &Context<'_>) -> bool {
        if !self.hold.on.load(Ordering::SeqCst) {
            return false;
        }
        *self.hold.waiting.lock().unwrap() = Some(cx.waker().clone());
        // Released between the check and the waker's registration: go on.
        self.hold.on.load(Ordering::SeqCst)
    }
}

impl<T: AsyncRead + Unpin> AsyncRead for Held<T> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl<T: AsyncWrite + Unpin> AsyncWrite for Held<T> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        if self.held(cx) {
            return Poll::Pending;
        }
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        if self.held(cx) {
            return Poll::Pending;
        }
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

/// A stream that goes dead on request without closing: reads never complete and writes
/// vanish, as when a phone drops off Wi-Fi.
struct Freezable<T> {
    inner: T,
    frozen: Arc<AtomicBool>,
}

impl<T: AsyncRead + Unpin> AsyncRead for Freezable<T> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        if self.frozen.load(Ordering::SeqCst) {
            return Poll::Pending;
        }
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl<T: AsyncWrite + Unpin> AsyncWrite for Freezable<T> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        if self.frozen.load(Ordering::SeqCst) {
            return Poll::Ready(Ok(buf.len()));
        }
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        if self.frozen.load(Ordering::SeqCst) {
            return Poll::Ready(Ok(()));
        }
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        if self.frozen.load(Ordering::SeqCst) {
            return Poll::Ready(Ok(()));
        }
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

impl Rig {
    /// A fake phone joins over its own connection; it never says bye-bye on its own.
    async fn phone_joins(&self) -> Phone {
        self.freezable_phone_joins().await.0
    }

    /// A fake phone whose connection can be frozen later: from then on nothing it sends
    /// arrives and it reads nothing, while the stream stays open (Wi-Fi gone, no FIN).
    async fn freezable_phone_joins(&self) -> (Phone, Arc<AtomicBool>) {
        let (_, md_tls) = test_tls_pair();
        let (phone_io, agent_io) = tokio::io::duplex(1 << 20);
        self.phones.send(Box::new(agent_io)).await.unwrap();
        let script = Script {
            video_frames: FRAMES,
            open_audio: false,
            linger: Duration::from_secs(60),
            ignore_byebye: false,
        };
        let frozen = Arc::new(AtomicBool::new(false));
        let io = Freezable {
            inner: phone_io,
            frozen: Arc::clone(&frozen),
        };
        let phone = tokio::spawn(FakePhone::new(md_tls, script).run(io));
        (phone, frozen)
    }

    /// A phone that finishes the version exchange and TLS, then never reads or writes
    /// again while its stream stays open: what a phone that dropped off Wi-Fi leaves behind
    /// (a half-open connection).
    async fn silent_phone(&self) -> DuplexStream {
        let (_, md_tls) = test_tls_pair();
        let (mut phone_io, agent_io) = tokio::io::duplex(1 << 20);
        self.phones.send(Box::new(agent_io)).await.unwrap();
        let mut link = Link::phone(TlsSession::new(Role::Phone, md_tls).unwrap(), (1, 7));
        let mut buf = vec![0u8; 64 * 1024];
        let deadline = Instant::now() + WAIT;
        loop {
            let n = tokio::time::timeout_at(deadline, phone_io.read(&mut buf))
                .await
                .expect("silent phone: handshake timed out")
                .unwrap();
            assert!(n > 0, "the agent closed the phone during its handshake");
            let events = link.receive(&buf[..n]).unwrap();
            phone_io.write_all(&link.take_outgoing()).await.unwrap();
            // AUTH_COMPLETE came from the agent: it knows this phone now.
            if events.contains(&LinkEvent::Authenticated) {
                return phone_io;
            }
        }
    }

    async fn car_command(&self, cmd: HuCommand) {
        self.car_commands.send(cmd).await.unwrap();
    }

    async fn touch(&self, action: TouchAction) {
        self.car_command(HuCommand::Touch {
            action,
            x: 640,
            y: 360,
        })
        .await;
    }

    /// Car events until one matches.
    async fn car_until(&mut self, what: &str, mut f: impl FnMut(&HuEvent) -> bool) -> HuEvent {
        let deadline = Instant::now() + WAIT;
        loop {
            match tokio::time::timeout_at(deadline, self.car_events.recv()).await {
                Ok(Some(e)) if f(&e) => return e,
                Ok(Some(_)) => {}
                Ok(None) => panic!("the car stopped before {what}"),
                Err(_) => panic!("timed out waiting for the car: {what}"),
            }
        }
    }

    /// The car's next video frame: `(codec config, data)`.
    async fn car_frame(&mut self) -> (bool, Vec<u8>) {
        match self
            .car_until("a video frame", |e| matches!(e, HuEvent::VideoFrame { .. }))
            .await
        {
            HuEvent::VideoFrame {
                codec_config, data, ..
            } => (codec_config, data),
            _ => unreachable!(),
        }
    }

    /// Video frames until this codec configuration arrives.
    async fn car_config(&mut self, what: &str, config: &[u8]) {
        self.car_until(
            what,
            |e| matches!(e, HuEvent::VideoFrame { codec_config: true, data, .. } if data == config),
        )
        .await;
    }

    /// The phone's clip reaches the car whole: its configuration, then every frame in order.
    async fn car_gets_the_clip(&mut self) {
        self.car_config("the phone's codec configuration", &clip()[0])
            .await;
        for (i, au) in clip()[1..].iter().enumerate() {
            assert_eq!(
                self.car_frame().await,
                (false, au.clone()),
                "phone frame {i}"
            );
        }
    }

    async fn agent_until(&mut self, what: &str, mut f: impl FnMut(&AgentEvent) -> bool) {
        let deadline = Instant::now() + WAIT;
        loop {
            match tokio::time::timeout_at(deadline, self.agent_events.recv()).await {
                Ok(Some(e)) if f(&e) => return,
                Ok(Some(_)) => {}
                Ok(None) => panic!("the agent stopped before {what}"),
                Err(_) => panic!("timed out waiting for the agent: {what}"),
            }
        }
    }

    async fn side_connects(&self) -> (SideClient, StreamOffer) {
        timeout(WAIT, SideClient::connect(self.side, TOKEN, "e2e"))
            .await
            .expect("side handshake timed out")
            .expect("side handshake")
    }

    /// A side client mirrors: once allowed it starts and sends its configuration and a
    /// keyframe, which the car shows.
    async fn mirroring(&mut self) -> SideClient {
        let (mut side, offer) = self.side_connects().await;
        assert_eq!((offer.width, offer.height, offer.fps), (1280, 720, 60));
        side_until(&mut side, "mirror allowed", |m| {
            matches!(
                m,
                SideMsg::Status {
                    mirror_allowed: true,
                    ..
                }
            )
        })
        .await;
        for msg in [
            SideMsg::Control(ControlCode::StartMirror),
            side_video(true, false, SIDE_CONFIG),
            side_video(false, true, SIDE_IDR),
        ] {
            side.send(&msg).await.unwrap();
        }
        self.car_config("the side's codec configuration", SIDE_CONFIG)
            .await;
        assert_eq!(self.car_frame().await, (false, SIDE_IDR.to_vec()));
        side
    }

    /// The car quits: it ends with the bye-bye and so does the agent.
    async fn car_quits(self) {
        self.car_command(HuCommand::Quit).await;
        let car = timeout(WAIT, self.car).await.expect("car did not quit");
        assert_eq!(car.unwrap().unwrap(), EndReason::Quit);
        let agent = timeout(WAIT, self.agent).await.expect("agent did not end");
        assert!(matches!(agent.unwrap(), Ok(AgentEnd::CarByeBye)));
    }
}

/// Side messages until one matches.
async fn side_until(
    side: &mut SideClient,
    what: &str,
    mut f: impl FnMut(&SideMsg) -> bool,
) -> SideMsg {
    let deadline = Instant::now() + WAIT;
    loop {
        match tokio::time::timeout_at(deadline, side.recv()).await {
            Ok(Ok(m)) if f(&m) => return m,
            Ok(Ok(_)) => {}
            Ok(Err(e)) => panic!("side channel failed before {what}: {e}"),
            Err(_) => panic!("timed out waiting on the side channel: {what}"),
        }
    }
}

/// The key closes the side connection (whatever it still sends first is skipped).
async fn side_closed(side: &mut SideClient) {
    let deadline = Instant::now() + WAIT;
    loop {
        match tokio::time::timeout_at(deadline, side.recv()).await {
            Ok(Ok(_)) => {}
            Ok(Err(_)) => return,
            Err(_) => panic!("the key kept the side connection open"),
        }
    }
}

/// The phone's session ended in order and it received the car's touch at the center.
async fn phone_got_the_touch(phone: Phone) {
    use cardroid_protocol::aap::PointerAction as A;
    let report = timeout(WAIT, phone)
        .await
        .expect("phone did not end")
        .unwrap()
        .expect("phone session");
    let touches: Vec<(i32, u32, u32)> = report
        .inputs
        .iter()
        .filter_map(|r| r.touch_event.as_ref())
        .map(|t| (t.action.unwrap(), t.pointer_data[0].x, t.pointer_data[0].y))
        .collect();
    assert_eq!(
        touches,
        vec![
            (A::ActionDown as i32, 640, 360),
            (A::ActionUp as i32, 640, 360)
        ]
    );
}

/// A raw side-channel connection, for the handshake failures `SideClient` hides.
struct RawSide {
    stream: TcpStream,
    decoder: SideDecoder,
}

impl RawSide {
    async fn connect(addr: SocketAddr) -> RawSide {
        RawSide {
            stream: TcpStream::connect(addr).await.unwrap(),
            decoder: SideDecoder::new(),
        }
    }

    async fn send(&mut self, msg: &SideMsg) {
        let mut bytes = Vec::new();
        encode(msg, &mut bytes);
        self.stream.write_all(&bytes).await.unwrap();
    }

    /// The key closes the connection at once (not after its handshake timeout).
    async fn closed_at_once(&mut self) {
        let next = timeout(Duration::from_secs(1), self.recv())
            .await
            .expect("the key kept the connection open");
        assert_eq!(next, None);
    }

    /// The next message, or `None` once the key closed the connection.
    async fn recv(&mut self) -> Option<SideMsg> {
        let mut buf = [0u8; 4096];
        loop {
            if let Some(msg) = self.decoder.next().unwrap() {
                return Some(msg);
            }
            let n = timeout(WAIT, self.stream.read(&mut buf))
                .await
                .expect("side read timed out")
                .unwrap_or(0);
            if n == 0 {
                return None;
            }
            self.decoder.push(&buf[..n]);
        }
    }
}

fn hello() -> SideMsg {
    SideMsg::Hello {
        version: SIDE_VERSION,
        client: "raw".into(),
    }
}

/// Waits until `log` is (or is no longer) listened to.
async fn listened(log: &KeyLog, want: bool) {
    let deadline = Instant::now() + WAIT;
    while log.listened() != want {
        assert!(
            Instant::now() < deadline,
            "the key log never became listened={want}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_key_log_reaches_the_companion_only_while_asked() {
    // The companion's debug page: what the key kept (its black box) and what it logs now,
    // read on the phone without taking the key out of the car.
    let log = KeyLog::new(|| "[    1.000] the black box's older lines\n".to_owned());
    let rig = rig_logged(log.clone()).await;
    let (mut side, _) = rig.side_connects().await;
    assert!(!log.listened(), "nobody asked: nothing is gathered");

    side.send(&SideMsg::Control(ControlCode::KeyLogOn))
        .await
        .unwrap();
    let kept = side_until(&mut side, "the black box", |m| {
        matches!(m, SideMsg::KeyLog { .. })
    })
    .await;
    assert_eq!(
        kept,
        SideMsg::KeyLog {
            text: "[    1.000] the black box's older lines\n".into()
        }
    );
    listened(&log, true).await;
    log.line("[    3.000] a line now".into());
    let now = side_until(&mut side, "a line as it comes", |m| {
        matches!(m, SideMsg::KeyLog { .. })
    })
    .await;
    assert_eq!(
        now,
        SideMsg::KeyLog {
            text: "[    3.000] a line now\n".into()
        }
    );

    side.send(&SideMsg::Control(ControlCode::KeyLogOff))
        .await
        .unwrap();
    listened(&log, false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn passthrough_reaches_the_car() {
    let mut rig = rig(config()).await;
    let _phone = rig.phone_joins().await;
    let started = rig
        .car_until("video start", |e| matches!(e, HuEvent::VideoStarted { .. }))
        .await;
    assert_eq!(
        started,
        HuEvent::VideoStarted {
            width: 1280,
            height: 720,
            fps: 60
        }
    );
    rig.car_gets_the_clip().await;
    rig.car_quits().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn car_touch_reaches_the_phone() {
    let mut rig = rig(config()).await;
    let phone = rig.phone_joins().await;
    rig.car_gets_the_clip().await;
    rig.touch(TouchAction::Down).await;
    rig.touch(TouchAction::Up).await;
    // The touches travel ahead of the car's bye-bye, which ends the phone's session.
    rig.car_quits().await;
    phone_got_the_touch(phone).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn mirror_from_side_reaches_the_car() {
    let mut rig = rig(config()).await;
    let mut side = rig.mirroring().await;
    for n in 1..=4 {
        side.send(&side_video(false, false, &side_p(n)))
            .await
            .unwrap();
    }
    for n in 1..=4 {
        assert_eq!(rig.car_frame().await, (false, side_p(n)));
    }
    rig.agent_until("mirror mode", |e| *e == AgentEvent::Mode(Mode::Mirror))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn car_touch_reaches_side_in_mirror() {
    let mut rig = rig(config()).await;
    let mut side = rig.mirroring().await;
    rig.touch(TouchAction::Down).await;
    rig.touch(TouchAction::Up).await;
    let at_center = vec![Pointer {
        id: 0,
        x: 640,
        y: 360,
    }];
    for kind in [TouchKind::Down, TouchKind::Up] {
        let touch = side_until(&mut side, "a touch", |m| matches!(m, SideMsg::Touch { .. })).await;
        let SideMsg::Touch {
            kind: got,
            pointers,
            ..
        } = touch
        else {
            unreachable!()
        };
        assert_eq!((got, &pointers), (kind, &at_center));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn driving_pauses_mirror() {
    let mut rig = rig(config()).await;
    let mut side = rig.mirroring().await;
    rig.car_command(HuCommand::SetDriving(true)).await;
    let status = side_until(&mut side, "mirror forbidden", |m| {
        matches!(
            m,
            SideMsg::Status {
                mirror_allowed: false,
                ..
            }
        )
    })
    .await;
    assert!(matches!(
        status,
        SideMsg::Status {
            mode: Mode::PausedDriving,
            driving: true,
            ..
        }
    ));
    rig.car_config("the paused screen", &screen_config(PAUSED))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn passenger_mode_keeps_mirror() {
    let mut rig = rig(passenger()).await;
    let mut side = rig.mirroring().await;
    rig.car_command(HuCommand::SetDriving(true)).await;
    let status = side_until(&mut side, "driving", |m| {
        matches!(m, SideMsg::Status { driving: true, .. })
    })
    .await;
    assert!(matches!(
        status,
        SideMsg::Status {
            mode: Mode::Mirror,
            mirror_allowed: true,
            ..
        }
    ));
    // The mirror keeps going: the next thing the car shows is the side's next frame.
    side.send(&side_video(false, false, &side_p(1)))
        .await
        .unwrap();
    assert_eq!(rig.car_frame().await, (false, side_p(1)));
}

#[tokio::test(flavor = "multi_thread")]
async fn side_drop_returns_to_phone_video() {
    let mut rig = rig(config()).await;
    let _phone = rig.phone_joins().await;
    rig.car_gets_the_clip().await;
    let side = rig.mirroring().await;
    drop(side);
    let dropped = Instant::now();
    rig.car_config("the phone's codec configuration again", &clip()[0])
        .await;
    assert!(
        dropped.elapsed() < Duration::from_secs(1),
        "back to the phone after {:?}",
        dropped.elapsed()
    );
    rig.agent_until("normal mode", |e| *e == AgentEvent::Mode(Mode::Normal))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn phone_drop_keeps_car_and_accepts_new_phone() {
    let mut rig = rig(config()).await;
    let first = rig.phone_joins().await;
    rig.car_gets_the_clip().await;

    // The phone drops off mid-session.
    first.abort();
    let dropped = Instant::now();
    rig.car_config("the waiting screen", &screen_config(WAITING))
        .await;
    assert!(
        dropped.elapsed() < Duration::from_secs(1),
        "waiting screen after {:?}",
        dropped.elapsed()
    );
    rig.agent_until("phone gone", |e| *e == AgentEvent::PhoneDisconnected)
        .await;
    assert!(!rig.car.is_finished(), "the car link stays up");

    // A new phone connection works.
    let _second = rig.phone_joins().await;
    rig.car_gets_the_clip().await;
    assert!(!rig.car.is_finished());
    rig.car_quits().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn new_phone_replaces_a_silent_one() {
    let mut rig = rig(config()).await;
    let mut silent = rig.silent_phone().await;

    // The phone reconnects: once the new connection has authenticated, it wins.
    let second = rig.phone_joins().await;
    rig.agent_until("the silent phone let go", |e| {
        *e == AgentEvent::PhoneDisconnected
    })
    .await;
    rig.car_gets_the_clip().await;

    // The silent phone's stream is closed.
    let closed = timeout(Duration::from_secs(1), async {
        let mut buf = [0u8; 4096];
        while silent.read(&mut buf).await.is_ok_and(|n| n > 0) {}
    })
    .await;
    assert!(closed.is_ok(), "the silent phone's stream was left open");

    // The new phone owns the car's input.
    rig.touch(TouchAction::Down).await;
    rig.touch(TouchAction::Up).await;
    rig.car_quits().await;
    phone_got_the_touch(second).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_token_is_rejected() {
    let rig = rig(config()).await;
    let refused = timeout(WAIT, SideClient::connect(rig.side, b"not the token", "e2e"))
        .await
        .expect("handshake timed out");
    assert!(
        matches!(&refused, Err(SideNetError::Rejected(reason)) if reason == "bad token"),
        "{refused:?}"
    );

    // The key closes the connection after the Reject.
    let mut raw = RawSide::connect(rig.side).await;
    raw.send(&hello()).await;
    assert!(matches!(raw.recv().await, Some(SideMsg::Challenge { .. })));
    raw.send(&SideMsg::Auth { mac: [0; 32] }).await;
    assert_eq!(
        raw.recv().await,
        Some(SideMsg::Reject {
            reason: "bad token".into()
        })
    );
    raw.closed_at_once().await;

    // A rejected client does not hold the slot.
    rig.side_connects().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_version_is_rejected() {
    let rig = rig(config()).await;
    let mut raw = RawSide::connect(rig.side).await;
    raw.send(&SideMsg::Hello {
        version: SIDE_VERSION + 1,
        client: "future".into(),
    })
    .await;
    assert!(matches!(raw.recv().await, Some(SideMsg::Reject { .. })));
    raw.closed_at_once().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn unauthenticated_connection_does_not_end_the_live_phone() {
    let mut rig = rig(config()).await;
    let phone = rig.phone_joins().await;
    rig.car_gets_the_clip().await;

    // A connection that never gets through its handshake (a stray client, or a reconnect
    // that stalls) waits beside the live phone. The agent's version request shows that it
    // took the connection on.
    let (mut stray, agent_io) = tokio::io::duplex(1 << 16);
    rig.phones.send(Box::new(agent_io)).await.unwrap();
    let mut buf = [0u8; 1024];
    let n = timeout(WAIT, stray.read(&mut buf)).await.unwrap().unwrap();
    assert!(n > 0, "the agent starts every connection's handshake");
    while let Ok(e) = rig.agent_events.try_recv() {
        assert_ne!(
            e,
            AgentEvent::PhoneDisconnected,
            "the live phone was let go"
        );
    }

    // A newer pending connection replaces the older pending one, not the live phone.
    let (mut stray2, agent_io) = tokio::io::duplex(1 << 16);
    rig.phones.send(Box::new(agent_io)).await.unwrap();
    let n = timeout(WAIT, stray2.read(&mut buf)).await.unwrap().unwrap();
    assert!(n > 0);
    let closed = timeout(Duration::from_secs(1), stray.read(&mut buf)).await;
    assert!(
        matches!(closed, Ok(Ok(0))),
        "the older pending connection is closed"
    );

    // The live phone still owns the car's input.
    rig.touch(TouchAction::Down).await;
    rig.touch(TouchAction::Up).await;
    rig.car_quits().await;
    phone_got_the_touch(phone).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn silent_phone_is_dropped_and_waiting_screen_shows() {
    let mut rig = rig_with(config(), short_silence()).await;
    let (_phone, frozen) = rig.freezable_phone_joins().await;
    rig.car_gets_the_clip().await;

    // The phone drops off Wi-Fi: its connection stays open but nothing arrives any more,
    // not even the answers to the agent's pings.
    frozen.store(true, Ordering::SeqCst);
    let quiet = Instant::now();
    rig.car_config("the waiting screen", &screen_config(WAITING))
        .await;
    assert!(
        quiet.elapsed() < Duration::from_secs(5),
        "waiting screen after {:?}",
        quiet.elapsed()
    );
    rig.agent_until("phone gone", |e| *e == AgentEvent::PhoneDisconnected)
        .await;
    assert!(!rig.car.is_finished(), "the car link stays up");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_car_link_that_stops_draining_does_not_silence_the_rest() {
    // A radio behind a car USB hub can drain the picture slower than it comes. An agent that
    // waited on the car would answer nobody else: the companion would call the key lost every
    // 5 s and the key's session would end. The car's writes must hold back only the car.
    let hold = Arc::new(Hold::default());
    let rig = rig_held(config(), Timing::default(), Arc::clone(&hold)).await;
    let (mut side, _) = rig.side_connects().await;
    hold.hold(true);
    // The agent pings the car every second: those writes wait, the companion's answers do not.
    for n in 1..=4u64 {
        side.send(&SideMsg::Ping(n)).await.unwrap();
        let pong = timeout(Duration::from_secs(1), async {
            loop {
                if let SideMsg::Pong(v) = side.recv().await.unwrap() {
                    break v;
                }
            }
        })
        .await
        .expect("the key answers the companion while the car is not draining");
        assert_eq!(pong, n);
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    // Drained again, the car gets what waited, in order, and the session goes on to its end.
    hold.hold(false);
    rig.car_quits().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_car_that_leaves_codec_configs_unacked_keeps_getting_the_picture() {
    // Some radios acknowledge a stream's frames but not its codec configuration. Counting every
    // configuration against the car's window (4) would make each switch between Android Auto
    // and the mirror cost a slot for good: after a few the picture freezes, and the radio drops
    // Android Auto.
    let mut car = generic_car();
    car.flow.ack_codec_config = false;
    let mut rig = rig_car(config(), Timing::default(), Arc::new(Hold::default()), car).await;
    let _phone = rig.phone_joins().await;
    rig.car_gets_the_clip().await;
    let mut side = rig.mirroring().await;
    for round in 1..=4 {
        side.send(&SideMsg::Control(ControlCode::StopMirror))
            .await
            .unwrap();
        rig.car_config("the phone's codec configuration again", &clip()[0])
            .await;
        for msg in [
            SideMsg::Control(ControlCode::StartMirror),
            side_video(true, false, SIDE_CONFIG),
            side_video(false, true, SIDE_IDR),
        ] {
            side.send(&msg).await.unwrap();
        }
        rig.car_config("the side's codec configuration again", SIDE_CONFIG)
            .await;
        // The agent may send the stored configuration again first: the frame is what counts.
        let frame = loop {
            let f = rig.car_frame().await;
            if !f.0 {
                break f;
            }
        };
        assert_eq!(
            frame,
            (false, SIDE_IDR.to_vec()),
            "the mirror's keyframe after switch {round}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn silent_side_is_dropped_and_mirror_ends() {
    let mut rig = rig_with(config(), short_silence()).await;
    let _phone = rig.phone_joins().await;
    rig.car_gets_the_clip().await;
    let mut side = rig.mirroring().await;

    // The companion goes quiet without closing (Wi-Fi gone): no video, no ping. The car
    // returns to the phone's Android Auto.
    let quiet = Instant::now();
    rig.car_config("the phone's codec configuration again", &clip()[0])
        .await;
    let after = quiet.elapsed();
    assert!(
        after >= Duration::from_secs(1) && after < Duration::from_secs(5),
        "back to the phone after {after:?}"
    );
    rig.agent_until("normal mode", |e| *e == AgentEvent::Mode(Mode::Normal))
        .await;
    side_closed(&mut side).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn authenticated_side_replaces_a_silent_one() {
    let mut rig = rig(config()).await;
    let _phone = rig.phone_joins().await;
    rig.car_gets_the_clip().await;
    let mut first = rig.mirroring().await;

    // A connection that has not authenticated does not take the slot.
    let mut raw = RawSide::connect(rig.side).await;
    raw.send(&hello()).await;
    assert!(matches!(raw.recv().await, Some(SideMsg::Challenge { .. })));
    first.send(&SideMsg::Ping(1)).await.unwrap();
    side_until(&mut first, "the pong", |m| *m == SideMsg::Pong(1)).await;

    // The companion reconnects after a Wi-Fi drop that left the old connection open: the
    // new, authenticated connection wins and the old one is closed.
    let (_second, offer) = rig.side_connects().await;
    assert_eq!((offer.width, offer.height), (1280, 720));
    side_closed(&mut first).await;
    // Mirror ended with the old companion: the car is back on the phone.
    rig.car_config("the phone's codec configuration again", &clip()[0])
        .await;
    rig.agent_until("normal mode", |e| *e == AgentEvent::Mode(Mode::Normal))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn car_loss_ends_the_agent() {
    let mut rig = rig(config()).await;
    rig.car_until("video start", |e| matches!(e, HuEvent::VideoStarted { .. }))
        .await;
    rig.car.abort();
    let agent = timeout(WAIT, rig.agent).await.expect("agent did not end");
    assert!(matches!(agent.unwrap(), Ok(AgentEnd::CarDisconnected)));
}

#[tokio::test]
async fn empty_token_is_refused() {
    let (hu_tls, _) = test_tls_pair();
    let (_car, agent_car_io) = tokio::io::duplex(1 << 16);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (_phones, phones_rx) = mpsc::channel(1);
    let (events, _events_rx) = mpsc::channel(1);
    let setup = AgentSetup {
        config: config(),
        car_tls: car_material(),
        phone_tls: hu_tls,
        token: Vec::new(),
        screens: screens(),
        timing: Timing::default(),
        key_log: None,
    };
    let end = timeout(
        WAIT,
        run_agent(
            Box::new(agent_car_io),
            phones_rx,
            Some(listener),
            setup,
            events,
        ),
    )
    .await
    .expect("run_agent did not return");
    assert!(
        matches!(&end, Err(AgentError::Io(e)) if e.kind() == std::io::ErrorKind::InvalidInput),
        "{end:?}"
    );
}

/// A car that starts over in the middle of a session (its head unit restarted while the key
/// stayed powered) sends a fresh version request: the agent ends the session at once, so the
/// car reconnects cleanly, instead of answering it with the old session's encrypted traffic.
#[tokio::test]
async fn car_that_starts_over_ends_the_session() {
    let (hu_tls, _) = test_tls_pair();
    let (mut car_io, agent_car_io) = tokio::io::duplex(1 << 20);
    let (_phones, phones_rx) = mpsc::channel(4);
    let (agent_tx, _agent_events) = mpsc::channel(1024);
    let setup = AgentSetup {
        config: config(),
        car_tls: car_material(),
        phone_tls: hu_tls.clone(),
        token: TOKEN.to_vec(),
        screens: screens(),
        timing: Timing::default(),
        key_log: None,
    };
    let agent = tokio::spawn(run_agent(
        Box::new(agent_car_io),
        phones_rx,
        None,
        setup,
        agent_tx,
    ));

    // The car's own handshake, by hand.
    let mut link = Link::headunit(
        TlsSession::new(Role::HeadUnit, hu_tls.clone()).unwrap(),
        (1, 1),
    );
    car_io.write_all(&link.start().unwrap()).await.unwrap();
    let mut buf = vec![0u8; 1 << 16];
    let deadline = Instant::now() + WAIT;
    while !link.is_authenticated() {
        let n = tokio::time::timeout_at(deadline, car_io.read(&mut buf))
            .await
            .expect("the car's handshake timed out")
            .unwrap();
        assert!(n > 0, "the agent closed the car link during the handshake");
        link.receive(&buf[..n]).unwrap();
        let out = link.take_outgoing();
        if !out.is_empty() {
            car_io.write_all(&out).await.unwrap();
        }
    }

    // The head unit restarts: a fresh link says hello on the same stream.
    let mut fresh = Link::headunit(TlsSession::new(Role::HeadUnit, hu_tls).unwrap(), (1, 1));
    car_io.write_all(&fresh.start().unwrap()).await.unwrap();
    let end = timeout(WAIT, agent)
        .await
        .expect("the agent kept the old session")
        .unwrap();
    assert!(matches!(end, Ok(AgentEnd::CarRestarted)), "{end:?}");
}

// The relay (relay = true, as on a key): the car talks to the phone's own session.

fn relay_config() -> AgentConfig {
    AgentConfig {
        relay: true,
        ..config()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn relay_passthrough_reaches_the_car() {
    let mut rig = rig(relay_config()).await;
    let _phone = rig.phone_joins().await;
    rig.car_until("video start", |e| matches!(e, HuEvent::VideoStarted { .. }))
        .await;
    rig.car_gets_the_clip().await;
    rig.car_quits().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn relay_car_touch_reaches_the_phone() {
    let mut rig = rig(relay_config()).await;
    let phone = rig.phone_joins().await;
    rig.car_gets_the_clip().await;
    rig.touch(TouchAction::Down).await;
    rig.touch(TouchAction::Up).await;
    rig.car_quits().await;
    phone_got_the_touch(phone).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_phone_ends_the_relayed_session() {
    let mut rig = rig(relay_config()).await;
    let _first = rig.phone_joins().await;
    rig.car_gets_the_clip().await;
    let _second = rig.phone_joins().await;
    let agent = timeout(WAIT, rig.agent).await.expect("agent did not end");
    assert!(
        matches!(agent.unwrap(), Ok(AgentEnd::PhoneGone)),
        "the car's session was the first phone's"
    );
}

/// The relay's full screen: the phone's session first (the car's video is the phone's), then
/// the companion's picture into it.
async fn relay_mirroring(rig: &mut Rig) -> (Phone, SideClient) {
    let phone = rig.phone_joins().await;
    rig.car_gets_the_clip().await;
    let side = rig.mirroring().await;
    (phone, side)
}

#[tokio::test(flavor = "multi_thread")]
async fn relay_mirror_from_side_reaches_the_car() {
    let mut rig = rig(relay_config()).await;
    let (_phone, mut side) = relay_mirroring(&mut rig).await;
    for n in 1..=4 {
        side.send(&side_video(false, false, &side_p(n)))
            .await
            .unwrap();
    }
    for n in 1..=4 {
        assert_eq!(rig.car_frame().await, (false, side_p(n)));
    }
    rig.agent_until("mirror mode", |e| *e == AgentEvent::Mode(Mode::Mirror))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn relay_driving_ends_full_screen() {
    let mut rig = rig(relay_config()).await;
    let (_phone, mut side) = relay_mirroring(&mut rig).await;
    rig.car_command(HuCommand::SetDriving(true)).await;
    let status = side_until(&mut side, "mirror forbidden", |m| {
        matches!(
            m,
            SideMsg::Status {
                mirror_allowed: false,
                ..
            }
        )
    })
    .await;
    assert!(matches!(
        status,
        SideMsg::Status {
            mode: Mode::Normal,
            driving: true,
            ..
        }
    ));
    // Android Auto is back: the phone answers its focus with its picture.
    rig.car_config("the phone's codec configuration again", &clip()[0])
        .await;
}
