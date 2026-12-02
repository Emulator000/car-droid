use cardroid_keyagent::AgentConfig;
use cardroid_usb::selector::DeviceSelector;
use clap::Parser;
use key_agent::cli::{Args, CarEndpoint, Command, Measure, PhoneEndpoint, parse_command};
use key_agent::token::{TokenError, load_or_create};

#[test]
fn parses_pc_mode() {
    let a = Args::try_parse_from([
        "cardroid-key-agent",
        "--car",
        "tcp-listen:127.0.0.1:5277",
        "--phone",
        "usb:3-5",
    ])
    .unwrap();
    assert_eq!(
        a.car,
        CarEndpoint::TcpListen("127.0.0.1:5277".parse().unwrap())
    );
    assert_eq!(
        a.phone,
        PhoneEndpoint::Usb(DeviceSelector::Path("3-5".into()))
    );
    assert_eq!(a.side, None);
    let b = Args::try_parse_from([
        "cardroid-key-agent",
        "--car",
        "tcp-listen:127.0.0.1:5277",
        "--phone",
        "tcp-listen:0.0.0.0:5288",
    ])
    .unwrap();
    assert_eq!(
        b.phone,
        PhoneEndpoint::TcpListen("0.0.0.0:5288".parse().unwrap())
    );
}

#[test]
fn side_defaults_to_the_config_port() {
    let base = ["--car", "tcp-listen:127.0.0.1:5277", "--phone", "usb:3-5"];
    let parse = |extra: &[&str]| {
        let mut args = vec!["cardroid-key-agent"];
        args.extend_from_slice(&base);
        args.extend_from_slice(extra);
        Args::try_parse_from(args).unwrap()
    };
    let defaults = AgentConfig::default();
    let moved = AgentConfig {
        side_port: 6000,
        ..AgentConfig::default()
    };
    let a = parse(&[]);
    assert_eq!(a.side_addr(&defaults), "0.0.0.0:5289".parse().unwrap());
    assert_eq!(a.side_addr(&moved), "0.0.0.0:6000".parse().unwrap());
    let b = parse(&["--side", "127.0.0.1:7000"]);
    assert_eq!(b.side_addr(&moved), "127.0.0.1:7000".parse().unwrap());
}

#[test]
fn parses_measure_commands() {
    let aes = parse_command(["cardroid-key-agent", "measure", "aes", "--seconds", "2"]).unwrap();
    match aes {
        Command::Measure(m) => assert_eq!(m.what, Measure::Aes { seconds: 2 }),
        other => panic!("expected a measure command, got {other:?}"),
    }
    let cpu = parse_command(["cardroid-key-agent", "measure", "cpu"]).unwrap();
    match cpu {
        Command::Measure(m) => assert_eq!(m.what, Measure::Cpu { seconds: 300 }),
        other => panic!("expected a measure command, got {other:?}"),
    }
    assert!(parse_command(["cardroid-key-agent", "measure"]).is_err());
    assert!(parse_command(["cardroid-key-agent", "measure", "gpu"]).is_err());
}

#[test]
fn run_args_still_parse() {
    let c = parse_command([
        "cardroid-key-agent",
        "--car",
        "tcp-listen:127.0.0.1:5277",
        "--phone",
        "usb:3-5",
    ])
    .unwrap();
    match c {
        Command::Run(a) => assert_eq!(
            a.car,
            CarEndpoint::TcpListen("127.0.0.1:5277".parse().unwrap())
        ),
        other => panic!("expected a run command, got {other:?}"),
    }
}

#[test]
fn parses_vendor_mode() {
    let a = Args::try_parse_from([
        "cardroid-key-agent",
        "--car",
        "accessory:/dev/usb_accessory",
        "--phone",
        "unix-listen:/tmp/cardroid-vendor.sock",
    ])
    .unwrap();
    assert_eq!(a.car, CarEndpoint::Accessory("/dev/usb_accessory".into()));
    assert_eq!(
        a.phone,
        PhoneEndpoint::UnixListen("/tmp/cardroid-vendor.sock".into())
    );
    assert_eq!(a.validate(), Ok(()));
    assert!(
        Args::try_parse_from([
            "cardroid-key-agent",
            "--car",
            "accessory:",
            "--phone",
            "usb:3-5"
        ])
        .is_err()
    );
    assert!(
        Args::try_parse_from([
            "cardroid-key-agent",
            "--car",
            "tcp-listen:127.0.0.1:1",
            "--phone",
            "unix-listen:"
        ])
        .is_err()
    );
}

#[test]
fn parses_car_raa() {
    let base = [
        "cardroid-key-agent",
        "--car",
        "accessory:/dev/usb_accessory",
        "--phone",
        "unix-listen:/tmp/cardroid-vendor.sock",
    ];
    assert_eq!(Args::try_parse_from(base).unwrap().car_raa, None);
    let a = Args::try_parse_from(
        base.iter()
            .copied()
            .chain(["--car-raa", "/tmp/app/raa.crt"]),
    )
    .unwrap();
    assert_eq!(a.car_raa, Some("/tmp/app/raa.crt".into()));
}

#[test]
fn vendor_mode_needs_both_ends() {
    let parse = |car: &str, phone: &str| {
        Args::try_parse_from(["cardroid-key-agent", "--car", car, "--phone", phone]).unwrap()
    };
    let expected = Err(
        "vendor mode needs both --car accessory:<device> and --phone unix-listen:<socket>"
            .to_string(),
    );
    assert_eq!(
        parse("accessory:/dev/usb_accessory", "tcp-listen:0.0.0.0:5288").validate(),
        expected
    );
    assert_eq!(
        parse(
            "tcp-listen:127.0.0.1:5277",
            "unix-listen:/tmp/cardroid-vendor.sock"
        )
        .validate(),
        expected
    );
    assert_eq!(
        parse("tcp-listen:127.0.0.1:5277", "usb:3-5").validate(),
        Ok(())
    );
}

#[test]
fn rejects_unknown_endpoint_kind() {
    for (car, phone) in [
        ("serial:/dev/ttyUSB0", "usb:3-5"),
        ("tcp-listen:127.0.0.1:5277", "bluetooth:aa"),
        ("tcp-listen:not-an-address", "usb:3-5"),
        ("tcp-listen:127.0.0.1:5277", "usb:nonsense"),
    ] {
        assert!(
            Args::try_parse_from(["cardroid-key-agent", "--car", car, "--phone", phone]).is_err(),
            "{car} {phone}"
        );
    }
}

#[cfg(unix)]
#[test]
fn token_file_created_with_private_mode() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nested/pairing.token");
    let first = load_or_create(&path).unwrap();
    assert_eq!(first.len(), 32);
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    assert_eq!(load_or_create(&path).unwrap(), first);
}

#[test]
fn empty_token_file_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pairing.token");
    std::fs::write(&path, b"").unwrap();
    assert!(matches!(load_or_create(&path), Err(TokenError::Empty(_))));
}
