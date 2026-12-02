// SPDX-License-Identifier: GPL-3.0-or-later
//! Writes the app's adaptive icon layers into `apps/companion/app/src/main/res/drawable/` and its
//! brand colours into `res/values/brand_colours.xml`:
//! `cargo run -p cardroid-brand --example android-icon` (from the repository root).

use cardroid_brand::{IconLayer, active_palette, android_colours, android_icon};

fn main() -> std::io::Result<()> {
    let dir = std::path::Path::new("apps/companion/app/src/main/res/drawable");
    for (layer, file) in [
        (IconLayer::Background, "ic_launcher_background.xml"),
        (IconLayer::Foreground, "ic_launcher_foreground.xml"),
        (IconLayer::Monochrome, "ic_launcher_monochrome.xml"),
    ] {
        std::fs::write(dir.join(file), android_icon(active_palette(), layer))?;
    }
    std::fs::write(
        "apps/companion/app/src/main/res/values/brand_colours.xml",
        android_colours(active_palette()),
    )?;
    Ok(())
}
