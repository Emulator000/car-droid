use std::collections::VecDeque;
use std::time::Duration;

use key_agent::measure::{bench_aes, busy_percent, parse_cpu, parse_mem_available_kib, watch_cpu};
use openssl::symm::Cipher;

#[test]
fn cpu_busy_from_two_samples() {
    let before = parse_cpu("cpu  100 0 100 700 100 0 0 0\ncpu0 100 0 100 700 100 0 0 0\n").unwrap();
    let after = parse_cpu("cpu  400 0 200 1100 300 0 0 0\n").unwrap();
    assert_eq!((before.busy, before.total), (200, 1000));
    assert_eq!((after.busy, after.total), (600, 2000));
    assert_eq!(busy_percent(before, after), 40.0);
}

#[test]
fn missing_trailing_fields_count_as_zero() {
    // Old kernels print fewer columns: user nice system idle.
    let t = parse_cpu("intr 5\ncpu 1 2 3 4\n").unwrap();
    assert_eq!((t.busy, t.total), (6, 10));
    assert!(parse_cpu("cpu0 1 2 3 4\n").is_none());
    assert!(parse_cpu("cpu x y\n").is_none());
}

#[test]
fn busy_is_zero_without_progress() {
    let t = parse_cpu("cpu  100 0 100 700 100 0 0 0\n").unwrap();
    assert_eq!(busy_percent(t, t), 0.0);
}

#[test]
fn reads_mem_available() {
    let meminfo = "MemTotal:          60000 kB\nMemFree:  1000 kB\nMemAvailable:   21800 kB\n";
    assert_eq!(parse_mem_available_kib(meminfo), Some(21800));
    assert_eq!(parse_mem_available_kib("MemTotal: 60000 kB\n"), None);
}

#[test]
fn watch_cpu_summarises() {
    // 40 % busy over the first second, 60 % over the second.
    let mut stats: VecDeque<&str> = [
        "cpu  100 0 100 700 100 0 0 0\n",
        "cpu  400 0 200 1100 300 0 0 0\n",
        "cpu  900 0 300 1500 300 0 0 0\n",
    ]
    .into();
    let mut mems: VecDeque<&str> = ["MemAvailable: 21800 kB\n", "MemAvailable: 19000 kB\n"].into();
    let mut read = |path: &str| -> std::io::Result<String> {
        let next = match path {
            "/proc/stat" => stats.pop_front(),
            "/proc/meminfo" => mems.pop_front(),
            other => panic!("unexpected read of {other}"),
        };
        Ok(next.expect("read more often than expected").to_string())
    };
    let mut out = Vec::new();
    let summary = watch_cpu(2, Duration::ZERO, &mut read, &mut out).unwrap();
    assert_eq!(summary.samples, 2);
    assert_eq!(summary.average, 50.0);
    assert_eq!(summary.peak, 60.0);
    assert_eq!(summary.lowest_available_kib, 19000);
    let text = String::from_utf8(out).unwrap();
    assert!(
        text.contains("t=1s busy=40.0% available=21800KiB"),
        "{text}"
    );
    assert!(
        text.contains("t=2s busy=60.0% available=19000KiB"),
        "{text}"
    );
    assert!(
        text.contains(
            "summary: 2 samples, average 50.0 %, peak 60.0 %, lowest available 19000 KiB"
        ),
        "{text}"
    );
}

#[test]
fn watch_cpu_reports_unreadable_stat() {
    let mut read = |_: &str| -> std::io::Result<String> { Ok("no cpu line here\n".into()) };
    let mut out = Vec::new();
    let err = watch_cpu(1, Duration::ZERO, &mut read, &mut out).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
}

#[test]
fn aes_bench_reports_throughput() {
    let r = bench_aes(
        Cipher::aes_256_gcm(),
        "aes-256-gcm",
        16384,
        Duration::from_millis(20),
    )
    .unwrap();
    assert_eq!(r.cipher, "aes-256-gcm");
    assert_eq!(r.record, 16384);
    assert!(r.seal_mb_s > 0.0 && r.open_mb_s > 0.0, "{r:?}");
}
