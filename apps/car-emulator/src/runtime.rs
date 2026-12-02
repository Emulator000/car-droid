//! The backend: a tokio thread that watches USB, applies device consent, switches devices
//! to accessory mode and runs head-unit sessions. Talks to the UI through channels.

use std::path::PathBuf;
use std::sync::mpsc as std_mpsc;
use std::time::Duration;

use cardroid_headunit::events::{HuCommand, HuEvent};
use cardroid_headunit::headunit::HeadUnit;
use cardroid_headunit::profile::CarProfile;
use cardroid_headunit::session::{EndReason, SessionTiming, WireRecord, run_session_with_tap};

use crate::capture::Capture;
use crate::video_worker::VideoJob;
use cardroid_protocol::link::Link;
use cardroid_protocol::tls::{Role, TlsMaterial, TlsSession};
use cardroid_usb::aoa::{AoaIdentity, probe_aoa, switch_to_accessory, wait_for_accessory};
use cardroid_usb::candidate::{DeviceSummary, is_accessory};
use cardroid_usb::choose::{Choice, choose_excluding};
use cardroid_usb::known::KnownDevices;
use cardroid_usb::profile::{Quirks, builtin_device_profiles, profile_for};
use cardroid_usb::selector::DeviceSelector;
use cardroid_usb::transport::open_accessory;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::sync::mpsc;

/// Messages from the backend to the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiMsg {
    /// Candidate devices changed.
    Candidates(Vec<DeviceSummary>),
    /// Connecting to a device.
    Connecting(String),
    /// A session runs on this device.
    Connected(String),
    /// Something happened in the session.
    Event(HuEvent),
    /// The session ended.
    Ended {
        /// Device label.
        device: String,
        /// Why.
        reason: String,
    },
    /// The emulated car changed (another screen or frame rate): the next session is this one.
    Car(Box<CarProfile>),
}

/// A change of the emulated car, from the F1 panel or the control pipe. Android Auto learns the
/// screen and frame rate only when its session starts, so a running session ends and a new one
/// starts with the new car (with a key, after a reset of its USB port, as a replug would).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CarSwitch {
    /// Another built-in car profile (its screen, density and frame rate).
    Screen(String),
    /// The same screen at another frame rate (30 or 60).
    Fps(u8),
}

/// The car after `switch`, or why it cannot be.
pub fn switched_car(current: &CarProfile, switch: &CarSwitch) -> Result<CarProfile, String> {
    match switch {
        CarSwitch::Screen(name) => {
            CarProfile::builtin(name).ok_or_else(|| format!("no built-in car `{name}`"))
        }
        CarSwitch::Fps(fps @ (30 | 60)) => {
            let mut car = current.clone();
            car.display.fps = *fps;
            Ok(car)
        }
        CarSwitch::Fps(other) => Err(format!("{other} fps: Android Auto knows 30 and 60")),
    }
}

/// The built-in screens on offer, from small to big: each profile's name and a short label
/// (the density added where two share a size).
pub fn screens() -> Vec<(String, String)> {
    let mut cars: Vec<CarProfile> = CarProfile::builtin_names()
        .filter_map(CarProfile::builtin)
        .collect();
    cars.sort_by_key(|c| {
        let (w, h) = c.display.resolution.size();
        (w * h, c.display.density)
    });
    cars.iter()
        .map(|c| {
            let (w, h) = c.display.resolution.size();
            let shared = cars
                .iter()
                .filter(|o| o.display.resolution == c.display.resolution)
                .count()
                > 1;
            let label = if shared {
                format!("{w}×{h} · {}", c.display.density)
            } else {
                format!("{w}×{h}")
            };
            (c.name.clone(), label)
        })
        .collect()
}

/// Commands from the UI to the backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackendCmd {
    /// The user picked this device (consent): remember it and connect.
    Connect(DeviceSummary),
    /// Forward to the running session.
    Hu(HuCommand),
    /// Emulate another car: a running session ends and starts again with it.
    SwitchCar(CarSwitch),
    /// Stop everything.
    Shutdown,
}

