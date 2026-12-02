//! Key screens on the PC: renders the default screens, loads custom pictures and encodes
//! them as H.264 [`Screen`]s the key agent plays on the car (the key has no encoder).
//!
//! The default screens follow Car Droid's design system, direction "Pop Geometry" (colours
//! from `assets/brand/tokens.json` and the active palette): a colour field with big shapes in
//! the corner, the monogram and the title on top, Unbounded headlines, flat panels. See
//! [`brand`], which also draws the pictures of a key's vendor software. The fonts are the
//! brand's, `assets/brand/fonts/` (SIL OFL 1.1, `OFL-*.txt` there).

pub mod brand;

use std::path::{Path, PathBuf};

use brand::{
    Align, disc, draw_corner_shapes, draw_header, draw_pill, draw_text, fill, fonts, look, quarter,
    rounded_rect, stroke,
};
use cardroid_keyagent::screens::{self, Screen, ScreenKind};
use fontdue::Font;
use openh264::OpenH264API;
use openh264::encoder::{Encoder, EncoderConfig, FrameRate, Profile};
use openh264::formats::{RgbaSliceU8, YUVBuffer};
use tiny_skia::{
    Color, FillRule, FilterQuality, IntSize, Paint, PathBuilder, Pixmap, PixmapPaint, Transform,
};

/// The video sizes a car can negotiate; one screen is made per size.
pub const SIZES: [(u32, u32); 3] = [(800, 480), (1280, 720), (1920, 1080)];

/// Every kind of screen.
pub const KINDS: [ScreenKind; 6] = [
    ScreenKind::Waiting,
    ScreenKind::Paused,
    ScreenKind::Error,
    ScreenKind::Home,
    ScreenKind::HomeAaOnly,
    ScreenKind::Starting,
];

/// The longest side of a picture `load_png` accepts, read from the header before decoding.
pub const MAX_SIDE: u32 = 8192;

/// The most frames a sequence may have (the agent keeps a whole screen in memory).
pub const MAX_FRAMES: usize = 600;

/// Why a screen could not be made.
#[derive(Debug, thiserror::Error)]
pub enum ScreensError {
    #[error("cannot read {}: {reason}", path.display())]
    Io { path: PathBuf, reason: String },
    #[error("{} is not a usable PNG: {reason}", path.display())]
    Png { path: PathBuf, reason: String },
    #[error("{} is {width}x{height}: pictures may be at most {MAX_SIDE} pixels on a side", path.display())]
    TooLarge {
        path: PathBuf,
        width: u32,
        height: u32,
    },
    #[error("no frames")]
    NoFrames,
    #[error("a screen needs between 1 and {MAX_FRAMES} frames, got {0}")]
    TooManyFrames(usize),
    #[error("the frame rate must be between 1 and 255")]
    BadFps,
    #[error("the size {width}x{height} is not even")]
    OddSize { width: u32, height: u32 },
    #[error("the frames do not all have the same size")]
    MixedSizes,
    #[error("the image data does not match its size")]
    BadImage,
    #[error("H.264 encoding failed: {0}")]
    Encode(String),
    #[error("the encoder gave no SPS and PPS, or no keyframe first")]
    NoKeyframe,
    #[error("`{prefix}` has frames {found} but {missing} is missing (frames count from 000)")]
    SequenceGap {
        prefix: String,
        found: String,
        missing: String,
    },
    #[error("`{prefix}.png` and the sequence `{prefix}-NNN.png` both exist: keep one")]
    Ambiguous { prefix: String },
    #[error("invalid brand profile: {0}")]
    BadBrand(String),
    #[error("PNG encoding failed: {0}")]
    PngEncode(String),
}

/// A picture: `width * height` pixels of straight RGBA, row by row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl ScreenImage {
    fn black(width: u32, height: u32) -> ScreenImage {
        let mut rgba = vec![0; width as usize * height as usize * 4];
        for px in rgba.chunks_mut(4) {
            px[3] = 255;
        }
        ScreenImage {
            width,
            height,
            rgba,
        }
    }

    fn valid(&self) -> bool {
        self.width > 0
            && self.height > 0
            && (self.width as usize)
                .checked_mul(self.height as usize)
                .and_then(|n| n.checked_mul(4))
                == Some(self.rgba.len())
    }
}

// ---------------------------------------------------------------------------------------
// Default screens

