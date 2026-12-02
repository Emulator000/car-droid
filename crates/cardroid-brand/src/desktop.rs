// SPDX-License-Identifier: GPL-3.0-or-later
//! The app icon for desktop programs, rendered from what `assets/brand/icon.svg` holds (the
//! monogram's paths on the field-coloured tile, [`crate::mark_svg`] with `tile`): PNG at any
//! size, a Windows `.ico`, a macOS `.icns`, and for build scripts the Windows resource that
//! puts the icon and the program's name into an `.exe` (mingw `windres`). Feature `desktop`;
//! nothing here is written into the repository.

use std::path::{Path, PathBuf};

use svgtypes::{SimplePathSegment, SimplifyingPathParser};
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Rect, Transform};

use crate::{MONOGRAM_C, MONOGRAM_D, Palette, active_palette};

/// The sizes a Windows `.ico` carries (256 is the largest Windows shows).
pub const ICO_SIZES: [u32; 8] = [16, 20, 24, 32, 40, 48, 64, 256];

fn path(d: &str) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    for seg in SimplifyingPathParser::from(d) {
        match seg.ok()? {
            SimplePathSegment::MoveTo { x, y } => pb.move_to(x as f32, y as f32),
            SimplePathSegment::LineTo { x, y } => pb.line_to(x as f32, y as f32),
            SimplePathSegment::CurveTo {
                x1,
                y1,
                x2,
                y2,
                x,
                y,
            } => pb.cubic_to(
                x1 as f32, y1 as f32, x2 as f32, y2 as f32, x as f32, y as f32,
            ),
            SimplePathSegment::Quadratic { x1, y1, x, y } => {
                pb.quad_to(x1 as f32, y1 as f32, x as f32, y as f32)
            }
            SimplePathSegment::ClosePath => pb.close(),
        }
    }
    pb.finish()
}

fn paint(rgb: [u8; 3]) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(rgb[0], rgb[1], rgb[2], 255);
    p.anti_alias = true;
    p
}

/// The icon at `size`×`size` pixels for palette `p`: a rounded square (radius 22 %) in the
/// field colour, the monogram at 64 % on it, transparent around the corners. `None` for a size
/// of 0.
pub fn icon_pixmap(p: &Palette, size: u32) -> Option<Pixmap> {
    let mut pm = Pixmap::new(size, size)?;
    let s = size as f32 / 100.0;
    let colour = |k: &str| p.get(k).unwrap_or([0; 3]);
    // <rect width="100" height="100" rx="22"/>, as an SVG renderer draws it.
    let r = 22.0;
    let k = r * 0.552_284_8;
    let mut pb = PathBuilder::new();
    pb.move_to(r, 0.0);
    pb.line_to(100.0 - r, 0.0);
    pb.cubic_to(100.0 - r + k, 0.0, 100.0, r - k, 100.0, r);
    pb.line_to(100.0, 100.0 - r);
    pb.cubic_to(100.0, 100.0 - r + k, 100.0 - r + k, 100.0, 100.0 - r, 100.0);
    pb.line_to(r, 100.0);
    pb.cubic_to(r - k, 100.0, 0.0, 100.0 - r + k, 0.0, 100.0 - r);
    pb.line_to(0.0, r);
    pb.cubic_to(0.0, r - k, r - k, 0.0, r, 0.0);
    pb.close();
    let tile = pb
        .finish()
        .or_else(|| PathBuilder::from_rect(Rect::from_xywh(0.0, 0.0, 100.0, 100.0)?).into());
    let at = Transform::from_scale(s, s);
    if let Some(tile) = tile {
        pm.fill_path(&tile, &paint(colour("field")), FillRule::Winding, at, None);
    }
    // <g transform="translate(18 18) scale(0.64)">
    let mark = at.pre_translate(18.0, 18.0).pre_scale(0.64, 0.64);
    for (d, key) in [(MONOGRAM_C, "accent1"), (MONOGRAM_D, "accent2")] {
        if let Some(path) = path(d) {
            pm.fill_path(&path, &paint(colour(key)), FillRule::Winding, mark, None);
        }
    }
    Some(pm)
}

/// The icon as a PNG at `size`×`size`, in the active palette.
pub fn icon_png(size: u32) -> Vec<u8> {
    icon_pixmap(active_palette(), size.max(1))
        .and_then(|pm| pm.encode_png().ok())
        .unwrap_or_default()
}

