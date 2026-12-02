//! cardroid-mirror-standin: a PC stand-in for the companion app, to try mirror mode.

use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::Context;
use clap::Parser;
use mirror_standin::{read_token, run_standin};

/// Streams a synthetic H.264 pattern to the key agent and prints the car's touches and keys.
#[derive(Debug, Parser)]
#[command(name = "cardroid-mirror-standin", version, about)]
struct Args {
    /// The key agent's side channel.
    #[arg(long, default_value = "127.0.0.1:5289")]
    key: SocketAddr,
    /// Pairing token file [default: $XDG_CONFIG_HOME/cardroid/pairing.token].
    #[arg(long)]
    token_file: Option<PathBuf>,
    /// Stop after this many seconds (0 runs until Ctrl-C).
    #[arg(long, default_value_t = 0)]
    seconds: u64,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    let path = args
        .token_file
        .unwrap_or_else(|| cardroid_usb::known::config_dir().join("pairing.token"));
    let token = read_token(&path)?;
    let report = run_standin(args.key, &token, args.seconds)
        .await
        .context("the stand-in stopped")?;
    println!(
        "done: {} frames sent, {} statuses, {} touches, {} keys",
        report.frames_sent, report.statuses, report.touches, report.keys
    );
    Ok(())
}