/// A status screen's words: the header's label, the headline and the line under it.
fn words(kind: ScreenKind) -> (&'static str, &'static str, &'static str) {
    match kind {
        ScreenKind::Waiting => (
            "Waiting",
            "Connect your phone",
            "The key is ready and waiting for the phone.",
        ),
        ScreenKind::Paused => (
            "Paused",
            "Paused while driving",
            "Car Droid pauses video while the car moves.",
        ),
        ScreenKind::Error => (
            "Error",
            "Something went wrong",
            "Unplug the key and plug it back in.",
        ),
        ScreenKind::Starting => (
            "Starting",
            "Starting Car Droid",
            "Your phone's apps appear in a moment.",
        ),
        ScreenKind::Home | ScreenKind::HomeAaOnly => ("Home", "", ""),
    }
}

fn colour(c: [u8; 3]) -> Color {
    Color::from_rgba8(c[0], c[1], c[2], 255)
}

// ---------------------------------------------------------------------------------------
// The home screen

fn fill_path(pm: &mut Pixmap, path: Option<tiny_skia::Path>, c: [u8; 3]) {
    let Some(path) = path else {
        return;
    };
    let mut paint = Paint::default();
    paint.set_color(colour(c));
    paint.anti_alias = true;
    pm.fill_path(
        &path,
        &paint,
        FillRule::Winding,
        Transform::identity(),
        None,
    );
}

/// Android Auto's tile: a navigation arrow.
pub(crate) fn draw_arrow(pm: &mut Pixmap, cx: f32, cy: f32, s: f32, c: [u8; 3]) {
    let mut b = PathBuilder::new();
    b.move_to(cx, cy - s * 0.5);
    b.line_to(cx + s * 0.38, cy + s * 0.45);
    b.line_to(cx, cy + s * 0.25);
    b.line_to(cx - s * 0.38, cy + s * 0.45);
    b.close();
    fill_path(pm, b.finish(), c);
}

/// The key's home screen: the field with its corner shapes, the mark and the title, a headline,
/// then two panels at [`cardroid_keyagent::home`]'s areas (the agent hit-tests the same areas):
/// Android Auto on an ink panel with a navigation arrow, Car Droid (the phone's apps) on a paper
/// panel with the brand's shapes, or an outline when it cannot be offered; then a line saying
/// Android Auto opens by itself.
fn home_image(
    width: u32,
    height: u32,
    night: bool,
    title: Option<&str>,
    phone_apps: bool,
) -> ScreenImage {
    let Some(mut pm) = Pixmap::new(width.max(1), height.max(1)) else {
        return ScreenImage::black(width, height);
    };
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let look = look(night);
    pm.fill(colour(look.field));
    draw_corner_shapes(&mut pm, &look);
    draw_header(&mut pm, &look, title);
    let fonts = fonts();
    if let Some(f) = fonts {
        draw_text(
            &mut pm,
            &f.headline,
            "Choose what the car shows",
            w * brand::MARGIN,
            h * 0.29,
            h * 0.062,
            0.0,
            w * 0.6,
            Align::Left,
            look.on_field,
        );
    }
    for (tile, area) in cardroid_keyagent::home::TILES {
        let (x, y) = (area.left * w, area.top * h);
        let (tw, th) = ((area.right - area.left) * w, (area.bottom - area.top) * h);
        let car_droid = tile == cardroid_keyagent::home::Tile::PhoneApps;
        let radius = h * 0.021;
        let pad = h * 0.042;
        let (ink, quiet) = match (car_droid, phone_apps) {
            (true, true) => {
                fill(
                    &mut pm,
                    rounded_rect(x, y, tw, th, radius),
                    look.paper,
                    None,
                );
                // The brand's shapes, clipped by the panel: a disc off its corner and a quarter
                // circle beside it.
                let mut clip = tiny_skia::Mask::new(pm.width(), pm.height());
                if let (Some(m), Some(panel)) = (clip.as_mut(), rounded_rect(x, y, tw, th, radius))
                {
                    m.fill_path(&panel, FillRule::Winding, true, Transform::identity());
                }
                let r = th * 0.3;
                fill(&mut pm, disc(x + tw, y, r), look.shape1, clip.as_ref());
                let q = th * 0.13;
                fill(
                    &mut pm,
                    quarter(x + tw - r - q * 0.4, y + q * 1.6, q),
                    look.shape2,
                    clip.as_ref(),
                );
                (look.ink, mix(look.ink, look.paper, 0.7))
            }
            (true, false) => {
                stroke(
                    &mut pm,
                    rounded_rect(x, y, tw, th, radius),
                    look.on_field_muted,
                    0.5,
                    (h / 360.0).max(1.0),
                );
                (look.on_field_muted, look.on_field_muted)
            }
            (false, _) => {
                fill(&mut pm, rounded_rect(x, y, tw, th, radius), look.ink, None);
                let r = th * 0.1;
                stroke(
                    &mut pm,
                    disc(x + tw - pad - r, y + pad + r, r),
                    look.on_field_muted,
                    0.45,
                    r * 0.32,
                );
                draw_arrow(
                    &mut pm,
                    x + pad + th * 0.09,
                    y + pad + th * 0.1,
                    th * 0.2,
                    look.paper,
                );
                (look.paper, mix(look.paper, look.ink, 0.7))
            }
        };
        let Some(f) = fonts else { continue };
        let (name, line_under) = match (car_droid, phone_apps) {
            (true, true) => ("Car Droid", "Apps, web and video from your phone"),
            (true, false) => ("Car Droid", "Not available now"),
            (false, _) => ("Android Auto", "Maps, calls and music"),
        };
        let body = h * 0.028;
        let body_baseline = y + th - pad;
        draw_text(
            &mut pm,
            &f.text,
            line_under,
            x + pad,
            body_baseline,
            body,
            0.0,
            tw - 2.0 * pad,
            Align::Left,
            quiet,
        );
        draw_text(
            &mut pm,
            &f.title,
            name,
            x + pad,
            body_baseline - body * 1.9,
            h * 0.058,
            0.0,
            tw - 2.0 * pad,
            Align::Left,
            ink,
        );
    }
    if let Some(f) = fonts {
        draw_text(
            &mut pm,
            &f.text,
            "Android Auto opens by itself in 10 seconds",
            w * brand::MARGIN,
            h * 0.93,
            h * 0.026,
            0.0,
            w * 0.84,
            Align::Left,
            look.on_field_muted,
        );
    }
    let mut rgba = pm.take();
    for px in rgba.chunks_mut(4) {
        px[3] = 255;
    }
    ScreenImage {
        width: width.max(1),
        height: height.max(1),
        rgba,
    }
}

