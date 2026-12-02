// SPDX-License-Identifier: GPL-3.0-or-later
//! Writes `web/tokens.css`: `cargo run -p cardroid-brand --example css > web/tokens.css`.

fn main() {
    print!("{}", cardroid_brand::css());
}
