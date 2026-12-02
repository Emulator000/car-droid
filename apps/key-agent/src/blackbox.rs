// SPDX-License-Identifier: GPL-3.0-or-later
//! The key's black box: a few lines on the key's own storage that outlive the reboot.
//!
//! On a key the agent's log lives in RAM, and the vendor service reboots the key whenever a
//! session ends, so why a session ended is gone with it. The black box keeps the session-level
//! lines (sessions starting and ending, connections, warnings) in a small file on the key's
//! storage. A writer thread of its own puts them on the flash, so the agent never waits for the
//! storage while it serves the car and the phone (the key's flash file system can take seconds
//! to collect garbage). Only the line that ends a session, the kernel's last messages that come
//! with it (USB disconnects and resets show there) and a panic wait until they are written: the
//! reason is on the flash before the agent closes the vendor's connection, which is what makes
//! the vendor service reboot. A session that ends with nothing in the box ended with the key
//! itself: power, or a frozen kernel.

use std::fmt::{self, Write as _};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Sender, SyncSender};
use std::time::{Duration, Instant};

use cardroid_keyagent::keylog::KeyLog;
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::{Context, Layer};

/// How many of the kernel's last lines the end of a session brings.
const KERNEL_LINES: usize = 40;

/// The longest the end of a session waits for the storage: a box that cannot be written must
/// never hold the agent.
const FLUSH_LIMIT: Duration = Duration::from_secs(3);

/// The log targets whose information lines are session-level; warnings come from anywhere.
const SESSION_TARGETS: [&str; 4] = [
    "cardroid_keyagent::driver",
    "key_agent::vendor",
    "key_agent::run",
    "key_agent::accessory",
];

enum Job {
    Line(String),
    /// Answered once every line before it is written.
    Barrier(SyncSender<()>),
}

/// A small file of lines that survives the key's reboot.
pub struct BlackBox {
    /// To the writer thread; `None` when the thread could not start (the box stays quiet).
    jobs: Option<Sender<Job>>,
    /// Seconds since boot when the box was made, and the moment: lines carry the kernel's clock.
    boot_s: f64,
    since: Instant,
    kernel: Box<dyn Fn() -> String + Send + Sync>,
}

impl BlackBox {
    /// A box at `path`, kept under about `max_bytes` (the previous fill is kept beside it as
    /// `<path>.1`). `boot_s` is the time since boot now ([`uptime_s`]); `kernel` gives the
    /// kernel's recent messages ([`kernel_messages`]).
    pub fn new(
        path: PathBuf,
        max_bytes: u64,
        boot_s: f64,
        kernel: impl Fn() -> String + Send + Sync + 'static,
    ) -> BlackBox {
        let file = FileSink { path, max_bytes };
        Self::with_sink(move |text: &str| file.append(text), boot_s, kernel)
    }

    /// A box whose lines go to `sink`, on the box's own writer thread.
    pub fn with_sink(
        mut sink: impl FnMut(&str) -> io::Result<()> + Send + 'static,
        boot_s: f64,
        kernel: impl Fn() -> String + Send + Sync + 'static,
    ) -> BlackBox {
        let (tx, rx) = mpsc::channel::<Job>();
        let started = std::thread::Builder::new()
            .name("blackbox".into())
            .spawn(move || {
                for job in rx {
                    match job {
                        Job::Line(text) => {
                            let _ = sink(&text);
                        }
                        Job::Barrier(done) => {
                            let _ = done.send(());
                        }
                    }
                }
            });
        BlackBox {
            jobs: started.ok().map(|_| tx),
            boot_s,
            since: Instant::now(),
            kernel: Box::new(kernel),
        }
    }

    /// Queues `line`, stamped with the seconds since boot, for the writer thread: never waits.
    pub fn record(&self, line: &str) {
        let at = self.boot_s + self.since.elapsed().as_secs_f64();
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(Job::Line(format!("[{at:9.3}] {line}\n")));
        }
    }

    /// Records `line` and waits until it and everything before it is written.
    pub fn record_now(&self, line: &str) {
        self.record(line);
        self.flush();
    }

    /// Waits (up to [`FLUSH_LIMIT`]) until every line recorded so far is written.
    pub fn flush(&self) {
        let Some(jobs) = &self.jobs else { return };
        let (done, written) = mpsc::sync_channel(1);
        if jobs.send(Job::Barrier(done)).is_ok() {
            let _ = written.recv_timeout(FLUSH_LIMIT);
        }
    }

    /// Records the kernel's last messages and waits until they are written.
    pub fn record_kernel(&self) {
        let messages = (self.kernel)();
        let lines: Vec<&str> = messages.lines().collect();
        let tail = &lines[lines.len().saturating_sub(KERNEL_LINES)..];
        let mut text = String::from("kernel, last lines:\n");
        for l in tail {
            let _ = writeln!(text, "  {l}");
        }
        self.record_now(text.trim_end());
    }
}

/// The box's file on the key's storage.
struct FileSink {
    path: PathBuf,
    max_bytes: u64,
}

