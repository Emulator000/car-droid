//! Command line.

use std::ffi::OsString;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::str::FromStr;

use cardroid_keyagent::AgentConfig;
use cardroid_usb::selector::DeviceSelector;
use clap::{Parser, Subcommand};

/// What `cardroid-key-agent` was asked to do.
#[derive(Debug, Clone)]
pub enum Command {
    /// Run the relay.
    Run(Box<Args>),
    /// Measure the machine it runs on (a key) and exit.
    Measure(MeasureArgs),
}

/// `cardroid-key-agent measure`: the numbers that decide whether the agent fits on a key.
#[derive(Debug, Clone, Parser)]
#[command(
    name = "cardroid-key-agent measure",
    about = "Measure the machine (a key): AES speed or CPU load, then exit"
)]
pub struct MeasureArgs {
    #[command(subcommand)]
    pub what: Measure,
}

/// One measurement.
#[derive(Debug, Clone, PartialEq, Eq, Subcommand)]
pub enum Measure {
    /// AES-256-GCM and AES-128-GCM speed on 16 KiB records (the TLS ciphers the key runs)
    Aes {
        /// Seconds per cipher and direction
        #[arg(long, default_value_t = 5, value_parser = clap::value_parser!(u64).range(1..))]
        seconds: u64,
    },
    /// CPU load and available memory, one line per second, then a summary
    Cpu {
        /// Number of one-second samples
        #[arg(long, default_value_t = 300, value_parser = clap::value_parser!(u64).range(1..))]
        seconds: u64,
    },
}

/// Parses the command line: `measure ...` selects [`MeasureArgs`], anything else is the
/// relay's [`Args`].
///
/// # Errors
/// clap's usage errors (and its help and version output).
pub fn parse_command<I, T>(args: I) -> Result<Command, clap::Error>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let args: Vec<OsString> = args.into_iter().map(Into::into).collect();
    if args.get(1).is_some_and(|a| a == "measure") {
        let rest = std::iter::once(OsString::from("cardroid-key-agent measure"))
            .chain(args.into_iter().skip(2));
        MeasureArgs::try_parse_from(rest).map(Command::Measure)
    } else {
        Args::try_parse_from(args).map(|a| Command::Run(Box::new(a)))
    }
}

/// Where the car connects from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CarEndpoint {
    /// Listen on this address and serve one car connection at a time.
    TcpListen(SocketAddr),
    /// On a key: the USB accessory device, opened each time the vendor service connects
    /// through the shim (vendor mode).
    Accessory(PathBuf),
}

/// Where phones come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PhoneEndpoint {
    /// Listen on this address; every connection is a phone.
    TcpListen(SocketAddr),
    /// Watch for this USB device and switch it to accessory mode (the selector is the consent).
    Usb(DeviceSelector),
    /// On a key: the socket the preload shim connects the vendor service to (vendor mode).
    UnixListen(PathBuf),
}

/// A non-empty path after an endpoint's `kind:` prefix.
fn endpoint_path(kind: &str, path: &str) -> Result<PathBuf, String> {
    if path.is_empty() {
        Err(format!("{kind}: needs a path"))
    } else {
        Ok(PathBuf::from(path))
    }
}

impl FromStr for CarEndpoint {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        match s.split_once(':') {
            Some(("tcp-listen", addr)) => addr
                .parse()
                .map(CarEndpoint::TcpListen)
                .map_err(|e| format!("bad address `{addr}`: {e}")),
            Some(("accessory", path)) => {
                endpoint_path("accessory", path).map(CarEndpoint::Accessory)
            }
            _ => Err(format!(
                "unknown car endpoint `{s}` (use tcp-listen:<addr> or accessory:<device>)"
            )),
        }
    }
}

impl FromStr for PhoneEndpoint {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        match s.split_once(':') {
            Some(("tcp-listen", addr)) => addr
                .parse()
                .map(PhoneEndpoint::TcpListen)
                .map_err(|e| format!("bad address `{addr}`: {e}")),
            Some(("usb", sel)) => DeviceSelector::parse(sel)
                .map(PhoneEndpoint::Usb)
                .map_err(|e| e.to_string()),
            Some(("unix-listen", path)) => {
                endpoint_path("unix-listen", path).map(PhoneEndpoint::UnixListen)
            }
            _ => Err(format!(
                "unknown phone endpoint `{s}` (use tcp-listen:<addr>, usb:<selector> or \
                 unix-listen:<socket>)"
            )),
        }
    }
}

