// SPDX-License-Identifier: GPL-3.0-or-later
//! The control pipe's commands: car touches, keys and states typed as lines.

use car_emulator::control::parse_line;
use cardroid_headunit::events::{HuCommand, TouchAction};

fn touch(action: TouchAction, x: u32, y: u32) -> HuCommand {
    HuCommand::Touch { action, x, y }
}

#[test]
fn a_tap_is_a_press_and_a_release() {
    assert_eq!(
        parse_line("tap 640 360").unwrap(),
        vec![
            touch(TouchAction::Down, 640, 360),
            touch(TouchAction::Up, 640, 360)
        ]
    );
}

#[test]
fn gestures_are_spelled_out() {
    assert_eq!(
        parse_line("down 10 20").unwrap(),
        vec![touch(TouchAction::Down, 10, 20)]
    );
    assert_eq!(
        parse_line("move 30 40").unwrap(),
        vec![touch(TouchAction::Move, 30, 40)]
    );
    assert_eq!(
        parse_line("up 30 40").unwrap(),
        vec![touch(TouchAction::Up, 30, 40)]
    );
}

#[test]
fn keys_and_car_states() {
    assert_eq!(
        parse_line("key 4").unwrap(),
        vec![
            HuCommand::Key {
                keycode: 4,
                down: true
            },
            HuCommand::Key {
                keycode: 4,
                down: false
            }
        ]
    );
    assert_eq!(
        parse_line("drive on").unwrap(),
        vec![HuCommand::SetDriving(true)]
    );
    assert_eq!(
        parse_line("night off").unwrap(),
        vec![HuCommand::SetNight(false)]
    );
    assert_eq!(
        parse_line("camera on").unwrap(),
        vec![HuCommand::SetCamera(true)]
    );
}

#[test]
fn blank_lines_and_comments_do_nothing_and_mistakes_are_explained() {
    assert!(parse_line("").unwrap().is_empty());
    assert!(parse_line("# hold the corner").unwrap().is_empty());
    assert!(parse_line("tap 10").unwrap_err().contains("tap X Y"));
    assert!(parse_line("fly 1 2").unwrap_err().contains("unknown"));
    assert!(parse_line("drive maybe").unwrap_err().contains("on or off"));
}

#[test]
fn the_screen_and_the_frame_rate_switch_the_car() {
    use car_emulator::control::parse_command;
    use car_emulator::runtime::{BackendCmd, CarSwitch};
    assert_eq!(
        parse_command("car fhd-1920x1080").unwrap(),
        vec![BackendCmd::SwitchCar(CarSwitch::Screen(
            "fhd-1920x1080".into()
        ))]
    );
    assert_eq!(
        parse_command("fps 60").unwrap(),
        vec![BackendCmd::SwitchCar(CarSwitch::Fps(60))]
    );
    assert!(parse_command("fps 45").is_err());
    assert!(parse_command("car nowhere-0x0").is_err());
    assert!(parse_command("car").is_err());
    // Every other line is the car's own, as before.
    assert_eq!(
        parse_command("night on").unwrap(),
        vec![BackendCmd::Hu(HuCommand::SetNight(true))]
    );
}
