//! The key's branding: the pictures a key's vendor software shows (start screens, icon,
//! background, update badge), and the look of the agent's own screens.
//!
//! The look follows Car Droid's design system, direction "Pop Geometry" (colours from
//! `assets/brand/tokens.json` and the active palette of `palettes.json`, through
//! `cardroid-brand`): flat colour fields, big geometric shapes (discs, half-discs, quarter
//! circles), the CD monogram in the two accents, headlines in Unbounded and text in Instrument
//! Sans. The vendor pictures use the dark scheme; the agent's screens follow day and night. The
//! fonts are the brand's (SIL OFL 1.1, `assets/brand/fonts/`).
//!
//! A key profile's `brand.toml` lists the vendor files to replace:
//!
//! ```toml
//! title = "Car Droid"
//! font = "app/my.ttf"          # becomes Instrument Sans Regular; OFL.txt is written beside it
//!
//! [[picture]]
//! path = "app/logo/800x480.png"
//! width = 800
//! height = 480
//! alpha = false                # RGBA when true, RGB otherwise
//! kind = "start"               # start, icon, background or update
//! ```

use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

use fontdue::{Font, FontSettings};
use serde::Deserialize;
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Mask, Paint, Path as SkPath, PathBuilder, Pixmap, Rect,
    Stroke, Transform,
};

use crate::{MAX_SIDE, ScreenImage, ScreensError, draw_run, run_width};

/// The title the built-in screens and the smartBox profile use. "Android Auto" is a Google
/// trademark: a public build should choose a neutral title.
pub const DEFAULT_TITLE: &str = "Car Droid";

/// Instrument Sans Regular, the brand's text face, written in place of a vendor's font.
pub const FONT_REGULAR: &[u8] =
    include_bytes!("../../../assets/brand/fonts/InstrumentSans-Regular.ttf");
const FONT_LABEL: &[u8] = include_bytes!("../../../assets/brand/fonts/InstrumentSans-SemiBold.ttf");
const FONT_TITLE: &[u8] = include_bytes!("../../../assets/brand/fonts/Unbounded-Bold.ttf");
const FONT_HEADLINE: &[u8] = include_bytes!("../../../assets/brand/fonts/Unbounded-ExtraBold.ttf");
/// Instrument Sans's licence, written beside a replaced font.
pub const FONT_LICENSE: &str = include_str!("../../../assets/brand/fonts/OFL-InstrumentSans.txt");

/// What a vendor picture is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrandKind {
    /// The start screen. Its bottom-right corner stays plain: vendors write the device's name
    /// and version there.
    Start,
    /// The app icon, on a transparent background.
    Icon,
    /// A background behind the vendor's interface, partly transparent.
    Background,
    /// The badge shown during an update, on a transparent background.
    Update,
}

/// One vendor picture to replace.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrandPicture {
    /// Path inside the partition, relative.
    pub path: String,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Whether the file has an alpha channel.
    pub alpha: bool,
    /// What the picture shows.
    pub kind: BrandKind,
}

/// A key profile's `brand.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrandProfile {
    /// The title next to the mark.
    pub title: String,
    /// The vendor's font file, replaced with Instrument Sans Regular.
    pub font: String,
    /// The name the key announces over Bluetooth and Wi-Fi and shows on its start screen,
    /// before the vendor's product number. One word, see [`BrandProfile::parse`]. Without it
    /// the key keeps the vendor's name.
    #[serde(default)]
    pub device_name: Option<String>,
    /// The pictures to replace.
    #[serde(default, rename = "picture")]
    pub pictures: Vec<BrandPicture>,
}

/// The longest [`BrandProfile::device_name`].
pub const MAX_DEVICE_NAME: usize = 20;

/// `path` as a relative path made of plain names only.
fn relative(path: &str) -> Result<PathBuf, ScreensError> {
    let p = Path::new(path);
    if !path.is_empty() && p.components().all(|c| matches!(c, Component::Normal(_))) {
        Ok(p.to_path_buf())
    } else {
        Err(ScreensError::BadBrand(format!(
            "`{path}` must be a relative path without `.` or `..`"
        )))
    }
}

