// SPDX-License-Identifier: GPL-3.0-or-later
//! Writes the desktop programs' icon into a folder (nothing of it is committed):
//! `cargo run -p cardroid-brand --features desktop --example desktop-icons -- <dir>` gives
//! `icon.ico` (Windows), `icon.icns` (macOS) and `icon-512.png`. The release script puts the
//! `.icns` into the macOS app bundles; the Windows `.exe` files carry the icon through their
//! build scripts (`cardroid_brand::desktop::embed_windows_icon`).

use cardroid_brand::desktop::{icon_icns, icon_ico, icon_png};

fn main() -> std::io::Result<()> {
    let dir = std::env::args_os()
        .nth(1)
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| ".".into());
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("icon.ico"), icon_ico())?;
    std::fs::write(dir.join("icon.icns"), icon_icns())?;
    std::fs::write(dir.join("icon-512.png"), icon_png(512))?;
    Ok(())
}
