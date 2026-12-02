// Linux only: what runs on a key (vendor mode, the shim, the supervisor).
#![cfg(target_os = "linux")]
//! What ships to a key besides the agent: the supervisor's restart and give-up rules (run
//! with the host's `sh`), every script's syntax and licence line, and the profile's settings.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::time::{Duration, Instant};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Runs `supervisor.sh <command...>` with its log in `dir` and no restart delay, and waits at
/// most 10 s for it to end.
fn supervise(dir: &Path, env: &[(&str, &str)], command: &[&str]) -> ExitStatus {
    let mut child = Command::new("sh")
        .arg(repo().join("contrib/key/supervisor.sh"))
        .args(command)
        .env("CARDROID_LOG", dir.join("agent.log"))
        .env("CARDROID_RESTART_DELAY_S", "0")
        .envs(env.iter().copied())
        .spawn()
        .unwrap();
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        if started.elapsed() > Duration::from_secs(10) {
            child.kill().ok();
            panic!("the supervisor still runs after 10 s");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn lines(path: &Path) -> usize {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .count()
}

#[test]
fn gives_up_after_repeated_crashes() {
    let dir = tempfile::tempdir().unwrap();
    let counter = dir.path().join("counter");
    let crash = format!("echo x >> '{}'; exit 1", counter.display());
    let status = supervise(
        dir.path(),
        &[("CARDROID_MAX_STARTS", "3")],
        &["sh", "-c", &crash],
    );
    assert!(status.success(), "{status}");
    assert_eq!(lines(&counter), 3);
    let log = std::fs::read_to_string(dir.path().join("agent.log")).unwrap();
    assert!(log.contains("giving up after 3 starts"), "{log}");
    assert!(log.contains("the vendor service runs alone"), "{log}");
    assert!(log.contains("status 1"), "{log}");
}

#[test]
fn truncates_a_large_log() {
    let dir = tempfile::tempdir().unwrap();
    let log_path = dir.path().join("agent.log");
    let mut old = "a".repeat(4095);
    old.push('\n');
    std::fs::write(&log_path, old).unwrap();
    let status = supervise(
        dir.path(),
        &[("CARDROID_LOG_MAX", "1024"), ("CARDROID_MAX_STARTS", "1")],
        &["true"],
    );
    assert!(status.success(), "{status}");
    let log = std::fs::read_to_string(&log_path).unwrap();
    assert!(log.len() < 1024, "{} bytes left", log.len());
    assert!(log.contains("giving up"), "{log}");
}

#[test]
fn forgets_starts_outside_the_window() {
    let dir = tempfile::tempdir().unwrap();
    let counter = dir.path().join("counter");
    // Each run lasts over a second, longer than the window, so two starts never count
    // together; the fourth run stops the supervisor itself.
    let slow = format!(
        "echo x >> '{c}'; [ \"$(wc -l < '{c}')\" -ge 4 ] && kill $PPID; sleep 1.1; exit 1",
        c = counter.display()
    );
    supervise(
        dir.path(),
        &[("CARDROID_MAX_STARTS", "2"), ("CARDROID_WINDOW_S", "1")],
        &["sh", "-c", &slow],
    );
    assert_eq!(lines(&counter), 4);
    let log = std::fs::read_to_string(dir.path().join("agent.log")).unwrap();
    assert!(!log.contains("giving up"), "{log}");
}

/// Every shell script that ships to a key or builds for one.
fn scripts() -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "sh") {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    walk(&repo().join("contrib/key"), &mut out);
    walk(&repo().join("profiles/keys/smartbox"), &mut out);
    out.sort();
    out
}

#[test]
fn scripts_parse() {
    let found = scripts();
    let names: Vec<String> = found
        .iter()
        .map(|p| p.strip_prefix(repo()).unwrap().display().to_string())
        .collect();
    for expected in [
        "contrib/key/build.sh",
        "contrib/key/supervisor.sh",
        "contrib/key/dev-hook.sh",
        "contrib/key/wait-agent.sh",
        "profiles/keys/smartbox/run-agent.sh",
        "profiles/keys/smartbox/dev/facts.sh",
        "profiles/keys/smartbox/dev/measure.sh",
        "profiles/keys/smartbox/dev/logs.sh",
        "profiles/keys/smartbox/dev/aes.sh",
        "profiles/keys/smartbox/dev/vendor-log.sh",
    ] {
        assert!(names.iter().any(|n| n == expected), "{expected} missing");
    }
    for script in &found {
        let out = Command::new("sh").arg("-n").arg(script).output().unwrap();
        assert!(
            out.status.success(),
            "{}: {}",
            script.display(),
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn scripts_carry_the_license() {
    for script in scripts() {
        let text = std::fs::read_to_string(&script).unwrap();
        let mut head = text.lines();
        assert_eq!(head.next(), Some("#!/bin/sh"), "{}", script.display());
        assert_eq!(
            head.next(),
            Some("# SPDX-License-Identifier: GPL-3.0-or-later"),
            "{}",
            script.display()
        );
    }
}

#[test]
fn smartbox_agent_config_keeps_passenger_mode_off() {
    let config =
        cardroid_keyagent::AgentConfig::load(&repo().join("profiles/keys/smartbox/agent.toml"))
            .unwrap();
    assert!(!config.video_while_driving);
}

/// Runs `wait-agent.sh <socket> <seconds>` and returns its status and how long it took.
fn wait_agent(socket: &Path, seconds: &str) -> (ExitStatus, Duration) {
    let started = Instant::now();
    let status = Command::new("sh")
        .arg(repo().join("contrib/key/wait-agent.sh"))
        .arg(socket)
        .arg(seconds)
        .status()
        .unwrap();
    (status, started.elapsed())
}

#[test]
fn wait_agent_returns_once_the_agent_listens() {
    let dir = tempfile::Builder::new()
        .prefix("cardroid-wait")
        .tempdir_in("/tmp")
        .unwrap();
    let socket = dir.path().join("vendor.sock");
    let later = socket.clone();
    let agent = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(700));
        std::os::unix::net::UnixListener::bind(&later).unwrap()
    });
    let (status, took) = wait_agent(&socket, "5");
    let _listener = agent.join().unwrap();
    assert!(status.success(), "{status}");
    assert!(took < Duration::from_secs(3), "{took:?}");
}

#[test]
fn wait_agent_gives_up_after_its_limit() {
    let dir = tempfile::tempdir().unwrap();
    let (status, took) = wait_agent(&dir.path().join("never.sock"), "1");
    assert!(!status.success());
    assert!(took >= Duration::from_secs(1), "{took:?}");
    assert!(took < Duration::from_secs(4), "{took:?}");
}

#[test]
fn dev_hook_keeps_each_boot_apart() {
    let root = tempfile::tempdir().unwrap();
    let dev = root.path().join("cardroid-dev");
    std::fs::create_dir_all(&dev).unwrap();
    std::fs::write(dev.join("run.sh"), "echo \"run in $CARDROID_BOOT_DIR\"\n").unwrap();
    for _ in 0..6 {
        let status = Command::new("sh")
            .arg(repo().join("contrib/key/dev-hook.sh"))
            .arg("dev")
            .env("CARDROID_DEV_ROOT", root.path())
            .status()
            .unwrap();
        assert!(status.success(), "{status}");
    }
    // run.sh runs in the background: give the last one a moment.
    std::thread::sleep(Duration::from_millis(500));
    let mut boots: Vec<String> = std::fs::read_dir(&dev)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.starts_with("boot-"))
        .collect();
    boots.sort();
    assert_eq!(
        boots,
        ["boot-3", "boot-4", "boot-5", "boot-6"],
        "the four newest"
    );
    let booted = std::fs::read_to_string(dev.join("boot-6/booted")).unwrap();
    assert!(
        booted.contains("variant dev") && booted.contains("boot 6"),
        "{booted}"
    );
    assert_eq!(
        std::fs::read_to_string(dev.join("booted")).unwrap(),
        booted,
        "the latest boot is also at the top"
    );
    let out = std::fs::read_to_string(dev.join("boot-6/run.out")).unwrap();
    assert_eq!(
        out.trim(),
        format!("run in {}", dev.join("boot-6").display())
    );
}