impl BrandProfile {
    /// Parses and checks a profile: relative paths only, sides from 1 to [`MAX_SIDE`], and a
    /// device name of 1 to [`MAX_DEVICE_NAME`] ASCII letters, digits, `-`, `_` or `.` (vendor
    /// scripts use it unquoted, and a Wi-Fi name holds 32 bytes with the vendor's suffix).
    ///
    /// # Errors
    /// [`ScreensError::BadBrand`].
    pub fn parse(text: &str) -> Result<Self, ScreensError> {
        let profile: Self =
            toml::from_str(text).map_err(|e| ScreensError::BadBrand(e.to_string()))?;
        relative(&profile.font)?;
        if let Some(name) = &profile.device_name {
            let word = name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
            if name.is_empty() || name.len() > MAX_DEVICE_NAME || !word {
                return Err(ScreensError::BadBrand(format!(
                    "device_name `{name}` must be 1 to {MAX_DEVICE_NAME} letters, digits, `-`, \
                     `_` or `.`"
                )));
            }
        }
        for p in &profile.pictures {
            relative(&p.path)?;
            if !(1..=MAX_SIDE).contains(&p.width) || !(1..=MAX_SIDE).contains(&p.height) {
                return Err(ScreensError::BadBrand(format!(
                    "{} is {}x{}: sides must be 1 to {MAX_SIDE} pixels",
                    p.path, p.width, p.height
                )));
            }
        }
        Ok(profile)
    }

    /// Reads and parses a profile file.
    ///
    /// # Errors
    /// [`ScreensError::Io`] or [`ScreensError::BadBrand`].
    pub fn load(path: &Path) -> Result<Self, ScreensError> {
        let text = std::fs::read_to_string(path).map_err(|e| ScreensError::Io {
            path: path.to_path_buf(),
            reason: e.to_string(),
        })?;
        Self::parse(&text)
    }
}

/// The brand's colours for one scheme, from the tokens.
#[derive(Clone, Copy)]
pub(crate) struct Look {
    /// The colour field behind everything.
    pub(crate) field: [u8; 3],
    pub(crate) on_field: [u8; 3],
    pub(crate) on_field_muted: [u8; 3],
    /// The palette's ink and paper: dark and light panels.
    pub(crate) ink: [u8; 3],
    pub(crate) paper: [u8; 3],
    /// The strong shape colour (accent 1) and the soft one (accent 2).
    pub(crate) shape1: [u8; 3],
    pub(crate) shape2: [u8; 3],
    pub(crate) error: [u8; 3],
}

/// Car Droid's roles for one scheme; `night` picks the dark one.
pub(crate) fn look(night: bool) -> Look {
    let scheme = if night { "dark" } else { "light" };
    let role = |r: &str| cardroid_brand::rgb(&format!("color.{scheme}.{r}"));
    let palette = cardroid_brand::active_palette();
    let colour = |k: &str| palette.get(k).unwrap_or([0; 3]);
    Look {
        field: role("field"),
        on_field: role("onField"),
        on_field_muted: role("onFieldVariant"),
        ink: colour("ink"),
        paper: colour("paper"),
        shape1: role("shape1"),
        shape2: role("shape2"),
        error: cardroid_brand::rgb("color.light.errorContainer"),
    }
}

/// The brand's faces, parsed once.
pub(crate) struct Fonts {
    /// Unbounded ExtraBold: headlines.
    pub(crate) headline: Font,
    /// Unbounded Bold: titles and the wordmark.
    pub(crate) title: Font,
    /// Instrument Sans Regular: text.
    pub(crate) text: Font,
    /// Instrument Sans SemiBold: labels.
    pub(crate) label: Font,
}

pub(crate) fn fonts() -> Option<&'static Fonts> {
    static FONTS: OnceLock<Option<Fonts>> = OnceLock::new();
    FONTS
        .get_or_init(|| {
            let load = |b: &[u8]| Font::from_bytes(b, FontSettings::default()).ok();
            Some(Fonts {
                headline: load(FONT_HEADLINE)?,
                title: load(FONT_TITLE)?,
                text: load(FONT_REGULAR)?,
                label: load(FONT_LABEL)?,
            })
        })
        .as_ref()
}

pub(crate) fn paint(c: [u8; 3], alpha: f32) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(
        Color::from_rgba(
            f32::from(c[0]) / 255.0,
            f32::from(c[1]) / 255.0,
            f32::from(c[2]) / 255.0,
            alpha.clamp(0.0, 1.0),
        )
        .unwrap_or(Color::BLACK),
    );
    p.anti_alias = true;
    p
}

