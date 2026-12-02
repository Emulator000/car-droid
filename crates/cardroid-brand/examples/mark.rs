// SPDX-License-Identifier: GPL-3.0-or-later
//! Writes the mark: `cargo run -p cardroid-brand --example mark > assets/brand/mark.svg`.

fn main() {
    print!(
        "{}",
        cardroid_brand::mark_svg(cardroid_brand::active_palette(), false)
    );
}
