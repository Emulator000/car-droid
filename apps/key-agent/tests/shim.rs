// Linux only: what runs on a key (vendor mode, the shim, the supervisor).
#![cfg(target_os = "linux")]
//! The preload shim (`contrib/key/cardroid-shim.c`), built with the host's C compiler (`$CC` or
//! `cc`) and preloaded into a small client that opens a path like the vendor service does.

use std::io::{ErrorKind, Read, Write};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

const MANIFEST: &str = env!("CARGO_MANIFEST_DIR");

struct Built {
    _dir: tempfile::TempDir,
    shim: PathBuf,
    client: PathBuf,
}

fn compile(args: &[&str]) {
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let status = Command::new(&cc)
        .args(args)
        .status()
        .unwrap_or_else(|e| panic!("the shim tests need a C compiler ({cc}): {e}"));
    assert!(status.success(), "{cc} {args:?} failed");
}

/// The shim and the client, compiled once per test run.
fn built() -> &'static Built {
    static BUILT: OnceLock<Built> = OnceLock::new();
    BUILT.get_or_init(|| {
        let dir = tempfile::tempdir().unwrap();
        let shim = dir.path().join("cardroid-shim.so");
        let client = dir.path().join("client");
        let shim_src = Path::new(MANIFEST).join("../../contrib/key/cardroid-shim.c");
        let client_src = Path::new(MANIFEST).join("tests/shim/client.c");
        compile(&[
            "-shared",
            "-fPIC",
            "-O2",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-o",
            shim.to_str().unwrap(),
            shim_src.to_str().unwrap(),
        ]);
        compile(&[
            "-O0",
            "-U_FORTIFY_SOURCE",
            "-o",
            client.to_str().unwrap(),
            client_src.to_str().unwrap(),
        ]);
        Built {
            _dir: dir,
            shim,
            client,
        }
    })
}

/// One test's files: the agent's socket, the intercepted "device" (a regular file holding
/// `real`) and the probe log. Under /tmp, because a Unix socket path is short.
struct Case {
    dir: tempfile::TempDir,
}

impl Case {
    fn new() -> Self {
        let dir = tempfile::Builder::new()
            .prefix("cardroid-shim")
            .tempdir_in("/tmp")
            .unwrap();
        std::fs::write(dir.path().join("usb_accessory"), b"real").unwrap();
        Case { dir }
    }

    fn socket(&self) -> PathBuf {
        self.dir.path().join("agent.sock")
    }

    fn device(&self) -> PathBuf {
        self.dir.path().join("usb_accessory")
    }

    fn probe(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("probe.log")).unwrap_or_default()
    }

    fn blackbox(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("blackbox.log")).unwrap_or_default()
    }

    /// Runs the client on `path` with the shim preloaded; returns its output and how long it
    /// took.
    fn run(&self, path: &Path, mode: &str) -> (String, Duration) {
        let built = built();
        let start = Instant::now();
        let out = Command::new(&built.client)
            .arg(path)
            .arg(mode)
            .env("LD_PRELOAD", &built.shim)
            .env("CARDROID_SHIM_SOCKET", self.socket())
            .env("CARDROID_SHIM_PATH", self.device())
            .env("CARDROID_SHIM_PROBE", self.dir.path().join("probe.log"))
            .env("CARDROID_SHIM_TIMEOUT_MS", "300")
            .env(
                "CARDROID_SHIM_BLACKBOX",
                self.dir.path().join("blackbox.log"),
            )
            .output()
            .unwrap();
        let elapsed = start.elapsed();
        let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(
            out.status.success(),
            "client failed: {stdout}{}",
            String::from_utf8_lossy(&out.stderr)
        );
        (stdout, elapsed)
    }
}

