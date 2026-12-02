//! cardroid-key-agent: the wireless key's relay, on a key or on a PC ("desk mode"), plus the
//! measurements taken on a key.

use std::sync::Arc;

use anyhow::Result;
use cardroid_keyagent::keylog::KeyLog;
use key_agent::blackbox::{
    BlackBox, BlackBoxLayer, KeyLogLayer, kept_tail, kernel_messages, uptime_s,
};
use key_agent::cli::{Command, parse_command};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// The black box's size on the key's storage (one older fill is kept beside it).
const BLACKBOX_BYTES: u64 = 256 * 1024;

/// How much of the black box the companion's debug page gets when it asks.
const KEPT_FOR_COMPANION: usize = 64 * 1024;

fn main() -> Result<()> {
    let args = match parse_command(std::env::args_os()) {
        Ok(Command::Run(args)) => *args,
        Ok(Command::Measure(m)) => return key_agent::measure::run(&m.what),
        Err(e) => e.exit(),
    };
    let default_filter = if args.verbose { "debug" } else { "info" };
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| default_filter.into());
    let blackbox = args.blackbox.clone().map(|path| {
        let bb = Arc::new(BlackBox::new(
            path,
            BLACKBOX_BYTES,
            uptime_s(),
            kernel_messages,
        ));
        bb.record(&format!(
            "agent {} started (boot {})",
            env!("CARGO_PKG_VERSION"),
            std::fs::read_to_string("/proc/sys/kernel/random/boot_id")
                .unwrap_or_default()
                .trim()
        ));
        // A panic is the one end the log cannot report afterwards.
        let panics = Arc::clone(&bb);
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            panics.record_now(&format!("PANIC {info}"));
            previous(info);
        }));
        bb
    });
    // The companion's debug page reads what the box kept, then the lines as they come.
    let kept = args.blackbox.clone();
    let key_log = KeyLog::new(move || match &kept {
        Some(path) => kept_tail(path, KEPT_FOR_COMPANION),
        None => "(this key keeps no black box)\n".into(),
    });
    tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer())
        .with(blackbox.map(BlackBoxLayer::new))
        .with(KeyLogLayer::new(key_log.clone(), uptime_s()))
        .init();
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(key_agent::run::run(args, Some(key_log)))
}