/// A rectangle with circular corners of radius `r`.
pub(crate) fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<SkPath> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let k = 0.5523 * r;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

/// Fills `path` in `c`, inside `clip` when given.
pub(crate) fn fill(pm: &mut Pixmap, path: Option<SkPath>, c: [u8; 3], clip: Option<&Mask>) {
    if let Some(path) = path {
        pm.fill_path(
            &path,
            &paint(c, 1.0),
            FillRule::Winding,
            Transform::identity(),
            clip,
        );
    }
}

/// Strokes `path` in `c` at `alpha`, `width` wide.
pub(crate) fn stroke(pm: &mut Pixmap, path: Option<SkPath>, c: [u8; 3], alpha: f32, width: f32) {
    let Some(path) = path else { return };
    let s = Stroke {
        width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    pm.stroke_path(&path, &paint(c, alpha), &s, Transform::identity(), None);
}

/// A disc.
pub(crate) fn disc(cx: f32, cy: f32, r: f32) -> Option<SkPath> {
    PathBuilder::from_circle(cx, cy, r.max(0.1))
}

/// A half-disc hanging from a bar: a rectangle `w` wide from `top` down to `bottom`, closed by a
/// semicircle below it (the shape of the monogram's D turned on its side).
pub(crate) fn drop_shape(x: f32, top: f32, w: f32, bottom: f32) -> Option<SkPath> {
    let r = w / 2.0;
    let mut pb = PathBuilder::new();
    pb.move_to(x, top);
    pb.line_to(x + w, top);
    pb.line_to(x + w, bottom);
    arc(&mut pb, x + r, bottom, r, 0.0, std::f32::consts::PI);
    pb.close();
    pb.finish()
}

/// A quarter circle with its corner at (`x`, `y`), opening towards the left and up.
pub(crate) fn quarter(x: f32, y: f32, r: f32) -> Option<SkPath> {
    let mut pb = PathBuilder::new();
    pb.move_to(x, y);
    pb.line_to(x - r, y);
    arc(
        &mut pb,
        x,
        y,
        r,
        std::f32::consts::PI,
        1.5 * std::f32::consts::PI,
    );
    pb.close();
    pb.finish()
}

/// Appends a circular arc around (`cx`, `cy`) from angle `a0` to `a1` (radians, y down, the
/// current point at `a0`), in cubic pieces of at most a quarter turn.
fn arc(pb: &mut PathBuilder, cx: f32, cy: f32, r: f32, a0: f32, a1: f32) {
    let quarter = std::f32::consts::FRAC_PI_2;
    let pieces = ((a1 - a0).abs() / quarter).ceil().max(1.0) as usize;
    let step = (a1 - a0) / pieces as f32;
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    for i in 0..pieces {
        let (s, e) = (a0 + step * i as f32, a0 + step * (i + 1) as f32);
        let (sx, sy) = (cx + r * s.cos(), cy + r * s.sin());
        let (ex, ey) = (cx + r * e.cos(), cy + r * e.sin());
        pb.cubic_to(
            sx - k * r * s.sin(),
            sy + k * r * s.cos(),
            ex + k * r * e.sin(),
            ey - k * r * e.cos(),
            ex,
            ey,
        );
    }
}

/// The monogram's C and D on its 100-unit grid (`cardroid_brand::MONOGRAM_C` and `_D`): the C
/// an open half-stadium 12 thick, the D a solid one; together they span x 6–94, y 18–82.
fn monogram() -> (Option<SkPath>, Option<SkPath>) {
    let deg = |d: f32| d.to_radians();
    let mut c = PathBuilder::new();
    c.move_to(48.0, 18.0);
    c.line_to(38.0, 18.0);
    arc(&mut c, 38.0, 50.0, 32.0, deg(-90.0), deg(-270.0));
    c.line_to(48.0, 82.0);
    c.line_to(48.0, 70.0);
    c.line_to(38.0, 70.0);
    arc(&mut c, 38.0, 50.0, 20.0, deg(90.0), deg(270.0));
    c.line_to(48.0, 30.0);
    c.close();
    let mut d = PathBuilder::new();
    d.move_to(54.0, 18.0);
    d.line_to(62.0, 18.0);
    arc(&mut d, 62.0, 50.0, 32.0, deg(-90.0), deg(90.0));
    d.line_to(54.0, 82.0);
    d.close();
    (c.finish(), d.finish())
}

/// The mark: the monogram centred on (`cx`, `cy`) in a `size` square (it fills 88 % of the
/// width and 64 % of the height), its C in `c` and its D in `d`.
pub(crate) fn draw_monogram(pm: &mut Pixmap, cx: f32, cy: f32, size: f32, c: [u8; 3], d: [u8; 3]) {
    let s = size / 100.0;
    let at = Transform::from_row(s, 0.0, 0.0, s, cx - size / 2.0, cy - size / 2.0);
    let (cp, dp) = monogram();
    for (path, colour) in [(cp, c), (dp, d)] {
        if let Some(path) = path {
            pm.fill_path(&path, &paint(colour, 1.0), FillRule::Winding, at, None);
        }
    }
}

/// The mark in the brand's colours: the C in accent 1, the D in accent 2.
pub(crate) fn draw_mark(pm: &mut Pixmap, look: &Look, cx: f32, cy: f32, size: f32) {
    draw_monogram(pm, cx, cy, size, look.shape1, look.shape2);
}

/// Where a run of text sits against its `x`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Align {
    Left,
    Centre,
}

