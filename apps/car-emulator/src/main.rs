//! cardroid-car: a desktop Android Auto head unit.

use anyhow::{Context, Result};
use car_emulator::app;
use car_emulator::cli::Args;
use car_emulator::runtime::{Backend, BackendConfig};
use car_emulator::video_worker::VideoWorker;
use clap::Parser;

use cardroid_headunit::profile::CarProfile;
use cardroid_usb::known::KnownDevices;
use cardroid_usb::selector::DeviceSelector;

fn main() -> Result<()> {
    let args = Args::parse();
    let default_filter = if args.trace {
        "info,cardroid::wire=debug"
    } else {
        "info"
    };
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| default_filter.into()),
        )
        .init();

    let car = match args.car.as_deref() {
        None => CarProfile::builtin(CarProfile::DEFAULT).expect("default profile"),
        Some(name) => match CarProfile::builtin(name) {
            Some(p) => p,
            None => CarProfile::load(std::path::Path::new(name))
                .with_context(|| format!("car profile `{name}`"))?,
        },
    };
    let selector = args
        .device
        .as_deref()
        .map(DeviceSelector::parse)
        .transpose()?;
    tracing::info!(car = %car.name, certs = %args.certs_dir().display(), "starting cardroid-car");
    let video = VideoWorker::spawn(4);
    let backend = Backend::start(BackendConfig {
        car: car.clone(),
        selector,
        tcp: args.tcp.clone(),
        certs_dir: args.certs_dir(),
        known_path: KnownDevices::default_path(),
        capture: args.capture_dir(),
        video: video.sender(),
        link_kbps: args.link_kbps,
        handshake_delay_ms: args.handshake_delay_ms,
        strict_usb: args.strict_usb,
    });
    if let Some(path) = args.control.clone() {
        car_emulator::control::spawn(path, backend.sender());
    }
    app::run(&car, &backend, &video, args.tcp.as_deref())
}
