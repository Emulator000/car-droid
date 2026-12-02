// Linux only: what runs on a key (vendor mode, the shim, the supervisor).
#![cfg(target_os = "linux")]
//! Vendor mode: the vendor service connects through the shim's Unix socket and plays the
//! phone; the car is the accessory device, opened for each session. Here the vendor service is
//! the fake phone on a Unix stream, and each "accessory device" is a duplex stream whose far
//! end runs the emulator's head unit.

use std::collections::VecDeque;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

use cardroid_fakephone::{FakePhone, Script, test_tls_pair};
use cardroid_headunit::events::{HuCommand, HuEvent};
use cardroid_headunit::headunit::HeadUnit;
use cardroid_headunit::profile::CarProfile;
use cardroid_headunit::session::{EndReason, SessionError, SessionTiming, run_session};
use cardroid_keyagent::{AgentConfig, AgentEvent, AgentSetup, BoxIo, ScreenSet, Timing};
use cardroid_protocol::link::Link;
use cardroid_protocol::tls::{Role, TlsMaterial, TlsSession};
use key_agent::vendor::{self, ACCEPT, CarOpener, REFUSE};
use tokio::io::AsyncReadExt;
use tokio::net::UnixStream;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::timeout;

const WAIT: Duration = Duration::from_secs(10);

/// An RSA pair for the agent's car-facing TLS server (rcgen makes ECDSA keys, the server
/// offers RSA suites).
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
            name.append_entry_by_text("CN", "cardroid-test-vendor-mode")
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

fn setup() -> anyhow::Result<AgentSetup> {
    Ok(AgentSetup {
        config: AgentConfig::default(),
        car_tls: car_material(),
        phone_tls: test_tls_pair().0,
        token: b"vendor mode token".to_vec(),
        screens: ScreenSet::new(),
        timing: Timing::default(),
        key_log: None,
    })
}

/// Hands out queued results, one per session.
struct QueuedCars(VecDeque<io::Result<BoxIo>>);

impl CarOpener for QueuedCars {
    fn open(&mut self) -> impl Future<Output = io::Result<BoxIo>> + Send {
        let next = self
            .0
            .pop_front()
            .unwrap_or_else(|| Err(io::Error::other("no more cars")));
        async move { next }
    }
}

/// The emulator's head unit at 1280×720 on the far end of an "accessory device".
struct Car {
    commands: mpsc::Sender<HuCommand>,
    events: mpsc::UnboundedReceiver<HuEvent>,
    session: JoinHandle<Result<EndReason, SessionError>>,
}

fn car() -> (BoxIo, Car) {
    let (hu_tls, _) = test_tls_pair();
    let (car_io, device) = tokio::io::duplex(1 << 20);
    let link = Link::headunit(TlsSession::new(Role::HeadUnit, hu_tls).unwrap(), (1, 1));
    let headunit = HeadUnit::new(CarProfile::builtin("generic-1280x720").unwrap());
    let (commands, commands_rx) = mpsc::channel(16);
    let (hu_tx, mut hu_rx) = mpsc::channel(64);
    let (forward, events) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Some(e) = hu_rx.recv().await {
            if forward.send(e).is_err() {
                break;
            }
        }
    });
    let session = tokio::spawn(run_session(
        car_io,
        link,
        headunit,
        commands_rx,
        hu_tx,
        SessionTiming::default(),
    ));
    (
        Box::new(device),
        Car {
            commands,
            events,
            session,
        },
    )
}

impl Car {
    async fn video_starts(&mut self) {
        let started = timeout(WAIT, async {
            loop {
                match self.events.recv().await {
                    Some(e @ HuEvent::VideoStarted { .. }) => return e,
                    Some(_) => {}
                    None => panic!("the car ended before video started"),
                }
            }
        })
        .await
        .expect("no video start");
        assert_eq!(
            started,
            HuEvent::VideoStarted {
                width: 1280,
                height: 720,
                fps: 60
            }
        );
    }

    async fn quits(self) {
        self.commands.send(HuCommand::Quit).await.unwrap();
        let end = timeout(WAIT, self.session).await.expect("car did not quit");
        assert_eq!(end.unwrap().unwrap(), EndReason::Quit);
    }
}

fn phone_script() -> Script {
    Script {
        video_frames: 10,
        open_audio: false,
        linger: Duration::from_secs(60),
        ignore_byebye: false,
    }
}

/// Connects like the shim and returns the agent's one-byte answer with the stream.
async fn vendor_connects(path: &Path) -> (u8, UnixStream) {
    let mut stream = UnixStream::connect(path).await.unwrap();
    let mut answer = [0u8; 1];
    timeout(WAIT, stream.read_exact(&mut answer))
        .await
        .expect("no answer from the agent")
        .unwrap();
    (answer[0], stream)
}

struct Served {
    _dir: tempfile::TempDir,
    socket: std::path::PathBuf,
    server: JoinHandle<io::Result<()>>,
    _events: mpsc::Receiver<AgentEvent>,
}