/// cardroid-key-agent: the key's relay, on a PC.
#[derive(Debug, Clone, Parser)]
#[command(
    name = "cardroid-key-agent",
    version,
    about,
    after_help = "`cardroid-key-agent measure --help` lists the measurements for a key."
)]
pub struct Args {
    /// Where the car connects: tcp-listen:<addr>, or on a key accessory:<device> (the USB
    /// accessory device, opened each time the vendor service connects through the shim).
    #[arg(long)]
    pub car: CarEndpoint,
    /// Where the phone comes from: tcp-listen:<addr> or usb:<selector> (path 3-5, serial:XYZ,
    /// vid:pid). A USB phone is switched to accessory mode only when named here. On a key,
    /// unix-listen:<socket>: the vendor service connects there through the preload shim.
    #[arg(long)]
    pub phone: PhoneEndpoint,
    /// Side channel address for the companion app and the mirror stand-in
    /// [default: 0.0.0.0 with the configuration's `side_port`, 5289 unless changed].
    #[arg(long)]
    pub side: Option<SocketAddr>,
    /// Agent configuration (TOML); defaults apply without it.
    #[arg(long)]
    pub config: Option<PathBuf>,
    /// Directory with hu_cert.pem/hu_key.pem (toward the phone) and md_cert.pem/md_key.pem
    /// (toward the car, unless --car-raa) [default: $XDG_CONFIG_HOME/cardroid/certs].
    #[arg(long)]
    pub certs: Option<PathBuf>,
    /// On a key: the vendor's raa.crt container, whose certificate and key the agent presents
    /// to the car instead of md_cert.pem/md_key.pem (the car keeps seeing the key's own).
    #[arg(long)]
    pub car_raa: Option<PathBuf>,
    /// Pairing token file, created with random bytes when missing
    /// [default: $XDG_CONFIG_HOME/cardroid/pairing.token].
    #[arg(long)]
    pub token_file: Option<PathBuf>,
    /// Directory with the `.cardroidscr` screens.
    #[arg(long)]
    pub screens: Option<PathBuf>,
    /// Log debug messages too.
    #[arg(long)]
    pub verbose: bool,
    /// On a key: a file on the key's own storage that keeps the session-level log lines and
    /// the kernel's last messages when a session ends, across the reboot that follows.
    #[arg(long)]
    pub blackbox: Option<PathBuf>,
}

impl Args {
    /// Checks the endpoints fit together: vendor mode (on a key) needs the accessory device
    /// as the car and the shim's socket as the phone, and neither works without the other.
    ///
    /// # Errors
    /// A message naming the two endpoints vendor mode needs.
    pub fn validate(&self) -> Result<(), String> {
        let accessory = matches!(self.car, CarEndpoint::Accessory(_));
        let unix = matches!(self.phone, PhoneEndpoint::UnixListen(_));
        if accessory == unix {
            Ok(())
        } else {
            Err(
                "vendor mode needs both --car accessory:<device> and --phone unix-listen:<socket>"
                    .into(),
            )
        }
    }

    /// Where TLS material is read from.
    pub fn certs_dir(&self) -> PathBuf {
        self.certs
            .clone()
            .unwrap_or_else(|| cardroid_usb::known::config_dir().join("certs"))
    }

    /// Where the side channel listens: `--side`, or every interface on the configuration's
    /// `side_port`.
    pub fn side_addr(&self, config: &AgentConfig) -> SocketAddr {
        self.side
            .unwrap_or_else(|| SocketAddr::from(([0, 0, 0, 0], config.side_port)))
    }

    /// Where the pairing token lives.
    pub fn token_path(&self) -> PathBuf {
        self.token_file
            .clone()
            .unwrap_or_else(|| cardroid_usb::known::config_dir().join("pairing.token"))
    }
}