/// Backend settings.
#[derive(Debug, Clone)]
pub struct BackendConfig {
    /// The emulated car.
    pub car: CarProfile,
    /// `--device`, if given.
    pub selector: Option<DeviceSelector>,
    /// `--tcp`, if given: connect to this `host:port` instead of scanning USB.
    pub tcp: Option<String>,
    /// Directory with `hu_cert.pem` / `hu_key.pem`.
    pub certs_dir: PathBuf,
    /// Consent store path.
    pub known_path: PathBuf,
    /// Save each session (video + message log) under this directory.
    pub capture: Option<PathBuf>,
    /// Where video access units go (decoded off the UI thread, with backpressure).
    pub video: std::sync::mpsc::SyncSender<VideoJob>,
    /// `--link-kbps`: read a USB key no faster than this, as a car's port may.
    pub link_kbps: Option<u32>,
    /// `--handshake-delay-ms`: start Android Auto's handshake this late, as a slow radio does.
    pub handshake_delay_ms: Option<u64>,
    /// `--strict-usb`: drop the session at the first USB transfer that is not one whole frame.
    pub strict_usb: bool,
}

/// Sends commands to the backend from any thread.
#[derive(Debug, Clone)]
pub struct BackendSender(mpsc::UnboundedSender<BackendCmd>);

impl BackendSender {
    /// Sends a command (ignored once the backend stopped).
    pub fn send(&self, cmd: BackendCmd) {
        let _ = self.0.send(cmd);
    }
}