fn serve(cars: Vec<io::Result<BoxIo>>) -> Served {
    let dir = tempfile::Builder::new()
        .prefix("cardroid-vendor")
        .tempdir_in("/tmp")
        .unwrap();
    let socket = dir.path().join("vendor.sock");
    let listener = vendor::bind(&socket).unwrap();
    let (events_tx, events) = mpsc::channel(256);
    let server = tokio::spawn(async move {
        let mut cars = QueuedCars(cars.into());
        vendor::serve(listener, &mut cars, &setup, None, events_tx).await
    });
    Served {
        _dir: dir,
        socket,
        server,
        _events: events,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn vendor_session_reaches_the_car() {
    let (device, mut car) = car();
    let served = serve(vec![Ok(device)]);
    let (answer, stream) = vendor_connects(&served.socket).await;
    assert_eq!(answer, ACCEPT);
    let _phone = tokio::spawn(FakePhone::new(test_tls_pair().1, phone_script()).run(stream));
    car.video_starts().await;
    car.quits().await;
    served.server.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn car_open_failure_refuses_the_vendor() {
    let (device, mut car) = car();
    let busy = io::Error::new(io::ErrorKind::ResourceBusy, "still held");
    let served = serve(vec![Err(busy), Ok(device)]);
    let (answer, mut refused) = vendor_connects(&served.socket).await;
    assert_eq!(answer, REFUSE);
    let mut rest = Vec::new();
    timeout(WAIT, refused.read_to_end(&mut rest))
        .await
        .expect("the refused connection stays open")
        .unwrap();
    assert!(rest.is_empty());
    let (answer, stream) = vendor_connects(&served.socket).await;
    assert_eq!(answer, ACCEPT);
    let _phone = tokio::spawn(FakePhone::new(test_tls_pair().1, phone_script()).run(stream));
    car.video_starts().await;
    car.quits().await;
    served.server.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn session_end_closes_the_vendor_socket() {
    let (device, mut car) = car();
    let served = serve(vec![Ok(device)]);
    let (answer, stream) = vendor_connects(&served.socket).await;
    assert_eq!(answer, ACCEPT);
    let phone = tokio::spawn(FakePhone::new(test_tls_pair().1, phone_script()).run(stream));
    car.video_starts().await;
    car.quits().await;
    // The agent drops the vendor connection with the session: the fake phone's stream ends
    // long before its 60 s linger.
    timeout(Duration::from_secs(5), phone)
        .await
        .expect("the vendor connection stayed open after the session ended")
        .unwrap()
        .ok();
    // And the agent serves again: with no car left to open, it refuses. The phone's stream can
    // end a moment before the session itself returns; a connection made in that moment is
    // answered by the ending session (it queues phones that reconnect) and must close with it.
    // So: past any such connection, the next answer is a refusal (an `A` may come first).
    timeout(WAIT, async {
        loop {
            let (answer, mut stream) = vendor_connects(&served.socket).await;
            if answer == REFUSE {
                break;
            }
            assert_eq!(answer, ACCEPT);
            let mut rest = Vec::new();
            stream.read_to_end(&mut rest).await.ok();
        }
    })
    .await
    .expect("the agent did not refuse once the session had ended");
    served.server.abort();
}

#[tokio::test]
async fn bind_replaces_a_stale_socket_and_refuses_other_files() {
    let dir = tempfile::Builder::new()
        .prefix("cardroid-bind")
        .tempdir_in("/tmp")
        .unwrap();
    let stale = dir.path().join("stale.sock");
    drop(std::os::unix::net::UnixListener::bind(&stale).unwrap());
    assert!(stale.exists());
    let _listener = vendor::bind(&stale).unwrap();
    let mode = std::fs::metadata(&stale).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);

    let regular = dir.path().join("regular");
    std::fs::write(&regular, b"keep me").unwrap();
    let err = vendor::bind(&regular).expect_err("a regular file is not replaced");
    assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(std::fs::read(&regular).unwrap(), b"keep me");
}

#[tokio::test]
async fn bind_leaves_links_and_fifos_alone() {
    let dir = tempfile::Builder::new()
        .prefix("cardroid-bind")
        .tempdir_in("/tmp")
        .unwrap();
    // A symlink, even to a stale socket, is neither followed nor replaced.
    let target = dir.path().join("target.sock");
    drop(std::os::unix::net::UnixListener::bind(&target).unwrap());
    let link = dir.path().join("link.sock");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let err = vendor::bind(&link).expect_err("a symlink is not replaced");
    assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
    assert!(
        std::fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );

    // A FIFO neither blocks the check nor gets replaced.
    let fifo = dir.path().join("fifo");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success()
    );
    let checked = tokio::time::timeout(Duration::from_secs(2), async { vendor::bind(&fifo) })
        .await
        .expect("the check does not block on a FIFO");
    assert_eq!(
        checked.expect_err("a FIFO is not replaced").kind(),
        io::ErrorKind::AlreadyExists
    );
}
