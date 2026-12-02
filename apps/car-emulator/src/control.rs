// SPDX-License-Identifier: GPL-3.0-or-later
//! A control pipe for scripted test rounds: car touches, keys and states written as lines to a
//! named pipe (`mkfifo`), as if the driver used the emulator's window. One command per line:
//! `tap X Y`, `down X Y`, `move X Y`, `up X Y` (the car's touchscreen pixels, as the profile
//! gives them: 1920x1080 for `fhd-1920x1080`), `key CODE` (an Android keycode,
//! pressed and released), `drive on|off`, `night on|off`, `camera on|off` (the car takes its
//! screen as for a reverse camera, then gives it back), `car NAME` and `fps 30|60` (another
//! car: the session starts again); `#` starts a comment.

use std::io::BufRead;
use std::path::PathBuf;

use cardroid_headunit::events::{HuCommand, TouchAction};

use crate::runtime::{BackendCmd, BackendSender, CarSwitch};

/// The commands one line asks for (none for a blank line or a comment).
pub fn parse_line(line: &str) -> Result<Vec<HuCommand>, String> {
    let line = line.split('#').next().unwrap_or("").trim();
    let words: Vec<&str> = line.split_whitespace().collect();
    let Some((&verb, rest)) = words.split_first() else {
        return Ok(Vec::new());
    };
    let point = |usage: &str| -> Result<(u32, u32), String> {
        match rest {
            [x, y] => Ok((
                x.parse()
                    .map_err(|_| format!("{usage}: X must be a number"))?,
                y.parse()
                    .map_err(|_| format!("{usage}: Y must be a number"))?,
            )),
            _ => Err(format!("usage: {usage}")),
        }
    };
    let switch = |usage: &str| -> Result<bool, String> {
        match rest {
            ["on"] => Ok(true),
            ["off"] => Ok(false),
            _ => Err(format!("usage: {usage}, with on or off")),
        }
    };
    let touch = |action, (x, y)| HuCommand::Touch { action, x, y };
    Ok(match verb {
        "tap" => {
            let p = point("tap X Y")?;
            vec![touch(TouchAction::Down, p), touch(TouchAction::Up, p)]
        }
        "down" => vec![touch(TouchAction::Down, point("down X Y")?)],
        "move" => vec![touch(TouchAction::Move, point("move X Y")?)],
        "up" => vec![touch(TouchAction::Up, point("up X Y")?)],
        "key" => {
            let keycode = match rest {
                [k] => k
                    .parse()
                    .map_err(|_| "key CODE: CODE must be a number".to_string())?,
                _ => return Err("usage: key CODE".into()),
            };
            vec![
                HuCommand::Key {
                    keycode,
                    down: true,
                },
                HuCommand::Key {
                    keycode,
                    down: false,
                },
            ]
        }
        "drive" => vec![HuCommand::SetDriving(switch("drive")?)],
        "night" => vec![HuCommand::SetNight(switch("night")?)],
        // The reverse camera: the car takes its screen, then gives it back.
        "camera" => vec![HuCommand::SetCamera(switch("camera")?)],
        // `ui margins L T R B`, `ui insets L T R B` or `ui reset`: what the phone must leave alone.
        "ui" => {
            let usage = "usage: ui margins|insets LEFT TOP RIGHT BOTTOM, or ui reset";
            let four = |v: &[&str]| -> Result<[u32; 4], String> {
                let n: Vec<u32> = v
                    .iter()
                    .map(|s| s.parse().map_err(|_| usage.to_string()))
                    .collect::<Result<_, _>>()?;
                n.try_into().map_err(|_| usage.to_string())
            };
            match rest {
                ["reset"] => vec![HuCommand::UiConfig {
                    margins: [0; 4],
                    insets: [0; 4],
                }],
                ["margins", v @ ..] => vec![HuCommand::UiConfig {
                    margins: four(v)?,
                    insets: [0; 4],
                }],
                ["insets", v @ ..] => vec![HuCommand::UiConfig {
                    margins: [0; 4],
                    insets: four(v)?,
                }],
                _ => return Err(usage.into()),
            }
        }
        other => return Err(format!("unknown command `{other}`")),
    })
}

/// The backend commands one line asks for: [`parse_line`]'s car commands, and `car NAME` (another
/// built-in car profile: screen, density, frame rate) or `fps 30|60`, which start the session
/// again as that car.
pub fn parse_command(line: &str) -> Result<Vec<BackendCmd>, String> {
    let words: Vec<&str> = line
        .split('#')
        .next()
        .unwrap_or("")
        .split_whitespace()
        .collect();
    match words.as_slice() {
        ["car", name] => {
            if cardroid_headunit::profile::CarProfile::builtin(name).is_none() {
                let names: Vec<&str> =
                    cardroid_headunit::profile::CarProfile::builtin_names().collect();
                return Err(format!(
                    "no built-in car `{name}` (there are {})",
                    names.join(", ")
                ));
            }
            Ok(vec![BackendCmd::SwitchCar(CarSwitch::Screen(
                (*name).to_string(),
            ))])
        }
        ["car", ..] => Err("usage: car NAME".into()),
        ["fps", n] => match *n {
            "30" => Ok(vec![BackendCmd::SwitchCar(CarSwitch::Fps(30))]),
            "60" => Ok(vec![BackendCmd::SwitchCar(CarSwitch::Fps(60))]),
            _ => Err("usage: fps 30|60".into()),
        },
        ["fps", ..] => Err("usage: fps 30|60".into()),
        _ => Ok(parse_line(line)?.into_iter().map(BackendCmd::Hu).collect()),
    }
}

/// Reads the pipe at `path` for as long as the emulator runs, reopening it after each writer.
pub fn spawn(path: PathBuf, sender: BackendSender) {
    let spawned = std::thread::Builder::new().name("cardroid-control".into()).spawn(move || {
        loop {
            let file = match std::fs::File::open(&path) {
                Ok(f) => f,
                Err(e) => {
                    tracing::warn!(path = %path.display(), error = %e, "control pipe unavailable");
                    return;
                }
            };
            for line in std::io::BufReader::new(file).lines() {
                let Ok(line) = line else { break };
                match parse_command(&line) {
                    Ok(cmds) => {
                        for cmd in cmds {
                            sender.send(cmd);
                        }
                    }
                    Err(e) => tracing::warn!(line = %line, "control: {e}"),
                }
            }
        }
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "cannot start the control pipe");
    }
}
