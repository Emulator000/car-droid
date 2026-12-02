use car_emulator::cli::Args;
use clap::Parser;

#[test]
fn parses_tcp_option() {
    let a = Args::try_parse_from(["cardroid-car", "--tcp", "127.0.0.1:5277"]).unwrap();
    assert_eq!(a.tcp.as_deref(), Some("127.0.0.1:5277"));
    let b = Args::try_parse_from(["cardroid-car"]).unwrap();
    assert_eq!(b.tcp, None);
}

#[test]
fn tcp_excludes_device() {
    assert!(
        Args::try_parse_from(["cardroid-car", "--tcp", "127.0.0.1:5277", "--device", "3-5"])
            .is_err()
    );
}