#[test]
fn redirects_to_a_listening_agent() {
    let case = Case::new();
    let listener = UnixListener::bind(case.socket()).unwrap();
    let agent = thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        s.write_all(b"A").unwrap();
        let mut ping = [0u8; 4];
        s.read_exact(&mut ping).unwrap();
        assert_eq!(&ping, b"ping");
        s.write_all(b"pong").unwrap();
    });
    let (out, _) = case.run(&case.device(), "talk");
    agent.join().unwrap();
    assert!(out.contains("got pong"), "{out}");
    assert!(out.contains("cloexec=1"), "{out}");
    let probe = case.probe();
    assert!(probe.contains("loaded pid="), "{probe}");
    assert!(probe.contains(": agent\n"), "{probe}");
}

#[test]
fn a_reboot_by_the_vendor_service_goes_in_the_black_box_first() {
    // A key can go down with nothing in the box: the vendor service's own reboot (it calls
    // libc's reboot()) is told apart from a power loss, with the address it came from.
    let case = Case::new();
    let (out, _) = case.run(&case.device(), "reboot");
    assert!(
        out.contains("reboot=-1 refused=1"),
        "the call still reaches the kernel: {out}"
    );
    let bb = case.blackbox();
    let line = bb
        .lines()
        .find(|l| l.contains("vendor reboot("))
        .unwrap_or_else(|| panic!("{bb:?}"));
    assert!(
        line.starts_with('['),
        "the time since boot, as the agent's lines: {line}"
    );
    assert!(line.contains("vendor reboot(0x12345678) from 0x"), "{line}");
}

#[test]
fn falls_back_without_agent() {
    let case = Case::new();
    let (out, _) = case.run(&case.device(), "read");
    assert!(out.contains("read real"), "{out}");
    assert!(
        case.probe().contains(": no agent errno="),
        "{}",
        case.probe()
    );
}

#[test]
fn stale_socket_falls_back_fast() {
    let case = Case::new();
    // A crashed agent leaves its socket file behind with nobody listening.
    drop(UnixListener::bind(case.socket()).unwrap());
    assert!(case.socket().exists());
    let (out, elapsed) = case.run(&case.device(), "read");
    assert!(out.contains("read real"), "{out}");
    assert!(elapsed < Duration::from_secs(1), "took {elapsed:?}");
    assert!(
        case.probe().contains(": no agent errno="),
        "{}",
        case.probe()
    );
}

#[test]
fn falls_back_when_refused() {
    let case = Case::new();
    let listener = UnixListener::bind(case.socket()).unwrap();
    let agent = thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        s.write_all(b"R").unwrap();
    });
    let (out, _) = case.run(&case.device(), "read");
    agent.join().unwrap();
    assert!(out.contains("read real"), "{out}");
    assert!(case.probe().contains(": agent refused"), "{}", case.probe());
}

#[test]
fn falls_back_when_agent_hangs() {
    let case = Case::new();
    let listener = UnixListener::bind(case.socket()).unwrap();
    let agent = thread::spawn(move || {
        let (s, _) = listener.accept().unwrap();
        thread::sleep(Duration::from_secs(3));
        drop(s);
    });
    let (out, elapsed) = case.run(&case.device(), "read");
    assert!(out.contains("read real"), "{out}");
    assert!(elapsed < Duration::from_secs(2), "took {elapsed:?}");
    assert!(case.probe().contains(": agent timeout"), "{}", case.probe());
    agent.join().unwrap();
}

#[test]
fn other_paths_pass_through() {
    let case = Case::new();
    let listener = UnixListener::bind(case.socket()).unwrap();
    listener.set_nonblocking(true).unwrap();
    let other = case.dir.path().join("other");
    std::fs::write(&other, b"other").unwrap();
    let (out, _) = case.run(&other, "read");
    assert!(out.contains("read other"), "{out}");
    let err = listener.accept().unwrap_err();
    assert_eq!(err.kind(), ErrorKind::WouldBlock);
    assert!(!case.probe().contains(": "), "{}", case.probe());
}

#[test]
fn preload_does_not_leak() {
    let case = Case::new();
    let (out, _) = case.run(&case.device(), "read");
    assert!(out.contains("LD_PRELOAD=(unset)"), "{out}");
}
