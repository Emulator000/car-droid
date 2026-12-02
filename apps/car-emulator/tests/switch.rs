// SPDX-License-Identifier: GPL-3.0-or-later
//! Switching the emulated car from the F1 panel or the control pipe: another screen, another
//! frame rate.

use car_emulator::geometry::window_for;
use car_emulator::runtime::{CarSwitch, screens, switched_car};
use cardroid_headunit::profile::CarProfile;

#[test]
fn another_screen_is_that_profile_whole() {
    let small = CarProfile::builtin("aftermarket-800x480").unwrap();
    let fhd = switched_car(&small, &CarSwitch::Screen("fhd-1920x1080".into())).unwrap();
    assert_eq!(fhd.name, "fhd-1920x1080");
    assert_eq!(fhd.display.resolution.size(), (1920, 1080));
    assert_eq!(fhd.display.fps, 60);
    assert!(switched_car(&small, &CarSwitch::Screen("nowhere-0x0".into())).is_err());
}

#[test]
fn another_frame_rate_keeps_the_screen() {
    let fhd = CarProfile::builtin("fhd-1920x1080").unwrap();
    let slow = switched_car(&fhd, &CarSwitch::Fps(30)).unwrap();
    assert_eq!(slow.name, "fhd-1920x1080");
    assert_eq!(slow.display.resolution.size(), (1920, 1080));
    assert_eq!(slow.display.fps, 30);
    // Android Auto knows 30 and 60 only.
    assert!(switched_car(&fhd, &CarSwitch::Fps(45)).is_err());
}

#[test]
fn the_screens_on_offer_go_from_small_to_big() {
    let s = screens();
    let names: Vec<&str> = s.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        [
            "compact-800x480",
            "aftermarket-800x480",
            "generic-1280x720",
            "fhd-1920x1080"
        ]
    );
    let labels: Vec<&str> = s.iter().map(|(_, l)| l.as_str()).collect();
    assert_eq!(
        labels,
        ["800×480 · 120", "800×480 · 170", "1280×720", "1920×1080"]
    );
}

#[test]
fn a_screen_bigger_than_the_desktop_gets_a_smaller_window() {
    // Fits: the car's own size.
    assert_eq!(window_for((800, 480), (1920, 1050)), (800, 480));
    // 1920x1080 on a 1920x1050 desktop: within 90 % of it, shape kept.
    assert_eq!(window_for((1920, 1080), (1920, 1050)), (1680, 945));
    // Nothing known of the desktop: the car's own size.
    assert_eq!(window_for((1920, 1080), (0, 0)), (1920, 1080));
}
