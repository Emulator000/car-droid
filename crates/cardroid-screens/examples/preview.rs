// SPDX-License-Identifier: GPL-3.0-or-later
//! Writes a built-in screen as a PNG to look at:
//! `cargo run -p cardroid-screens --example preview -- <kind> <width>x<height> [night] <out.png>`
//! (kind: waiting, paused, error, home, home-aa-only).

use cardroid_screens::brand::encode_png;
use cardroid_screens::{KINDS, default_image};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let kind = KINDS
        .into_iter()
        .find(|k| Some(k.name()) == args.first().map(String::as_str))
        .expect("kind: waiting, paused, error, home or home-aa-only");
    let (w, h) = args
        .get(1)
        .and_then(|s| s.split_once('x'))
        .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
        .expect("size: <width>x<height>");
    let night = args.iter().any(|a| a == "night");
    let out = args.last().expect("output path");
    let png = encode_png(&default_image(kind, w, h, night), false).expect("encode");
    std::fs::write(out, png).expect("write");
}
