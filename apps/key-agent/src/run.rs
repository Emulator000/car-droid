//! Wires the endpoints to the agent library. Desk mode: one car connection at a time from TCP,
//! phones from TCP or USB. Vendor mode (on a key): the vendor service through the shim's
//! socket, the car on the accessory device. The side channel has its own listener in both.

use std::net::TcpListener as StdListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use cardroid_keyagent::{
    AgentConfig, AgentEnd, AgentEvent, AgentSetup, BoxIo, ScreenSet, Timing, run_agent, screens,
};
use cardroid_protocol::tls::{Role, TlsMaterial};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

#[cfg(target_os = "linux")]
use crate::accessory::Accessory;
use crate::cli::{Args, CarEndpoint, PhoneEndpoint};
use crate::token;
use crate::usb_phone;
#[cfg(target_os = "linux")]
use crate::vendor;
use crate::vendor_cert;
use cardroid_keyagent::keylog::KeyLog;

/// Aborts its task when dropped.
struct AbortOnDrop(JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// What every session is set up from, loaded once at startup.
struct Shared {
    config: AgentConfig,
    certs: PathBuf,
    /// The vendor's `raa.crt`, when the car-facing pair comes from it.
    car_raa: Option<PathBuf>,
    token: Vec<u8>,
    screens: ScreenSet,
    /// Deadlines and silence limits: [`Timing::behind_vendor`] in vendor mode.
    timing: Timing,
    /// The key's log for a companion that asks.
    key_log: Option<KeyLog>,
}

impl Shared {
    /// A session's setup; TLS material is loaded again each time (a session consumes it).
    fn setup(&self) -> Result<AgentSetup> {
        let (car_tls, phone_tls) = load_tls(&self.certs, self.car_raa.as_deref())?;
        Ok(AgentSetup {
            config: self.config.clone(),
            car_tls,
            phone_tls,
            token: self.token.clone(),
            screens: self.screens.clone(),
            timing: self.timing,
            key_log: self.key_log.clone(),
        })
    }
}

/// Runs until the process is stopped or a setup error occurs.
///
/// # Errors
/// Endpoints that do not fit together, missing or unusable files (certificates, token,
/// config) and listeners that cannot bind.
pub async fn run(args: Args, key_log: Option<KeyLog>) -> Result<()> {
    args.validate().map_err(anyhow::Error::msg)?;
    let config = match &args.config {
        Some(path) => AgentConfig::load(path)?,
        None => AgentConfig::default(),
    };
    let certs = args.certs_dir();
    // Load once now so a missing or bad file fails at startup, before anything listens.
    load_tls(&certs, args.car_raa.as_deref())?;
    let token_path = args.token_path();
    let token = token::load_or_create(&token_path)?;
    tracing::info!(
        path = %token_path.display(),
        "pairing token file (the mirror stand-in or the companion app needs this same file)"
    );
    let mut screens = match &args.screens {
        Some(dir) => screens::load_dir(dir),
        None => ScreenSet::new(),
    };
    let filled = crate::defaults::fill_missing(&mut screens);
    tracing::info!(
        custom = screens.len() - filled,
        embedded = filled,
        "key screens ready"
    );
    let side_addr = args.side_addr(&config);
    let side = StdListener::bind(side_addr)
        .with_context(|| format!("cannot listen for the side channel on {side_addr}"))?;
    side.set_nonblocking(true)?;

    let (ev_tx, mut ev_rx) = mpsc::channel::<AgentEvent>(64);
    tokio::spawn(async move {
        let mut vitals = crate::vitals::Vitals::default();
        while let Some(e) = ev_rx.recv().await {
            tracing::info!(event = ?e, "agent");
            // A line a second after the mirror starts: the key's own state beside its video.
            if matches!(e, AgentEvent::CarVideo { .. }) {
                tracing::info!("{}", vitals.line());
            }
        }
    });

    #[cfg_attr(not(target_os = "linux"), allow(unused_mut))]
    let mut shared = Shared {
        config,
        certs,
        car_raa: args.car_raa.clone(),
        token,
        screens,
        timing: Timing::default(),
        key_log,
    };
    match (&args.car, &args.phone) {
        #[cfg(target_os = "linux")]
        (CarEndpoint::Accessory(device), PhoneEndpoint::UnixListen(socket)) => {
            shared.timing = Timing::behind_vendor();
            run_vendor(device, socket, &shared, &side, ev_tx).await
        }
        #[cfg(not(target_os = "linux"))]
        (CarEndpoint::Accessory(_), PhoneEndpoint::UnixListen(_)) => {
            anyhow::bail!(
                "vendor mode (accessory: with unix-listen:) runs only on a key, a Linux system"
            )
        }
        (CarEndpoint::TcpListen(car_addr), phone) => {
            run_desk(*car_addr, phone, &shared, &side, ev_tx).await
        }
        (car, phone) => anyhow::bail!("unsupported endpoints: car {car:?} with phone {phone:?}"),
    }
}

/// Vendor mode: serves the shim's connections with the accessory device as the car.
#[cfg(target_os = "linux")]
async fn run_vendor(
    device: &Path,
    socket: &Path,
    shared: &Shared,
    side: &StdListener,
    events: mpsc::Sender<AgentEvent>,
) -> Result<()> {
    let listener = vendor::bind(socket).with_context(|| {
        format!(
            "cannot listen for the vendor service on {}",
            socket.display()
        )
    })?;
    tracing::info!(
        socket = %socket.display(),
        device = %device.display(),
        "waiting for the vendor service"
    );
    let mut car = Accessory::new(device.to_path_buf());
    let setup = || shared.setup();
    vendor::serve(listener, &mut car, &setup, Some(side), events).await?;
    Ok(())
}

/// Desk mode: one car connection at a time from TCP, phones from TCP or USB.
async fn run_desk(
    car_addr: std::net::SocketAddr,
    phone: &PhoneEndpoint,
    shared: &Shared,
    side: &StdListener,
    events: mpsc::Sender<AgentEvent>,
) -> Result<()> {
    let car_listener = TcpListener::bind(car_addr)
        .await
        .with_context(|| format!("cannot listen for the car on {car_addr}"))?;
    let phone_listener = match phone {
        PhoneEndpoint::TcpListen(addr) => {
            let l = StdListener::bind(addr)
                .with_context(|| format!("cannot listen for phones on {addr}"))?;
            l.set_nonblocking(true)?;
            Some(l)
        }
        PhoneEndpoint::Usb(_) | PhoneEndpoint::UnixListen(_) => None,
    };
    tracing::info!(car = %car_addr, "waiting for the car");

    // What the USB watcher learns (where the phone is, which paths fail) outlives one car.
    let usb_state = Arc::new(Mutex::new(usb_phone::WatchState::default()));
    loop {
        let (stream, peer) = match car_listener.accept().await {
            Ok(x) => x,
            Err(e) => {
                tracing::warn!(error = %e, "car accept failed");
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                continue;
            }
        };
        let _ = stream.set_nodelay(true);
        tracing::info!(%peer, "car connected");
        let setup = shared.setup()?;
        let (phones_tx, phones_rx) = mpsc::channel::<BoxIo>(2);
        let _sources =
            start_phone_source(phone, phone_listener.as_ref(), phones_tx, usb_state.clone())?;
        let side = TcpListener::from_std(side.try_clone()?)?;
        let car: BoxIo = Box::new(stream);
        match run_agent(car, phones_rx, Some(side), setup, events.clone()).await {
            Ok(AgentEnd::CarByeBye) => tracing::info!("the car said bye-bye"),
            Ok(AgentEnd::CarDisconnected) => tracing::info!("the car disconnected"),
            Ok(AgentEnd::CarRestarted) => tracing::info!("the car started over"),
            Ok(AgentEnd::PhoneGone) => tracing::info!("the phone's session ended"),
            Err(e) => tracing::warn!(error = %e, "the agent run failed"),
        }
        tracing::info!("waiting for the car");
    }
}

/// The material the agent presents to the car (phone role): from the vendor's `raa.crt`
/// container when `raa` names one, otherwise `md_cert.pem`/`md_key.pem` in `certs`.
///
/// # Errors
/// A missing or unusable file, named in the message.
pub fn car_material(certs: &Path, raa: Option<&Path>) -> Result<TlsMaterial> {
    let Some(raa) = raa else {
        return TlsMaterial::load_dir(certs, Role::Phone).with_context(|| {
            format!(
                "TLS material toward the car (md_cert.pem/md_key.pem) in {}",
                certs.display()
            )
        });
    };
    let from_container = || -> Result<TlsMaterial> {
        let bytes = std::fs::read(raa)?;
        Ok(vendor_cert::decode_raa(&bytes)?.to_tls_material()?)
    };
    from_container().with_context(|| {
        format!(
            "TLS material toward the car from the vendor container {}",
            raa.display()
        )
    })
}

/// Material toward the car (phone role) and toward the phone (head-unit role).
fn load_tls(dir: &Path, raa: Option<&Path>) -> Result<(TlsMaterial, TlsMaterial)> {
    let car = car_material(dir, raa)?;
    let phone = TlsMaterial::load_dir(dir, Role::HeadUnit).with_context(|| {
        format!(
            "TLS material toward the phone (hu_cert.pem/hu_key.pem) in {}",
            dir.display()
        )
    })?;
    Ok((car, phone))
}

fn start_phone_source(
    endpoint: &PhoneEndpoint,
    listener: Option<&StdListener>,
    phones: mpsc::Sender<BoxIo>,
    usb_state: Arc<Mutex<usb_phone::WatchState>>,
) -> Result<AbortOnDrop> {
    let task = match endpoint {
        PhoneEndpoint::Usb(selector) => {
            tokio::spawn(usb_phone::watch(selector.clone(), phones, usb_state))
        }
        PhoneEndpoint::TcpListen(_) => {
            let std = listener.context("phone listener missing")?.try_clone()?;
            let listener = TcpListener::from_std(std)?;
            tokio::spawn(accept_phones(listener, phones))
        }
        PhoneEndpoint::UnixListen(_) => {
            anyhow::bail!("unix-listen: phones exist only in vendor mode")
        }
    };
    Ok(AbortOnDrop(task))
}

async fn accept_phones(listener: TcpListener, phones: mpsc::Sender<BoxIo>) {
    loop {
        match listener.accept().await {
            Ok((stream, peer)) => {
                let _ = stream.set_nodelay(true);
                tracing::info!(%peer, "phone connected over TCP");
                if phones.send(Box::new(stream)).await.is_err() {
                    return;
                }
            }
            Err(e) => {
                tracing::warn!(error = %e, "phone accept failed");
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            }
        }
    }
}