/// Handle to the backend thread.
#[derive(Debug)]
pub struct Backend {
    cmd_tx: mpsc::UnboundedSender<BackendCmd>,
    ui_rx: std_mpsc::Receiver<UiMsg>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Backend {
    /// Starts the backend thread.
    pub fn start(cfg: BackendConfig) -> Backend {
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (ui_tx, ui_rx) = std_mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("cardroid-backend".into())
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_multi_thread()
                    .enable_all()
                    .build()
                    .expect("tokio runtime");
                rt.block_on(backend_main(cfg, cmd_rx, ui_tx));
            })
            .expect("spawn backend thread");
        Backend {
            cmd_tx,
            ui_rx,
            thread: Some(thread),
        }
    }

    /// Sends a command (ignored once the backend stopped).
    pub fn send(&self, cmd: BackendCmd) {
        let _ = self.cmd_tx.send(cmd);
    }

    /// A handle that sends commands from another thread (the control pipe).
    pub fn sender(&self) -> BackendSender {
        BackendSender(self.cmd_tx.clone())
    }

    /// Next message for the UI, if any.
    pub fn try_recv(&self) -> Option<UiMsg> {
        self.ui_rx.try_recv().ok()
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        let _ = self.cmd_tx.send(BackendCmd::Shutdown);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Running {
    device: DeviceSummary,
    hu_tx: mpsc::Sender<HuCommand>,
    handle: tokio::task::JoinHandle<(String, Result<EndReason, String>)>,
}

async fn backend_main(
    mut cfg: BackendConfig,
    mut cmd_rx: mpsc::UnboundedReceiver<BackendCmd>,
    ui_tx: std_mpsc::Sender<UiMsg>,
) {
    if let Some(addr) = cfg.tcp.clone() {
        tcp_main(cfg, addr, cmd_rx, ui_tx).await;
        return;
    }
    let mut known = KnownDevices::load(&cfg.known_path).unwrap_or_default();
    let mut running: Option<Running> = None;
    // Devices whose session the user ended: offered, never reconnected on their own.
    let mut excluded: Vec<String> = Vec::new();
    let mut last_candidates: Option<Vec<DeviceSummary>> = None;
    let mut next_attempt = tokio::time::Instant::now();
    let mut tick = tokio::time::interval(Duration::from_millis(500));
    // The device whose session ends for another car: it starts again with the new one.
    let mut restart: Option<DeviceSummary> = None;
    loop {
        tokio::select! {
            cmd = cmd_rx.recv() => match cmd {
                None | Some(BackendCmd::Shutdown) => {
                    if let Some(r) = running.take() {
                        let _ = r.hu_tx.send(HuCommand::Quit).await;
                        let _ = tokio::time::timeout(Duration::from_secs(1), r.handle).await;
                    }
                    return;
                }
                Some(BackendCmd::Connect(d)) => {
                    excluded.retain(|k| *k != d.identity_key());
                    known.remember(&d.identity_key());
                    if let Err(e) = known.save(&cfg.known_path) {
                        tracing::warn!(error = %e, "cannot save known devices");
                    }
                    if running.is_none() {
                        running = Some(start(&cfg, d, ui_tx.clone()));
                    }
                }
                Some(BackendCmd::Hu(c)) => {
                    if let Some(r) = &running {
                        let _ = r.hu_tx.try_send(c);
                    }
                }
                Some(BackendCmd::SwitchCar(sw)) => {
                    if let Some(car) = switch_to(&mut cfg, &sw, &ui_tx)
                        && let Some(r) = &running
                    {
                        tracing::info!(car = %car, "the session starts again with the new car");
                        restart = Some(r.device.clone());
                        let _ = r.hu_tx.try_send(HuCommand::Quit);
                    }
                }
            },
            joined = async { (&mut running.as_mut().expect("guarded").handle).await }, if running.is_some() => {
                let ended = running.take().expect("guarded");
                let (device, result) = joined.unwrap_or_else(|e| ("?".into(), Err(format!("session task failed: {e}"))));
                let quirks = profile_for(&ended.device, &builtin_device_profiles()).quirks;
                let again = restart.take().filter(|d| d.identity_key() == ended.device.identity_key());
                if matches!(result, Ok(EndReason::Quit)) && again.is_none() {
                    excluded.push(ended.device.identity_key());
                }
                let (reason, backoff) = match result {
                    Ok(end) => (end_text(end).to_string(), Duration::from_millis(quirks.reprobe_backoff_ms)),
                    Err(e) => (e, Duration::from_secs(5)),
                };
                tracing::info!(%device, %reason, "session ended");
                let _ = ui_tx.send(UiMsg::Ended { device, reason });
                next_attempt = tokio::time::Instant::now() + backoff;
                last_candidates = None;
                if let Some(d) = again {
                    // A device that stays in accessory mode once its session ended gets its port
                    // reset, as a replug; one that left by itself (a key does) is let be.
                    tokio::time::sleep(RESTART_SETTLE).await;
                    reset_if_still_accessory(&d).await;
                    next_attempt = tokio::time::Instant::now() + RESTART_SETTLE;
                }
            }
            _ = tick.tick() => {
                if running.is_some() {
                    continue;
                }
                let candidates = cardroid_usb::list_candidates().await;
                if last_candidates.as_ref() != Some(&candidates) {
                    let _ = ui_tx.send(UiMsg::Candidates(candidates.clone()));
                    last_candidates = Some(candidates.clone());
                }
                if tokio::time::Instant::now() >= next_attempt
                    && let Choice::Connect(d) = choose_excluding(&candidates, cfg.selector.as_ref(), &known, &excluded)
                {
                    running = Some(start(&cfg, d, ui_tx.clone()));
                }
            }
        }
    }
}

/// How long a device gets to come back after its port was reset.
const RESTART_SETTLE: Duration = Duration::from_millis(1500);

/// Applies `switch` to the backend's car and tells the UI; the new car's name, or `None` (and a
/// warning) when it cannot be.
fn switch_to(
    cfg: &mut BackendConfig,
    switch: &CarSwitch,
    ui_tx: &std_mpsc::Sender<UiMsg>,
) -> Option<String> {
    match switched_car(&cfg.car, switch) {
        Ok(car) => {
            tracing::info!(car = %car.name, fps = car.display.fps, "emulating another car");
            cfg.car = car.clone();
            let name = car.name.clone();
            let _ = ui_tx.send(UiMsg::Car(Box::new(car)));
            Some(name)
        }
        Err(e) => {
            tracing::warn!("car switch: {e}");
            None
        }
    }
}

/// Resets the USB port of `device`, as unplugging and plugging it in again would, if it is
/// still in accessory mode at its port: a device back in its own mode (or gone) left by itself.
async fn reset_if_still_accessory(device: &DeviceSummary) {
    let info = match nusb::list_devices().await {
        Ok(mut list) => list.find(|i| DeviceSummary::from_info(i).path() == device.path()),
        Err(e) => {
            tracing::warn!(error = %e, "cannot list USB devices to reset one");
            return;
        }
    };
    let Some(info) = info.filter(|i| is_accessory(i.vendor_id(), i.product_id())) else {
        tracing::info!(device = %device.label(), "the device left accessory mode by itself");
        return;
    };
    let result = match info.open().await {
        Ok(d) => d.reset().await,
        Err(e) => Err(e),
    };
    match result {
        Ok(()) => tracing::info!(device = %device.label(), "USB port reset, as a replug"),
        Err(e) if e.kind() == nusb::ErrorKind::Disconnected => {
            tracing::info!(device = %device.label(), "the device left accessory mode by itself");
        }
        Err(e) => {
            tracing::warn!(device = %device.label(), error = %e, "cannot reset the USB port: replug the device")
        }
    }
}

/// How long to wait before connecting to the TCP endpoint again.
const TCP_RETRY: Duration = Duration::from_secs(2);
/// A connection attempt that takes longer than this counts as failed.
const TCP_CONNECT: Duration = Duration::from_secs(5);

/// `--tcp`: connects to the endpoint, runs the session over it and, when the connection fails
/// or ends, connects again after [`TCP_RETRY`]. No USB scanning and no consent store.
async fn tcp_main(
    mut cfg: BackendConfig,
    addr: String,
    mut cmd_rx: mpsc::UnboundedReceiver<BackendCmd>,
    ui_tx: std_mpsc::Sender<UiMsg>,
) {
    type Handle = tokio::task::JoinHandle<Result<EndReason, String>>;
    let mut running: Option<(mpsc::Sender<HuCommand>, Handle)> = None;
    let mut next_attempt = tokio::time::Instant::now();
    loop {
        tokio::select! {
            cmd = cmd_rx.recv() => match cmd {
                None | Some(BackendCmd::Shutdown) => {
                    if let Some((hu_tx, handle)) = running.take() {
                        let _ = hu_tx.send(HuCommand::Quit).await;
                        let _ = tokio::time::timeout(Duration::from_secs(1), handle).await;
                    }
                    return;
                }
                Some(BackendCmd::Hu(c)) => {
                    if let Some((hu_tx, _)) = &running {
                        let _ = hu_tx.try_send(c);
                    }
                }
                Some(BackendCmd::Connect(_)) => {}
                Some(BackendCmd::SwitchCar(sw)) => {
                    // The endpoint is connected again after each session: with the new car.
                    if switch_to(&mut cfg, &sw, &ui_tx).is_some()
                        && let Some((hu_tx, _)) = &running
                    {
                        let _ = hu_tx.try_send(HuCommand::Quit);
                    }
                }
            },
            joined = async { (&mut running.as_mut().expect("guarded").1).await }, if running.is_some() => {
                running = None;
                let result = joined.unwrap_or_else(|e| Err(format!("session task failed: {e}")));
                let (reason, failed) = match result {
                    Ok(end) => (end_text(end).to_string(), false),
                    Err(e) => (e, true),
                };
                if failed {
                    // Every 2 seconds while the agent is away: not worth an info line.
                    tracing::debug!(%addr, %reason, "session failed");
                } else {
                    tracing::info!(%addr, %reason, "session ended");
                }
                let _ = ui_tx.send(UiMsg::Ended { device: addr.clone(), reason });
                next_attempt = tokio::time::Instant::now() + TCP_RETRY;
            }
            _ = tokio::time::sleep_until(next_attempt), if running.is_none() => {
                let (hu_tx, hu_rx) = mpsc::channel(256);
                let handle = tokio::spawn(run_tcp(
                    addr.clone(),
                    cfg.car.clone(),
                    cfg.certs_dir.clone(),
                    cfg.capture.clone(),
                    cfg.video.clone(),
                    hu_rx,
                    ui_tx.clone(),
                ));
                running = Some((hu_tx, handle));
            }
        }
    }
}

async fn run_tcp(
    addr: String,
    car: CarProfile,
    certs: PathBuf,
    capture_dir: Option<PathBuf>,
    video: std::sync::mpsc::SyncSender<VideoJob>,
    hu_rx: mpsc::Receiver<HuCommand>,
    ui_tx: std_mpsc::Sender<UiMsg>,
) -> Result<EndReason, String> {
    let material = TlsMaterial::load_dir(&certs, Role::HeadUnit).map_err(|e| e.to_string())?;
    let stream = tokio::time::timeout(TCP_CONNECT, TcpStream::connect(addr.as_str()))
        .await
        .map_err(|_| format!("cannot connect to {addr}: timed out"))?
        .map_err(|e| format!("cannot connect to {addr}: {e}"))?;
    let _ = stream.set_nodelay(true);
    tracing::info!(%addr, "connected");
    run_io(
        stream,
        material,
        Quirks::default(),
        car,
        capture_dir,
        video,
        hu_rx,
        ui_tx,
        &addr,
    )
    .await
}

fn end_text(end: EndReason) -> &'static str {
    match end {
        EndReason::PhoneByeBye => "the phone ended the session",
        EndReason::Disconnected => "disconnected",
        EndReason::Timeout => "the handshake did not complete in time",
        EndReason::Quit => "session closed",
    }
}