/// Draws `text` in `font` with `tracking` (a fraction of `size` added after each glyph),
/// shrunk to fit `max_width`, placed against `x` by `align`. Opaque pixmaps only. Returns the
/// width drawn.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_text(
    pm: &mut Pixmap,
    font: &Font,
    text: &str,
    x: f32,
    baseline: f32,
    size: f32,
    tracking: f32,
    max_width: f32,
    align: Align,
    c: [u8; 3],
) -> f32 {
    let natural = run_width(font, text, size, tracking);
    let size = if natural > max_width && natural > 0.0 {
        size * max_width / natural
    } else {
        size
    };
    let width = run_width(font, text, size, tracking);
    let left = match align {
        Align::Left => x,
        Align::Centre => x - width / 2.0,
    };
    draw_run(pm, font, text, size, tracking, left, baseline, c);
    width
}

/// The title in Unbounded Bold, placed against `x`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_wordmark(
    pm: &mut Pixmap,
    title: &str,
    x: f32,
    baseline: f32,
    size: f32,
    max_width: f32,
    align: Align,
    c: [u8; 3],
) {
    if let Some(f) = fonts() {
        draw_text(
            pm,
            &f.title,
            title.trim(),
            x,
            baseline,
            size,
            0.0,
            max_width,
            align,
            c,
        );
    }
}

/// The side margin of the agent's screens (the home tiles' too).
pub(crate) const MARGIN: f32 = 0.08;

/// The field's big shapes, top right: a disc in accent 2 partly off the edge and a half-disc in
/// accent 1 hanging from the top.
pub(crate) fn draw_corner_shapes(pm: &mut Pixmap, look: &Look) {
    let w = pm.width() as f32;
    fill(pm, disc(w * 0.92, w * 0.08, w * 0.15), look.shape2, None);
    fill(
        pm,
        drop_shape(w * 0.72, -w * 0.12, w * 0.13, w * 0.085),
        look.shape1,
        None,
    );
}

/// The top of the agent's screens: the mark and the title (none without a title).
pub(crate) fn draw_header(pm: &mut Pixmap, look: &Look, title: Option<&str>) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let Some(title) = title else { return };
    let m = w * MARGIN;
    let row = h * 0.11;
    let size = h * 0.085;
    // The monogram's left edge (grid x 6) on the margin.
    draw_mark(pm, look, m - size * 0.06 + size / 2.0, row, size);
    let text = h * 0.034;
    draw_wordmark(
        pm,
        title,
        m + size * 0.88 + h * 0.022,
        row + text * 0.36,
        text,
        w * 0.5,
        Align::Left,
        look.on_field,
    );
}

