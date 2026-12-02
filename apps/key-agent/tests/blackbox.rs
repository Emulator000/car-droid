// SPDX-License-Identifier: GPL-3.0-or-later
//! The key's black box: what it keeps of a session survives the vendor service's reboot.

use std::sync::Arc;

use key_agent::blackbox::{BlackBox, BlackBoxLayer};
use tracing_subscriber::layer::SubscriberExt;

fn read(path: &std::path::Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

#[test]
fn a_line_is_kept_with_the_time_since_boot() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("blackbox.log");
    let bb = BlackBox::new(path.clone(), 64 * 1024, 12.5, String::new);
    bb.record("the car closed the link");
    bb.flush();
    let text = read(&path);
    let line = text.lines().last().unwrap();
    assert!(line.ends_with("the car closed the link"), "{line}");
    // Seconds since the key booted, as the kernel counts them, so the lines line up with dmesg.
    assert!(line.starts_with("[   12."), "{line}");
}

#[test]
fn a_full_box_keeps_one_older_copy() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("blackbox.log");
    let bb = BlackBox::new(path.clone(), 200, 0.0, String::new);
    for n in 0..20 {
        bb.record(&format!("line {n:02} with some words to fill the box"));
    }
    bb.flush();
    let older = read(&path.with_extension("log.1"));
    let newer = read(&path);
    assert!(
        newer.len() <= 200 + 80,
        "the box grew to {} bytes",
        newer.len()
    );
    assert!(newer.contains("line 19"), "{newer}");
    assert!(!older.is_empty(), "the older copy is gone");
    assert!(!older.contains("line 19"));
}

#[test]
fn sessions_and_warnings_go_in_and_the_end_brings_the_kernels_last_words() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("blackbox.log");
    let bb = Arc::new(BlackBox::new(path.clone(), 64 * 1024, 0.0, || {
        "[  47.1] android_work: sent uevent USB_STATE=DISCONNECTED\n".to_string()
    }));
    let subscriber = tracing_subscriber::registry().with(BlackBoxLayer::new(Arc::clone(&bb)));
    tracing::subscriber::with_default(subscriber, || {
        tracing::info!(target: "key_agent::vendor", "vendor service connected: session started");
        tracing::info!(target: "cardroid_keyagent::agent", "a busy line nobody needs after a reboot");
        tracing::debug!(target: "cardroid_keyagent::driver", "a debug line");
        tracing::warn!(target: "cardroid_keyagent::sync", "a warning from anywhere");
        tracing::info!(target: "cardroid_keyagent::driver", error = "Broken pipe", "car read failed, treating as disconnect");
        tracing::info!(target: "cardroid_keyagent::driver", session_end = true, end = "CarDisconnected", "the session ended");
    });
    let text = read(&path);
    assert!(text.contains("session started"), "{text}");
    assert!(!text.contains("busy line"), "{text}");
    assert!(!text.contains("debug line"), "{text}");
    assert!(text.contains("a warning from anywhere"), "{text}");
    assert!(
        text.contains("car read failed, treating as disconnect error=Broken pipe"),
        "{text}"
    );
    assert!(text.contains("the session ended"), "{text}");
    assert!(text.contains("USB_STATE=DISCONNECTED"), "{text}");
}

#[test]
fn the_agent_never_waits_for_a_slow_storage_except_at_a_sessions_end() {
    // A key's flash can take seconds to write (its file system collecting garbage): an agent
    // waiting on it stops answering the phone and the car.
    let written = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let sink = std::sync::Arc::clone(&written);
    let bb = BlackBox::with_sink(
        move |text: &str| {
            std::thread::sleep(std::time::Duration::from_millis(200));
            sink.lock().unwrap().push(text.to_string());
            Ok(())
        },
        0.0,
        String::new,
    );
    let started = std::time::Instant::now();
    for n in 0..3 {
        bb.record(&format!("line {n}"));
    }
    assert!(
        started.elapsed() < std::time::Duration::from_millis(100),
        "recording waited {:?}",
        started.elapsed()
    );
    // The end of a session waits until everything before it is written, in order.
    bb.record_now("the session ended");
    let lines = written.lock().unwrap().clone();
    assert_eq!(lines.len(), 4, "{lines:?}");
    assert!(lines[0].contains("line 0") && lines[3].contains("the session ended"));
}

#[test]
fn the_companion_gets_the_black_boxs_last_lines() {
    // The debug page on the phone shows what the key kept: the end of its black box, from a
    // line's start, with the older fill before it when the box was just emptied.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cardroid-blackbox.log");
    let line = format!("[{:>9}] {}\n", "1.000", "x".repeat(88));
    std::fs::write(&path, line.repeat(1_000)).unwrap(); // 100 000 bytes
    let kept = key_agent::blackbox::kept_tail(&path, 64 * 1024);
    assert!(
        kept.len() <= 64 * 1024 && kept.len() > 60 * 1024,
        "{}",
        kept.len()
    );
    assert!(kept.starts_with('[') && kept.ends_with('\n'));

    std::fs::write(&path, "[    2.000] the new fill\n").unwrap();
    let mut older = path.clone().into_os_string();
    older.push(".1");
    std::fs::write(&older, "[    1.000] the older fill\n").unwrap();
    assert_eq!(
        key_agent::blackbox::kept_tail(&path, 64 * 1024),
        "[    1.000] the older fill\n[    2.000] the new fill\n"
    );
    assert_eq!(
        key_agent::blackbox::kept_tail(&dir.path().join("none.log"), 1024),
        ""
    );
}

#[test]
fn the_key_log_layer_works_only_while_the_companion_listens() {
    let log = cardroid_keyagent::keylog::KeyLog::new(String::new);
    let subscriber = tracing_subscriber::registry()
        .with(key_agent::blackbox::KeyLogLayer::new(log.clone(), 10.0));
    tracing::subscriber::with_default(subscriber, || {
        tracing::info!(target: "cardroid_keyagent::agent", "nobody listens yet");
        let mut rx = log.subscribe();
        tracing::info!(target: "cardroid_keyagent::agent", mode = "Mirror", "the mirror starts");
        tracing::debug!(target: "cardroid_keyagent::agent", "a debug line stays out");
        tracing::warn!(target: "cardroid_keyagent::sync", "a warning");
        let first = rx.try_recv().unwrap();
        assert!(first.starts_with("[   10.0"), "{first}");
        assert!(
            first.ends_with("INFO cardroid_keyagent::agent: the mirror starts mode=Mirror"),
            "{first}"
        );
        assert!(
            rx.try_recv()
                .unwrap()
                .ends_with("WARN cardroid_keyagent::sync: a warning")
        );
        assert!(rx.try_recv().is_err(), "no debug line, nothing from before");
    });
}