/// A Windows icon file holding the icon at [`ICO_SIZES`], each as a PNG (Windows Vista and
/// later read PNG entries at every size).
pub fn icon_ico() -> Vec<u8> {
    let images: Vec<(u32, Vec<u8>)> = ICO_SIZES.iter().map(|&s| (s, icon_png(s))).collect();
    let mut out = Vec::new();
    out.extend(0u16.to_le_bytes()); // reserved
    out.extend(1u16.to_le_bytes()); // an icon
    out.extend((images.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * images.len() as u32;
    for (size, png) in &images {
        let side = if *size >= 256 { 0 } else { *size as u8 };
        out.extend([side, side, 0, 0]); // width, height, no palette, reserved
        out.extend(1u16.to_le_bytes()); // planes
        out.extend(32u16.to_le_bytes()); // bits per pixel
        out.extend((png.len() as u32).to_le_bytes());
        out.extend(offset.to_le_bytes());
        offset += png.len() as u32;
    }
    for (_, png) in images {
        out.extend(png);
    }
    out
}

/// A macOS icon file (`.icns`) holding the icon from 16 to 1024 pixels, each as a PNG.
pub fn icon_icns() -> Vec<u8> {
    const ENTRIES: [(&[u8; 4], u32); 10] = [
        (b"icp4", 16),
        (b"icp5", 32),
        (b"icp6", 64),
        (b"ic07", 128),
        (b"ic08", 256),
        (b"ic09", 512),
        (b"ic10", 1024),
        (b"ic11", 32),
        (b"ic12", 64),
        (b"ic13", 256),
    ];
    let mut body = Vec::new();
    for (kind, size) in ENTRIES {
        let png = icon_png(size);
        body.extend(kind);
        body.extend((png.len() as u32 + 8).to_be_bytes());
        body.extend(png);
    }
    let mut out = Vec::from(*b"icns");
    out.extend((body.len() as u32 + 8).to_be_bytes());
    out.extend(body);
    out
}

/// For a build script of a desktop program: when the target is Windows, writes the icon and a
/// resource script into `OUT_DIR`, compiles them with `windres` (`$WINDRES`, else the mingw
/// one for the target, else `windres`) and links the result into the program's executables,
/// with `name` as the program's description. Elsewhere it does nothing. Without `windres` the
/// program builds without an icon (a warning says so).
pub fn embed_windows_icon(name: &str) {
    println!("cargo:rerun-if-env-changed=WINDRES");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if let Err(e) = windows_resource(name) {
        println!("cargo:warning=no icon in the .exe: {e}");
    }
}

fn windows_resource(name: &str) -> Result<(), String> {
    let out = PathBuf::from(std::env::var("OUT_DIR").map_err(|e| e.to_string())?);
    let ico = out.join("cardroid.ico");
    std::fs::write(&ico, icon_ico()).map_err(|e| e.to_string())?;
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let numeric: Vec<u16> = version
        .split(['.', '-'])
        .take(3)
        .map(|p| p.parse().unwrap_or(0))
        .collect();
    let v = |i: usize| numeric.get(i).copied().unwrap_or(0);
    let quote = |s: &str| s.replace('"', "\"\"");
    let rc = format!(
        "1 ICON \"{ico}\"\n\
         1 VERSIONINFO\n\
         FILEVERSION {a},{b},{c},0\n\
         PRODUCTVERSION {a},{b},{c},0\n\
         BEGIN\n\
           BLOCK \"StringFileInfo\"\n\
           BEGIN\n\
             BLOCK \"040904B0\"\n\
             BEGIN\n\
               VALUE \"CompanyName\", \"Car Droid\"\n\
               VALUE \"FileDescription\", \"{name}\"\n\
               VALUE \"FileVersion\", \"{version}\"\n\
               VALUE \"ProductName\", \"Car Droid\"\n\
               VALUE \"ProductVersion\", \"{version}\"\n\
               VALUE \"LegalCopyright\", \"GPL-3.0-or-later\"\n\
             END\n\
           END\n\
           BLOCK \"VarFileInfo\"\n\
           BEGIN\n\
             VALUE \"Translation\", 0x409, 1200\n\
           END\n\
         END\n",
        ico = ico.display().to_string().replace('\\', "/"),
        a = v(0),
        b = v(1),
        c = v(2),
        name = quote(name),
        version = quote(&version),
    );
    let rc_path = out.join("cardroid.rc");
    std::fs::write(&rc_path, rc).map_err(|e| e.to_string())?;
    let obj = out.join("cardroid-resource.o");
    let windres = windres();
    let status = std::process::Command::new(&windres)
        .arg("--input")
        .arg(&rc_path)
        .arg("--output")
        .arg(&obj)
        .arg("--output-format=coff")
        .status()
        .map_err(|e| format!("cannot run {}: {e}", windres.display()))?;
    if !status.success() {
        return Err(format!("{} failed ({status})", windres.display()));
    }
    println!("cargo:rustc-link-arg-bins={}", obj.display());
    Ok(())
}

/// `$WINDRES`, else `<arch>-w64-mingw32-windres` when it is on `PATH`, else `windres`.
fn windres() -> PathBuf {
    if let Some(w) = std::env::var_os("WINDRES").filter(|w| !w.is_empty()) {
        return PathBuf::from(w);
    }
    let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_else(|_| "x86_64".into());
    let prefixed = format!("{arch}-w64-mingw32-windres");
    let on_path = std::env::var_os("PATH").is_some_and(|p| {
        std::env::split_paths(&p).any(|d| Path::new(&d).join(&prefixed).is_file())
    });
    PathBuf::from(if on_path { prefixed } else { "windres".into() })
}