/// A pill with `label` in Instrument Sans SemiBold capitals, its left edge at `x`, centred on
/// `cy`.
pub(crate) fn draw_pill(
    pm: &mut Pixmap,
    label: &str,
    x: f32,
    cy: f32,
    size: f32,
    bg: [u8; 3],
    fg: [u8; 3],
) {
    let Some(f) = fonts() else { return };
    let label = label.to_uppercase();
    let width = run_width(&f.label, &label, size, 0.06);
    let (pad, height) = (size * 0.9, size * 2.0);
    fill(
        pm,
        rounded_rect(
            x,
            cy - height / 2.0,
            width + 2.0 * pad,
            height,
            height / 2.0,
        ),
        bg,
        None,
    );
    draw_run(
        pm,
        &f.label,
        &label,
        size,
        0.06,
        x + pad,
        cy + size * 0.36,
        fg,
    );
}

/// Straight RGBA from a premultiplied pixmap.
fn straight(pm: &Pixmap) -> ScreenImage {
    let mut rgba = Vec::with_capacity(pm.pixels().len() * 4);
    for p in pm.pixels() {
        let c = p.demultiply();
        rgba.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    ScreenImage {
        width: pm.width(),
        height: pm.height(),
        rgba,
    }
}

/// The app icon's tile: the monogram at 64 % on a field-coloured rounded square.
fn draw_icon(pm: &mut Pixmap, look: &Look, cx: f32, cy: f32, side: f32) {
    let (x, y) = (cx - side / 2.0, cy - side / 2.0);
    fill(
        pm,
        rounded_rect(x, y, side, side, side * 0.22),
        cardroid_brand::active_palette()
            .get("field")
            .unwrap_or(look.field),
        None,
    );
    draw_mark(pm, look, cx, cy, side * 0.64);
}

/// A vendor picture of `kind` at `width`×`height` with `title`, in the dark scheme. Start
/// pictures are opaque and keep their bottom-right 30 % × 15 % one plain colour; icon, update
/// and background pictures are transparent where nothing is drawn.
pub fn brand_image(kind: BrandKind, width: u32, height: u32, title: &str) -> ScreenImage {
    let (w, h) = (width.max(1), height.max(1));
    let Some(mut pm) = Pixmap::new(w, h) else {
        return ScreenImage::black(w, h);
    };
    let look = look(true);
    let (wf, hf) = (w as f32, h as f32);
    let (cx, cy) = (wf / 2.0, hf / 2.0);
    let side = wf.min(hf);
    match kind {
        BrandKind::Start => {
            pm.fill(crate::colour(look.field));
            draw_corner_shapes(&mut pm, &look);
            // Landscape pictures scale with their height, tall ones with their width.
            let u = (wf / 1.6).min(hf);
            draw_mark(&mut pm, &look, cx, cy - u * 0.1, u * 0.34);
            draw_wordmark(
                &mut pm,
                title,
                cx,
                cy + u * 0.19,
                u * 0.075,
                wf * 0.8,
                Align::Centre,
                look.on_field,
            );
        }
        BrandKind::Icon => draw_icon(&mut pm, &look, cx, cy, side),
        BrandKind::Background => {
            if let Some(all) = Rect::from_xywh(0.0, 0.0, wf, hf) {
                pm.fill_rect(all, &paint(look.field, 0.9), Transform::identity(), None);
            }
        }
        BrandKind::Update => {
            draw_icon(
                &mut pm,
                &look,
                cx - side * 0.06,
                cy - side * 0.06,
                side * 0.86,
            );
            let r = side * 0.2;
            let (bx, by) = (cx + side * 0.27, cy + side * 0.27);
            fill(&mut pm, disc(bx, by, r), look.shape2, None);
            let mut arrow = PathBuilder::new();
            arrow.move_to(bx, by - r * 0.5);
            arrow.line_to(bx, by + r * 0.45);
            arrow.move_to(bx - r * 0.42, by + r * 0.05);
            arrow.line_to(bx, by + r * 0.47);
            arrow.line_to(bx + r * 0.42, by + r * 0.05);
            stroke(&mut pm, arrow.finish(), look.ink, 1.0, r * 0.2);
        }
    }
    straight(&pm)
}

/// The README's banner at `width`×`height`: the field with its corner shapes, a paper panel of
/// the key's home screen on the right, and on the left the mark, the name and `tagline`.
pub fn banner_image(width: u32, height: u32, tagline: &str) -> ScreenImage {
    let (w, h) = (width.max(1), height.max(1));
    let Some(mut pm) = Pixmap::new(w, h) else {
        return ScreenImage::black(w, h);
    };
    let look = look(true);
    let (wf, hf) = (w as f32, h as f32);
    pm.fill(crate::colour(look.field));
    draw_corner_shapes(&mut pm, &look);
    let m = wf * 0.06;
    let mark = hf * 0.3;
    draw_mark(
        &mut pm,
        &look,
        m + mark * 0.44 - mark * 0.06,
        hf * 0.32,
        mark,
    );
    if let Some(f) = fonts() {
        draw_text(
            &mut pm,
            &f.headline,
            "Car Droid",
            m,
            hf * 0.66,
            hf * 0.17,
            0.0,
            wf * 0.5,
            Align::Left,
            look.on_field,
        );
        draw_text(
            &mut pm,
            &f.text,
            tagline,
            m,
            hf * 0.8,
            hf * 0.06,
            0.0,
            wf * 0.5,
            Align::Left,
            look.on_field_muted,
        );
    }
    // A glimpse of the car: an ink panel and a paper panel, as on the key's home screen.
    let (px, py, pw, ph) = (wf * 0.6, hf * 0.3, wf * 0.16, hf * 0.5);
    fill(
        &mut pm,
        rounded_rect(px, py, pw, ph, hf * 0.04),
        look.ink,
        None,
    );
    crate::draw_arrow(&mut pm, px + pw * 0.5, py + ph * 0.42, ph * 0.3, look.paper);
    fill(
        &mut pm,
        rounded_rect(px + pw + wf * 0.02, py, pw, ph, hf * 0.04),
        look.paper,
        None,
    );
    draw_mark(
        &mut pm,
        &look,
        px + pw * 1.5 + wf * 0.02,
        py + ph * 0.42,
        ph * 0.5,
    );
    straight(&pm)
}

/// Encodes a picture as an 8-bit PNG: RGBA with `alpha`, otherwise RGB (transparent areas
/// then show black).
///
/// # Errors
/// [`ScreensError::BadImage`] when the data does not match the size, or
/// [`ScreensError::PngEncode`].
pub fn encode_png(img: &ScreenImage, alpha: bool) -> Result<Vec<u8>, ScreensError> {
    if !img.valid() {
        return Err(ScreensError::BadImage);
    }
    let fail = |e: png::EncodingError| ScreensError::PngEncode(e.to_string());
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, img.width, img.height);
        encoder.set_color(if alpha {
            png::ColorType::Rgba
        } else {
            png::ColorType::Rgb
        });
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(fail)?;
        if alpha {
            writer.write_image_data(&img.rgba).map_err(fail)?;
        } else {
            let rgb: Vec<u8> = img
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|px| [px[0], px[1], px[2]])
                .collect();
            writer.write_image_data(&rgb).map_err(fail)?;
        }
        writer.finish().map_err(fail)?;
    }
    Ok(out)
}