/// `share` of `a` and the rest of `b`.
fn mix(a: [u8; 3], b: [u8; 3], share: f32) -> [u8; 3] {
    let mut out = [0; 3];
    for i in 0..3 {
        out[i] = (f32::from(a[i]) * share + f32::from(b[i]) * (1.0 - share)).round() as u8;
    }
    out
}

/// Alpha-blends a coverage bitmap onto an opaque pixmap.
fn blend(pm: &mut Pixmap, x: i32, y: i32, w: usize, h: usize, coverage: &[u8], c: [u8; 3]) {
    let (pw, ph) = (pm.width() as i32, pm.height() as i32);
    let data = pm.data_mut();
    for row in 0..h {
        let py = y + row as i32;
        if py < 0 || py >= ph {
            continue;
        }
        for col in 0..w {
            let px = x + col as i32;
            let a = u32::from(coverage[row * w + col]);
            if px < 0 || px >= pw || a == 0 {
                continue;
            }
            let i = (py as usize * pw as usize + px as usize) * 4;
            for k in 0..3 {
                let old = u32::from(data[i + k]);
                data[i + k] = ((u32::from(c[k]) * a + old * (255 - a)) / 255) as u8;
            }
        }
    }
}

/// Width of `text` at `size`, kerning and `tracking` (a fraction of `size` after each glyph)
/// included.
fn run_width(font: &Font, text: &str, size: f32, tracking: f32) -> f32 {
    let mut width = 0.0;
    let mut prev = None;
    for ch in text.chars() {
        if let Some(p) = prev {
            width += font.horizontal_kern(p, ch, size).unwrap_or(0.0) + tracking * size;
        }
        width += font.metrics(ch, size).advance_width;
        prev = Some(ch);
    }
    width
}

/// Draws `text` from `x` on `baseline` onto an opaque pixmap; returns where it ends.
#[allow(clippy::too_many_arguments)]
fn draw_run(
    pm: &mut Pixmap,
    font: &Font,
    text: &str,
    size: f32,
    tracking: f32,
    x: f32,
    baseline: f32,
    c: [u8; 3],
) -> f32 {
    let mut x = x;
    let mut prev = None;
    for ch in text.chars() {
        if let Some(p) = prev {
            x += font.horizontal_kern(p, ch, size).unwrap_or(0.0) + tracking * size;
        }
        let (m, bitmap) = font.rasterize(ch, size);
        let gx = (x + m.xmin as f32).round() as i32;
        let gy = (baseline - m.height as f32 - m.ymin as f32).round() as i32;
        blend(pm, gx, gy, m.width, m.height, &bitmap, c);
        x += m.advance_width;
        prev = Some(ch);
    }
    x
}