fn start(cfg: &BackendConfig, device: DeviceSummary, ui_tx: std_mpsc::Sender<UiMsg>) -> Running {
    let (hu_tx, hu_rx) = mpsc::channel(256);
    let label = device.label();
    let summary = device.clone();
    let car = cfg.car.clone();
    let certs = cfg.certs_dir.clone();
    let capture = cfg.capture.clone();
    let video = cfg.video.clone();
    let link_kbps = cfg.link_kbps;
    let handshake_delay_ms = cfg.handshake_delay_ms;
    let strict_usb = cfg.strict_usb;
    let handle = tokio::spawn(async move {
        let _ = ui_tx.send(UiMsg::Connecting(label.clone()));
        let result = connect_and_run(
            device,
            car,
            certs,
            capture,
            video,
            hu_rx,
            ui_tx.clone(),
            &label,
            link_kbps,
            handshake_delay_ms,
            strict_usb,
        )
        .await;
        (label, result)
    });
    Running {
        device: summary,
        hu_tx,
        handle,
    }
}

#[allow(clippy::too_many_arguments)]
async fn connect_and_run(
    device: DeviceSummary,
    car: CarProfile,
    certs: PathBuf,
    capture_dir: Option<PathBuf>,
    video: std::sync::mpsc::SyncSender<VideoJob>,
    hu_rx: mpsc::Receiver<HuCommand>,
    ui_tx: std_mpsc::Sender<UiMsg>,
    label: &str,
    link_kbps: Option<u32>,
    handshake_delay_ms: Option<u64>,
    strict_usb: bool,
) -> Result<EndReason, String> {
    let material = TlsMaterial::load_dir(&certs, Role::HeadUnit).map_err(|e| e.to_string())?;
    let quirks = profile_for(&device, &builtin_device_profiles()).quirks;
    let info = nusb::list_devices()
        .await
        .map_err(|e| e.to_string())?
        .find(|i| DeviceSummary::from_info(i).path() == device.path())
        .ok_or("device is gone")?;
    let accessory = if is_accessory(info.vendor_id(), info.product_id()) {
        info
    } else {
        let version = probe_aoa(&info).await.map_err(|e| e.to_string())?;
        if version == 0 {
            return Err("device does not support Android accessory mode".into());
        }
        switch_to_accessory(&info, &AoaIdentity::default())
            .await
            .map_err(|e| e.to_string())?;
        let acc = wait_for_accessory(&device, Duration::from_secs(5))
            .await
            .map_err(|e| e.to_string())?;
        tokio::time::sleep(Duration::from_millis(300)).await;
        acc
    };
    let io = open_accessory(&accessory)
        .await
        .map_err(|e| e.to_string())?
        .strict(strict_usb);
    if strict_usb {
        tracing::info!(
            "strict USB: the session ends at the first transfer that is not one whole frame"
        );
    }
    if let Some(kbps) = link_kbps {
        tracing::info!(kbps, "reading the key at a car's link speed");
    }
    let io = crate::link::Throttled::new(io, link_kbps);
    if let Some(ms) = handshake_delay_ms {
        tracing::info!(ms, "waiting before the handshake, as a slow radio does");
        tokio::time::sleep(Duration::from_millis(ms)).await;
    }
    run_io(
        io,
        material,
        quirks,
        car,
        capture_dir,
        video,
        hu_rx,
        ui_tx,
        label,
    )
    .await
}

