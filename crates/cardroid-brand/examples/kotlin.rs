// SPDX-License-Identifier: GPL-3.0-or-later
//! Writes the app's tokens: `cargo run -p cardroid-brand --example kotlin >
//! apps/companion/core/src/main/kotlin/app/cardroid/core/brand/BrandTokens.kt`.

fn main() {
    print!("{}", cardroid_brand::kotlin());
}