/// The built-in screen of `kind` at `width`×`height`, with the brand's mark and
/// [`brand::DEFAULT_TITLE`] at the top: see [`default_image_titled`].
pub fn default_image(kind: ScreenKind, width: u32, height: u32, night: bool) -> ScreenImage {
    default_image_titled(kind, width, height, night, Some(brand::DEFAULT_TITLE))
}

/// The built-in screen of `kind` at `width`×`height`: the field with its corner shapes, the
/// mark and `title` (none without a title), then a pill with the screen's label (accent 2, or
/// the error colour), a headline and a line, left-aligned.
pub fn default_image_titled(
    kind: ScreenKind,
    width: u32,
    height: u32,
    night: bool,
    title: Option<&str>,
) -> ScreenImage {
    match kind {
        ScreenKind::Home => return home_image(width, height, night, title, true),
        ScreenKind::HomeAaOnly => return home_image(width, height, night, title, false),
        _ => {}
    }
    let Some(mut pm) = Pixmap::new(width.max(1), height.max(1)) else {
        return ScreenImage::black(width, height);
    };
    let look = look(night);
    pm.fill(colour(look.field));
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    draw_corner_shapes(&mut pm, &look);
    draw_header(&mut pm, &look, title);
    let (label, headline, line) = words(kind);
    let m = w * brand::MARGIN;
    let pill = if kind == ScreenKind::Error {
        look.error
    } else {
        look.shape2
    };
    draw_pill(&mut pm, label, m, h * 0.42, h * 0.026, pill, look.ink);
    if let Some(f) = fonts() {
        draw_text(
            &mut pm,
            &f.headline,
            headline,
            m,
            h * 0.6,
            h * 0.085,
            0.0,
            w * 0.84,
            Align::Left,
            look.on_field,
        );
        draw_text(
            &mut pm,
            &f.text,
            line,
            m,
            h * 0.69,
            h * 0.038,
            0.0,
            w * 0.84,
            Align::Left,
            look.on_field_muted,
        );
    }
    let mut rgba = pm.take();
    // Opaque everywhere, so premultiplied and straight are the same.
    for px in rgba.chunks_mut(4) {
        px[3] = 255;
    }
    ScreenImage {
        width: width.max(1),
        height: height.max(1),
        rgba,
    }
}

// ---------------------------------------------------------------------------------------
// Custom pictures

/// Reads a PNG; transparent areas are flattened onto black. The size in the header is
/// checked against [`MAX_SIDE`] before anything is decoded.
///
/// # Errors
/// [`ScreensError`] when the file cannot be read, is not a PNG or is too large.
pub fn load_png(path: &Path) -> Result<ScreenImage, ScreensError> {
    let bytes = std::fs::read(path).map_err(|e| ScreensError::Io {
        path: path.to_path_buf(),
        reason: e.to_string(),
    })?;
    // Signature (8 bytes), IHDR length and type (8), then width and height as big endian.
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") && bytes.len() >= 24 {
        let side = |at: usize| {
            u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
        };
        let (width, height) = (side(16), side(20));
        if width > MAX_SIDE || height > MAX_SIDE {
            return Err(ScreensError::TooLarge {
                path: path.to_path_buf(),
                width,
                height,
            });
        }
    }
    let pm = Pixmap::decode_png(&bytes).map_err(|e| ScreensError::Png {
        path: path.to_path_buf(),
        reason: e.to_string(),
    })?;
    let mut rgba = Vec::with_capacity(pm.data().len());
    for px in pm.pixels() {
        // Premultiplied over black is just the premultiplied colour.
        rgba.extend_from_slice(&[px.red(), px.green(), px.blue(), 255]);
    }
    Ok(ScreenImage {
        width: pm.width(),
        height: pm.height(),
        rgba,
    })
}

