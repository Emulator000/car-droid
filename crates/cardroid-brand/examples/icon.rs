// SPDX-License-Identifier: GPL-3.0-or-later
//! Writes the app icon: `cargo run -p cardroid-brand --example icon > assets/brand/icon.svg`.

fn main() {
    print!(
        "{}",
        cardroid_brand::mark_svg(cardroid_brand::active_palette(), true)
    );
}