/// Writes every picture of `profile` at its path under `out`, Instrument Sans Regular at the
/// font's path, the fonts' licence as `OFL.txt` beside it, and the device name (if any) as
/// `device-name`. Returns the files written.
///
/// # Errors
/// [`ScreensError::Io`], [`ScreensError::BadBrand`] or an encoding error.
pub fn write_brand(profile: &BrandProfile, out: &Path) -> Result<Vec<PathBuf>, ScreensError> {
    let write = |rel: &Path, bytes: &[u8]| -> Result<PathBuf, ScreensError> {
        let path = out.join(rel);
        let io = |e: std::io::Error| ScreensError::Io {
            path: path.clone(),
            reason: e.to_string(),
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(io)?;
        }
        std::fs::write(&path, bytes).map_err(io)?;
        Ok(path)
    };
    let mut written = Vec::new();
    for picture in &profile.pictures {
        let img = brand_image(picture.kind, picture.width, picture.height, &profile.title);
        written.push(write(
            &relative(&picture.path)?,
            &encode_png(&img, picture.alpha)?,
        )?);
    }
    let font = relative(&profile.font)?;
    written.push(write(&font, FONT_REGULAR)?);
    written.push(write(
        &font.with_file_name("OFL.txt"),
        FONT_LICENSE.as_bytes(),
    )?);
    if let Some(name) = &profile.device_name {
        written.push(write(Path::new("device-name"), name.as_bytes())?);
    }
    Ok(written)
}