/// Scales `img` to the largest size that fits `width`×`height` with its aspect ratio kept
/// and centres it on black: the result is exactly `width`×`height`.
pub fn fit(img: &ScreenImage, width: u32, height: u32) -> ScreenImage {
    let mut out = ScreenImage::black(width, height);
    if !img.valid() || width == 0 || height == 0 {
        return out;
    }
    if (img.width, img.height) == (width, height) {
        return img.clone();
    }
    let (Some(size), Some(mut target)) = (
        IntSize::from_wh(img.width, img.height),
        Pixmap::new(width, height),
    ) else {
        return out;
    };
    let Some(src) = Pixmap::from_vec(img.rgba.clone(), size) else {
        return out;
    };
    target.fill(Color::BLACK);
    let scale = (width as f32 / img.width as f32).min(height as f32 / img.height as f32);
    let (dw, dh) = (img.width as f32 * scale, img.height as f32 * scale);
    let (tx, ty) = (
        ((width as f32 - dw) / 2.0).round(),
        ((height as f32 - dh) / 2.0).round(),
    );
    let paint = PixmapPaint {
        quality: FilterQuality::Bicubic,
        ..PixmapPaint::default()
    };
    target.draw_pixmap(
        0,
        0,
        src.as_ref(),
        &paint,
        Transform::from_row(scale, 0.0, 0.0, scale, tx, ty),
        None,
    );
    out.rgba = target.take();
    for px in out.rgba.chunks_mut(4) {
        px[3] = 255;
    }
    out
}

// ---------------------------------------------------------------------------------------
// Encoding

fn nal_type(nal: &[u8]) -> u8 {
    let start = if nal.starts_with(&[0, 0, 0, 1]) {
        4
    } else if nal.starts_with(&[0, 0, 1]) {
        3
    } else {
        0
    };
    nal.get(start).map_or(0, |b| b & 0x1f)
}

/// Encodes `frames` (all the same, even size) as a [`Screen`]: SPS and PPS in
/// `codec_config`, the first frame an IDR, later frames P-frames. A single frame is a
/// still the agent repeats.
///
/// # Errors
/// [`ScreensError`] for no or too many frames, a zero frame rate, odd or mixed sizes, or an
/// encoder failure.
pub fn encode(frames: &[ScreenImage], fps: u8) -> Result<Screen, ScreensError> {
    if frames.is_empty() {
        return Err(ScreensError::NoFrames);
    }
    if frames.len() > MAX_FRAMES {
        return Err(ScreensError::TooManyFrames(frames.len()));
    }
    if fps == 0 {
        return Err(ScreensError::BadFps);
    }
    let first = &frames[0];
    if frames.iter().any(|f| !f.valid()) {
        return Err(ScreensError::BadImage);
    }
    if frames
        .iter()
        .any(|f| (f.width, f.height) != (first.width, first.height))
    {
        return Err(ScreensError::MixedSizes);
    }
    if !first.width.is_multiple_of(2) || !first.height.is_multiple_of(2) {
        return Err(ScreensError::OddSize {
            width: first.width,
            height: first.height,
        });
    }
    let config = EncoderConfig::new()
        .skip_frames(false)
        .profile(Profile::Baseline)
        .max_frame_rate(FrameRate::from_hz(f32::from(fps)));
    let mut encoder = Encoder::with_api_config(OpenH264API::from_source(), config)
        .map_err(|e| ScreensError::Encode(e.to_string()))?;
    let mut codec_config = Vec::new();
    let mut units = Vec::with_capacity(frames.len());
    for (i, frame) in frames.iter().enumerate() {
        if i == 0 {
            encoder.force_intra_frame();
        }
        let source = RgbaSliceU8::new(&frame.rgba, (frame.width as usize, frame.height as usize));
        let yuv = YUVBuffer::from_rgba8_source(source);
        let bitstream = encoder
            .encode(&yuv)
            .map_err(|e| ScreensError::Encode(e.to_string()))?
            .to_vec();
        let mut au = Vec::new();
        for nal in openh264::nal_units(&bitstream) {
            match nal_type(nal) {
                7 | 8 if i == 0 => codec_config.extend_from_slice(nal),
                7 | 8 => {}
                _ => au.extend_from_slice(nal),
            }
        }
        units.push(au);
    }
    let has = |t: u8| openh264::nal_units(&codec_config).any(|n| nal_type(n) == t);
    let first_is_idr = openh264::nal_units(&units[0]).any(|n| nal_type(n) == 5);
    if !has(7) || !has(8) || !first_is_idr {
        return Err(ScreensError::NoKeyframe);
    }
    Ok(Screen {
        fps,
        codec_config,
        frames: units,
    })
}