/// Runs the head-unit session over any byte stream (an accessory, a TCP connection).
#[allow(clippy::too_many_arguments)]
async fn run_io<T: AsyncRead + AsyncWrite + Unpin + Send>(
    io: T,
    material: TlsMaterial,
    quirks: Quirks,
    car: CarProfile,
    capture_dir: Option<PathBuf>,
    video: std::sync::mpsc::SyncSender<VideoJob>,
    hu_rx: mpsc::Receiver<HuCommand>,
    ui_tx: std_mpsc::Sender<UiMsg>,
    label: &str,
) -> Result<EndReason, String> {
    let _ = ui_tx.send(UiMsg::Connected(label.to_string()));
    let tls = TlsSession::new(Role::HeadUnit, material).map_err(|e| e.to_string())?;
    let link = Link::headunit(tls, (1, 1));
    let capture = match capture_dir {
        Some(dir) => {
            let secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let dir = dir.join(format!("session-{secs}"));
            match Capture::create(&dir) {
                Ok(c) => {
                    tracing::info!(dir = %dir.display(), "capturing session");
                    Some(std::sync::Arc::new(std::sync::Mutex::new(c)))
                }
                Err(e) => {
                    tracing::warn!(error = %e, "cannot create capture directory");
                    None
                }
            }
        }
        None => None,
    };
    let tap = capture.clone().map(|c| {
        Box::new(move |r: WireRecord| {
            if let Ok(mut c) = c.lock() {
                c.message(r.outgoing, r.channel, r.id, r.name, r.len);
            }
        }) as cardroid_headunit::session::WireTap
    });
    // Small on purpose: when the decoder falls behind, the session must stop reading USB
    // soon, so it stops acknowledging frames and the phone slows down.
    let (ev_tx, mut ev_rx) = mpsc::channel(32);
    let forward = {
        let ui_tx = ui_tx.clone();
        tokio::spawn(async move {
            while let Some(e) = ev_rx.recv().await {
                match e {
                    HuEvent::VideoFrame { data, .. } => {
                        if let Some(c) = &capture
                            && let Ok(mut c) = c.lock()
                        {
                            c.video(&data);
                        }
                        // Blocks while the decoder queue is full: that is the backpressure.
                        if tokio::task::block_in_place(|| video.send(VideoJob::Frame(data)))
                            .is_err()
                        {
                            break;
                        }
                    }
                    e => {
                        if matches!(e, HuEvent::VideoStarted { .. }) {
                            let _ = tokio::task::block_in_place(|| video.send(VideoJob::Reset));
                        }
                        if ui_tx.send(UiMsg::Event(e)).is_err() {
                            break;
                        }
                    }
                }
            }
        })
    };
    let timing = SessionTiming {
        settle_before_version: Duration::from_millis(quirks.settle_before_version_ms),
        version_timeout: Duration::from_millis(quirks.version_timeout_ms),
        // A car pings the phone every second: the key's agent answers those itself.
        ping_every: Some(Duration::from_secs(1)),
        ..SessionTiming::default()
    };
    let result = run_session_with_tap(io, link, HeadUnit::new(car), hu_rx, ev_tx, timing, tap)
        .await
        .map_err(|e| format!("protocol error: {e}"));
    let _ = forward.await;
    result
}
