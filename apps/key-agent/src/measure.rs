//! Measurements taken on the key itself (`cardroid-key-agent measure aes|cpu`): how fast its CPU
//! runs the TLS ciphers, and how busy it is while a session runs. They decide whether the
//! preload route fits on a key.

use std::io::{self, Write};
use std::time::{Duration, Instant};

use openssl::error::ErrorStack;
use openssl::symm::{Cipher, decrypt_aead, encrypt_aead};

use crate::cli::Measure;

/// A full TLS record's payload, the size Android Auto video fills.
pub const RECORD: usize = 16384;
/// TLS 1.2 GCM additional data: sequence number, type, version, length.
const AAD_LEN: usize = 13;

/// AES throughput for one cipher.
#[derive(Debug, Clone, PartialEq)]
pub struct AesResult {
    /// Cipher name as printed.
    pub cipher: &'static str,
    /// Bytes per record.
    pub record: usize,
    /// Encryption rate, in MB/s (10^6 bytes).
    pub seal_mb_s: f64,
    /// Decryption rate, in MB/s (10^6 bytes).
    pub open_mb_s: f64,
}

/// Seals `record`-byte buffers for `duration`, then opens one for `duration`, the way a TLS
/// 1.2 GCM record is protected (12-byte nonce, 16-byte tag, 13 bytes of additional data). Each
/// direction runs at least once.
///
/// # Errors
/// OpenSSL refusing the cipher or failing to open what it sealed.
pub fn bench_aes(
    cipher: Cipher,
    name: &'static str,
    record: usize,
    duration: Duration,
) -> Result<AesResult, ErrorStack> {
    let key = vec![0x42; cipher.key_len()];
    let plain = vec![0x5a; record];
    let aad = [0x17; AAD_LEN];
    let mut nonce = [0u8; 12];
    let mut tag = [0u8; 16];

    let start = Instant::now();
    let mut sequence = 0u64;
    let mut sealed = Vec::new();
    while sequence == 0 || start.elapsed() < duration {
        sequence += 1;
        nonce[4..].copy_from_slice(&sequence.to_be_bytes());
        sealed = encrypt_aead(cipher, &key, Some(&nonce), &aad, &plain, &mut tag)?;
    }
    let seal_mb_s = mb_per_s(sequence * record as u64, start.elapsed());

    let start = Instant::now();
    let mut opened = 0u64;
    while opened == 0 || start.elapsed() < duration {
        opened += decrypt_aead(cipher, &key, Some(&nonce), &aad, &sealed, &tag)?.len() as u64;
    }
    let open_mb_s = mb_per_s(opened, start.elapsed());

    Ok(AesResult {
        cipher: name,
        record,
        seal_mb_s,
        open_mb_s,
    })
}

fn mb_per_s(bytes: u64, elapsed: Duration) -> f64 {
    bytes as f64 / elapsed.as_secs_f64().max(1e-9) / 1e6
}

/// Benchmarks AES-256-GCM and AES-128-GCM on [`RECORD`]-byte records, `seconds` per cipher
/// and direction, one line per cipher.
///
/// # Errors
/// OpenSSL failures and write errors.
pub fn run_aes(seconds: u64, out: &mut dyn Write) -> anyhow::Result<()> {
    let duration = Duration::from_secs(seconds);
    for (cipher, name) in [
        (Cipher::aes_256_gcm(), "aes-256-gcm"),
        (Cipher::aes_128_gcm(), "aes-128-gcm"),
    ] {
        let r = bench_aes(cipher, name, RECORD, duration)?;
        writeln!(
            out,
            "{}, {}-byte records: seal {:.1} MB/s, open {:.1} MB/s",
            r.cipher, r.record, r.seal_mb_s, r.open_mb_s
        )?;
        out.flush()?;
    }
    Ok(())
}

/// Cumulative CPU time from the `cpu` line of `/proc/stat`, in clock ticks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CpuTimes {
    /// Everything but idle and I/O wait.
    pub busy: u64,
    /// user + nice + system + idle + iowait + irq + softirq + steal.
    pub total: u64,
}

