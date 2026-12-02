//! A thin drawing layer over a tiny-skia pixmap: shapes, text, icons.

use tiny_skia::{
    FillRule, LineCap, Paint, PathBuilder, Pixmap, PremultipliedColorU8, Stroke, Transform,
};

use crate::ui::icons::Icon;
use crate::ui::text::{Fonts, Weight};
use crate::ui::theme::Rgba;

/// A CPU canvas.
#[derive(Debug)]
pub struct Painter {
    pixmap: Pixmap,
}

fn paint(c: Rgba) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(c.skia());
    p.anti_alias = true;
    p
}

fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let k = 0.552_284_8 * r;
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

impl Painter {
    /// A transparent canvas of `w`×`h` pixels.
    pub fn new(w: u32, h: u32) -> Option<Painter> {
        Some(Painter {
            pixmap: Pixmap::new(w.max(1), h.max(1))?,
        })
    }

    /// Width in pixels.
    pub fn width(&self) -> u32 {
        self.pixmap.width()
    }

    /// Height in pixels.
    pub fn height(&self) -> u32 {
        self.pixmap.height()
    }

    /// Fills everything with `c`.
    pub fn clear(&mut self, c: Rgba) {
        self.pixmap.fill(c.skia());
    }

    /// Fills a rounded rectangle.
    pub fn fill_rounded_rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Rgba) {
        if let Some(path) = rounded_rect(x, y, w, h, r) {
            self.pixmap.fill_path(
                &path,
                &paint(c),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    /// Outlines a rounded rectangle.
    #[allow(clippy::too_many_arguments)]
    pub fn stroke_rounded_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        width: f32,
        c: Rgba,
    ) {
        if let Some(path) = rounded_rect(x, y, w, h, r) {
            let stroke = Stroke {
                width,
                ..Stroke::default()
            };
            self.pixmap
                .stroke_path(&path, &paint(c), &stroke, Transform::identity(), None);
        }
    }

    /// Fills a circle.
    pub fn fill_circle(&mut self, cx: f32, cy: f32, r: f32, c: Rgba) {
        if let Some(path) = PathBuilder::from_circle(cx, cy, r) {
            self.pixmap.fill_path(
                &path,
                &paint(c),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    /// Strokes a circular arc (angles in degrees, 0 = 3 o'clock, clockwise).
    #[allow(clippy::too_many_arguments)]
    pub fn arc(&mut self, cx: f32, cy: f32, r: f32, start: f32, sweep: f32, width: f32, c: Rgba) {
        let steps = ((sweep.abs() / 6.0).ceil() as usize).max(2);
        let mut pb = PathBuilder::new();
        for i in 0..=steps {
            let a = (start + sweep * i as f32 / steps as f32).to_radians();
            let (px, py) = (cx + r * a.cos(), cy + r * a.sin());
            if i == 0 {
                pb.move_to(px, py);
            } else {
                pb.line_to(px, py);
            }
        }
        if let Some(path) = pb.finish() {
            let stroke = Stroke {
                width,
                line_cap: LineCap::Round,
                ..Stroke::default()
            };
            self.pixmap
                .stroke_path(&path, &paint(c), &stroke, Transform::identity(), None);
        }
    }

    /// Draws a Material Symbol in the square at (`x`, `y`) of side `size`.
    pub fn icon(&mut self, icon: Icon, x: f32, y: f32, size: f32, c: Rgba) {
        let s = size / 960.0;
        let t = Transform::from_row(s, 0.0, 0.0, s, x, y + size);
        self.pixmap
            .fill_path(icon.path(), &paint(c), FillRule::Winding, t, None);
    }

    /// Draws `text` with its baseline at `baseline`; returns the advance width.
    #[allow(clippy::too_many_arguments)]
    pub fn text(
        &mut self,
        fonts: &Fonts,
        w: Weight,
        size: f32,
        x: f32,
        baseline: f32,
        c: Rgba,
        text: &str,
    ) -> f32 {
        let (pw, ph) = (self.pixmap.width() as i32, self.pixmap.height() as i32);
        let mut pen = x;
        let mut prev = None;
        for ch in text.chars() {
            if let Some(p) = prev {
                pen += fonts.kern(w, size, p, ch);
            }
            let pixels = self.pixmap.pixels_mut();
            let advance = fonts.glyph(w, size, ch, |m, bitmap| {
                let gx = (pen + m.xmin as f32).round() as i32;
                let gy = (baseline - m.height as f32 - m.ymin as f32).round() as i32;
                for row in 0..m.height as i32 {
                    let py = gy + row;
                    if py < 0 || py >= ph {
                        continue;
                    }
                    for col in 0..m.width as i32 {
                        let px = gx + col;
                        if px < 0 || px >= pw {
                            continue;
                        }
                        let cov = bitmap[(row * m.width as i32 + col) as usize] as u32;
                        if cov == 0 {
                            continue;
                        }
                        let a = cov * c.a as u32 / 255;
                        let i = (py * pw + px) as usize;
                        let d = pixels[i];
                        let blend =
                            |s: u8, dv: u8| ((s as u32 * a + dv as u32 * (255 - a)) / 255) as u8;
                        let out_a = (a + d.alpha() as u32 * (255 - a) / 255) as u8;
                        let r = blend(c.r, d.red()).min(out_a);
                        let g = blend(c.g, d.green()).min(out_a);
                        let b = blend(c.b, d.blue()).min(out_a);
                        if let Some(p) = PremultipliedColorU8::from_rgba(r, g, b, out_a) {
                            pixels[i] = p;
                        }
                    }
                }
                m.advance_width
            });
            pen += advance;
            prev = Some(ch);
        }
        pen - x
    }

    /// The straight-alpha color at a pixel (for tests).
    pub fn pixel(&self, x: u32, y: u32) -> Rgba {
        let p = self
            .pixmap
            .pixel(x, y)
            .expect("pixel in bounds")
            .demultiply();
        Rgba {
            r: p.red(),
            g: p.green(),
            b: p.blue(),
            a: p.alpha(),
        }
    }

    /// Straight-alpha RGBA bytes, row-major (for an SDL `ABGR8888` texture).
    pub fn straight_rgba(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.pixmap.data().len());
        for p in self.pixmap.pixels() {
            let c = p.demultiply();
            out.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
        }
        out
    }
}