impl FileSink {
    fn append(&self, text: &str) -> io::Result<()> {
        // Size from the open file (a seek): asking the file system about a path by name fails
        // on the key's kernel (see AGENTS.md).
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        let size = file.seek(SeekFrom::End(0))?;
        if size > 0 && size + text.len() as u64 > self.max_bytes {
            drop(file);
            let mut older = self.path.clone().into_os_string();
            older.push(".1");
            fs::rename(&self.path, older)?;
            file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.path)?;
        }
        file.write_all(text.as_bytes())?;
        file.sync_data()
    }
}

/// The last `max` bytes (or fewer) of the box at `path`, from the start of a line, with the end
/// of the older fill (`<path>.1`) before them when the box holds less: what the companion's
/// debug page shows of what the key kept. Empty where nothing can be read.
pub fn kept_tail(path: &Path, max: usize) -> String {
    let mut older = path.to_path_buf().into_os_string();
    older.push(".1");
    let newer = tail(path, max);
    let room = max.saturating_sub(newer.len());
    let mut text = if room > 0 {
        tail(Path::new(&older), room)
    } else {
        String::new()
    };
    text.push_str(&newer);
    text
}

/// The last `max` bytes of a file, from a line's start; opened, never asked about by name.
fn tail(path: &Path, max: usize) -> String {
    let Ok(mut file) = File::open(path) else {
        return String::new();
    };
    let Ok(size) = file.seek(SeekFrom::End(0)) else {
        return String::new();
    };
    let from = size.saturating_sub(max as u64);
    let mut bytes = Vec::new();
    if file.seek(SeekFrom::Start(from)).is_err() || file.read_to_end(&mut bytes).is_err() {
        return String::new();
    }
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    if from > 0 {
        match text.find('\n') {
            Some(nl) => text.drain(..=nl),
            None => text.drain(..),
        };
    }
    text
}

/// Seconds since the key booted (`/proc/uptime`), 0 where it cannot be read.
pub fn uptime_s() -> f64 {
    fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|s| s.split_whitespace().next()?.parse().ok())
        .unwrap_or(0.0)
}

/// The kernel's recent messages (`dmesg`), empty where they cannot be read.
pub fn kernel_messages() -> String {
    std::process::Command::new("dmesg")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

/// Writes the session-level log lines into a [`BlackBox`]: information from the session's
/// own targets, warnings and errors from anywhere. An event with `session_end = true` also
/// brings the kernel's last messages.
pub struct BlackBoxLayer {
    bb: Arc<BlackBox>,
}

impl BlackBoxLayer {
    pub fn new(bb: Arc<BlackBox>) -> BlackBoxLayer {
        BlackBoxLayer { bb }
    }
}

impl<S: Subscriber> Layer<S> for BlackBoxLayer {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let meta = event.metadata();
        let level = *meta.level();
        let session = SESSION_TARGETS.iter().any(|t| meta.target().starts_with(t));
        if !(level <= Level::WARN || (level <= Level::INFO && session)) {
            return;
        }
        let mut fields = Fields::default();
        event.record(&mut fields);
        let line = format!(
            "{level} {}: {}{}",
            meta.target(),
            fields.message,
            fields.rest
        );
        if fields.session_end {
            self.bb.record_now(&line);
            self.bb.record_kernel();
        } else {
            self.bb.record(&line);
        }
    }
}

/// Hands the log's lines (information and up, from anywhere) to a companion that listens
/// ([`KeyLog`]): a line is formatted only then, so nobody listening costs nothing.
pub struct KeyLogLayer {
    log: KeyLog,
    boot_s: f64,
    since: Instant,
}

impl KeyLogLayer {
    /// `boot_s`: the seconds since boot now ([`uptime_s`]), for the lines' time as the black
    /// box's.
    pub fn new(log: KeyLog, boot_s: f64) -> KeyLogLayer {
        KeyLogLayer {
            log,
            boot_s,
            since: Instant::now(),
        }
    }
}

impl<S: Subscriber> Layer<S> for KeyLogLayer {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let meta = event.metadata();
        if *meta.level() > Level::INFO || !self.log.listened() {
            return;
        }
        let mut fields = Fields::default();
        event.record(&mut fields);
        let at = self.boot_s + self.since.elapsed().as_secs_f64();
        self.log.line(format!(
            "[{at:9.3}] {} {}: {}{}",
            meta.level(),
            meta.target(),
            fields.message,
            fields.rest
        ));
    }
}

#[derive(Default)]
struct Fields {
    message: String,
    rest: String,
    session_end: bool,
}

impl Visit for Fields {
    fn record_bool(&mut self, field: &Field, value: bool) {
        if field.name() == "session_end" {
            self.session_end = value;
        } else {
            self.record_debug(field, &value);
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message.push_str(value);
        } else {
            let _ = write!(self.rest, " {}={value}", field.name());
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        if field.name() == "message" {
            let _ = write!(self.message, "{value:?}");
        } else {
            let _ = write!(self.rest, " {}={value:?}", field.name());
        }
    }
}
