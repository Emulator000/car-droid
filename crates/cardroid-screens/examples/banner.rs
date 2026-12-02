// SPDX-License-Identifier: GPL-3.0-or-later
//! Writes the README's banner from the brand:
//! `cargo run -p cardroid-screens --example banner > assets/brand/banner.png`.

use std::io::Write;

use cardroid_screens::brand::{banner_image, encode_png};

fn main() {
    let img = banner_image(1280, 400, "Your phone's apps on the car's screen");
    let png = encode_png(&img, false).expect("encode");
    std::io::stdout().write_all(&png).expect("write");
}
