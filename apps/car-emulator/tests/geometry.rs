use std::path::PathBuf;

use car_emulator::cli::Args;
use car_emulator::geometry::Letterbox;
use clap::Parser;

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.2
}

#[test]
fn letterbox_fit_wide_window() {
    let l = Letterbox::fit((1280, 720), (1920, 800));
    assert!(
        close(l.w, 1422.2) && close(l.h, 800.0) && close(l.x, 248.9) && close(l.y, 0.0),
        "{l:?}"
    );
}

#[test]
fn letterbox_fit_tall_window() {
    let l = Letterbox::fit((1280, 720), (800, 1000));
    assert!(
        close(l.w, 800.0) && close(l.h, 450.0) && close(l.x, 0.0) && close(l.y, 275.0),
        "{l:?}"
    );
}

#[test]
fn letterbox_maps_center() {
    let l = Letterbox::fit((1280, 720), (1920, 800));
    assert_eq!(l.to_video(960.0, 400.0, (1280, 720)), Some((640, 360)));
    assert_eq!(l.to_video(l.x, l.y, (1280, 720)), Some((0, 0)));
    assert_eq!(
        l.to_video(l.x + l.w - 0.01, l.y + l.h - 0.01, (1280, 720)),
        Some((1279, 719))
    );
}

#[test]
fn letterbox_outside_is_none() {
    let l = Letterbox::fit((1280, 720), (1920, 800));
    assert_eq!(l.to_video(100.0, 400.0, (1280, 720)), None);
    assert_eq!(l.to_video(1900.0, 400.0, (1280, 720)), None);
}

#[test]
fn cli_defaults() {
    let a = Args::try_parse_from(["cardroid-car"]).unwrap();
    assert_eq!(
        (a.car.as_deref(), a.device.as_deref(), a.trace),
        (None, None, false)
    );
    assert_eq!(a.capture_dir(), None);
    assert!(
        a.certs_dir().ends_with("cardroid/certs"),
        "{:?}",
        a.certs_dir()
    );
}

#[test]
fn cli_capture_without_value() {
    let a = Args::try_parse_from(["cardroid-car", "--capture"]).unwrap();
    let dir = a.capture_dir().unwrap();
    let s = dir.to_string_lossy();
    assert!(
        s.starts_with("captures/") && s.len() == "captures/".len() + 15,
        "{s}"
    );
    let b = Args::try_parse_from([
        "cardroid-car",
        "--capture",
        "/tmp/x",
        "--device",
        "3-5",
        "--car",
        "compact-800x480",
        "--trace",
    ])
    .unwrap();
    assert_eq!(b.capture_dir(), Some(PathBuf::from("/tmp/x")));
    assert_eq!(
        (b.device.as_deref(), b.car.as_deref(), b.trace),
        (Some("3-5"), Some("compact-800x480"), true)
    );
}