/// Reads the aggregate `cpu ` line (not `cpu0`) of `/proc/stat`. Columns a kernel does not
/// print count as zero; at least user, nice, system and idle must be there.
pub fn parse_cpu(stat: &str) -> Option<CpuTimes> {
    let line = stat.lines().find(|l| l.starts_with("cpu "))?;
    let mut fields = [0u64; 8];
    let mut read = 0;
    for (slot, word) in fields.iter_mut().zip(line.split_whitespace().skip(1)) {
        *slot = word.parse().ok()?;
        read += 1;
    }
    if read < 4 {
        return None;
    }
    let total = fields.iter().fold(0u64, |sum, v| sum.saturating_add(*v));
    let idle = fields[3].saturating_add(fields[4]);
    Some(CpuTimes {
        busy: total.saturating_sub(idle),
        total,
    })
}

/// Share of the time between two samples the CPU was busy, in percent (0 when no time
/// passed).
pub fn busy_percent(before: CpuTimes, after: CpuTimes) -> f64 {
    let total = after.total.saturating_sub(before.total);
    if total == 0 {
        return 0.0;
    }
    let busy = after.busy.saturating_sub(before.busy).min(total);
    busy as f64 * 100.0 / total as f64
}

/// `MemAvailable` of `/proc/meminfo`, in KiB.
pub fn parse_mem_available_kib(meminfo: &str) -> Option<u64> {
    meminfo
        .lines()
        .find_map(|l| l.strip_prefix("MemAvailable:"))
        .and_then(|rest| rest.split_whitespace().next()?.parse().ok())
}

/// What [`watch_cpu`] saw.
#[derive(Debug, Clone, PartialEq)]
pub struct CpuSummary {
    /// Number of samples.
    pub samples: u64,
    /// Mean of the per-sample busy shares, in percent.
    pub average: f64,
    /// Highest per-sample busy share, in percent.
    pub peak: f64,
    /// Lowest `MemAvailable` seen, in KiB.
    pub lowest_available_kib: u64,
}

/// Takes `samples` samples, one every `interval`: CPU busy share since the previous sample
/// and available memory, one line each, then a summary line. `read` returns the contents of
/// `/proc/stat` or `/proc/meminfo`, so tests can feed text.
///
/// # Errors
/// A failing `read`, a file without the expected line (`InvalidData`), or a write error.
pub fn watch_cpu(
    samples: u64,
    interval: Duration,
    read: &mut dyn FnMut(&str) -> io::Result<String>,
    out: &mut dyn Write,
) -> io::Result<CpuSummary> {
    let mut previous = cpu_sample(read)?;
    let mut sum = 0.0;
    let mut peak = 0.0f64;
    let mut lowest = u64::MAX;
    for t in 1..=samples {
        std::thread::sleep(interval);
        let now = cpu_sample(read)?;
        let busy = busy_percent(previous, now);
        previous = now;
        let available = parse_mem_available_kib(&read("/proc/meminfo")?)
            .ok_or_else(|| invalid("/proc/meminfo has no readable MemAvailable line"))?;
        sum += busy;
        peak = peak.max(busy);
        lowest = lowest.min(available);
        writeln!(out, "t={t}s busy={busy:.1}% available={available}KiB")?;
        out.flush()?;
    }
    let summary = CpuSummary {
        samples,
        average: if samples == 0 {
            0.0
        } else {
            sum / samples as f64
        },
        peak,
        lowest_available_kib: if samples == 0 { 0 } else { lowest },
    };
    writeln!(
        out,
        "summary: {} samples, average {:.1} %, peak {:.1} %, lowest available {} KiB",
        summary.samples, summary.average, summary.peak, summary.lowest_available_kib
    )?;
    out.flush()?;
    Ok(summary)
}

fn cpu_sample(read: &mut dyn FnMut(&str) -> io::Result<String>) -> io::Result<CpuTimes> {
    parse_cpu(&read("/proc/stat")?).ok_or_else(|| invalid("/proc/stat has no readable cpu line"))
}

fn invalid(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

/// Runs one `measure` command on this machine, printing to stdout.
///
/// # Errors
/// Whatever the measurement reports.
pub fn run(what: &Measure) -> anyhow::Result<()> {
    let mut out = io::stdout().lock();
    match *what {
        Measure::Aes { seconds } => run_aes(seconds, &mut out),
        Measure::Cpu { seconds } => {
            let mut read = |path: &str| std::fs::read_to_string(path);
            watch_cpu(seconds, Duration::from_secs(1), &mut read, &mut out)?;
            Ok(())
        }
    }
}