/// Renders and encodes the built-in screen of `kind` at one size.
///
/// # Errors
/// [`ScreensError`] from the encoder.
pub fn default_screen(
    kind: ScreenKind,
    width: u32,
    height: u32,
    night: bool,
) -> Result<Screen, ScreensError> {
    default_screen_titled(kind, width, height, night, Some(brand::DEFAULT_TITLE))
}

/// Renders and encodes the built-in screen of `kind` at one size with `title` under the
/// brand's mark (no mark without a title).
///
/// # Errors
/// [`ScreensError`] from the encoder.
pub fn default_screen_titled(
    kind: ScreenKind,
    width: u32,
    height: u32,
    night: bool,
    title: Option<&str>,
) -> Result<Screen, ScreensError> {
    encode(
        &[default_image_titled(kind, width, height, night, title)],
        10,
    )
}

// ---------------------------------------------------------------------------------------
// The `screens` command

/// All frames of one picture set found in a directory: `<prefix>.png` or
/// `<prefix>-NNN.png` (NNN = 000, 001, … without gaps).
fn find_frames(dir: &Path, names: &[String], prefix: &str) -> Result<Vec<PathBuf>, ScreensError> {
    let still = format!("{prefix}.png");
    let seq_prefix = format!("{prefix}-");
    let mut indexed: Vec<(u32, &String)> = names
        .iter()
        .filter_map(|n| {
            let digits = n.strip_prefix(&seq_prefix)?.strip_suffix(".png")?;
            let ok = digits.len() >= 3 && digits.bytes().all(|b| b.is_ascii_digit());
            ok.then(|| digits.parse().ok().map(|i| (i, n))).flatten()
        })
        .collect();
    indexed.sort();
    let has_still = names.contains(&still);
    if has_still && !indexed.is_empty() {
        return Err(ScreensError::Ambiguous {
            prefix: prefix.to_string(),
        });
    }
    if has_still {
        return Ok(vec![dir.join(still)]);
    }
    for (expected, (found, _)) in indexed.iter().enumerate() {
        if *found as usize != expected {
            return Err(ScreensError::SequenceGap {
                prefix: prefix.to_string(),
                found: indexed
                    .iter()
                    .map(|(i, _)| format!("{i:03}"))
                    .collect::<Vec<_>>()
                    .join(", "),
                missing: format!("{expected:03}"),
            });
        }
    }
    Ok(indexed.into_iter().map(|(_, n)| dir.join(n)).collect())
}

/// Turns the pictures of `images` into screen files in `out`: for every kind and day or
/// night found (`waiting.png`, `paused-night.png`, `error-000.png`, `error-001.png`, …) one
/// `.cardroidscr` per size of [`SIZES`], named as the agent expects. Kinds without a picture
/// are skipped. Returns the files written.
///
/// # Errors
/// [`ScreensError`] for unreadable directories or PNGs, gaps in a sequence, a picture set
/// given both as a still and a sequence, or an encoder failure.
pub fn convert_dir(images: &Path, out: &Path, fps: u8) -> Result<Vec<PathBuf>, ScreensError> {
    let io = |path: &Path, e: std::io::Error| ScreensError::Io {
        path: path.to_path_buf(),
        reason: e.to_string(),
    };
    let names: Vec<String> = std::fs::read_dir(images)
        .map_err(|e| io(images, e))?
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    let mut written = Vec::new();
    for kind in KINDS {
        for night in [false, true] {
            let prefix = format!("{}{}", kind.name(), if night { "-night" } else { "" });
            let paths = find_frames(images, &names, &prefix)?;
            if paths.is_empty() {
                continue;
            }
            if paths.len() > MAX_FRAMES {
                return Err(ScreensError::TooManyFrames(paths.len()));
            }
            // Peak memory: the decoded sources plus the fitted frames of one size at a
            // time (the fitted frames and their encoding are dropped before the next size).
            let pictures = paths
                .iter()
                .map(|p| load_png(p))
                .collect::<Result<Vec<_>, _>>()?;
            std::fs::create_dir_all(out).map_err(|e| io(out, e))?;
            for (w, h) in SIZES {
                let fitted: Vec<_> = pictures.iter().map(|p| fit(p, w, h)).collect();
                let screen = encode(&fitted, fps)?;
                let mut bytes = Vec::new();
                screens::write_container(&screen, &mut bytes);
                let path = out.join(screens::file_name(kind, w, h, night));
                std::fs::write(&path, bytes).map_err(|e| io(&path, e))?;
                written.push(path);
            }
        }
    }
    Ok(written)
}
