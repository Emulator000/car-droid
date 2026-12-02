//! Google Sans text via fontdue, with a glyph cache.

use std::cell::RefCell;
use std::collections::HashMap;

use fontdue::{Font, FontSettings, Metrics};

/// Font cuts bundled with the app (Latin subset of Google Sans v14, OFL).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Weight {
    /// Google Sans Regular (display, headline, title, body large).
    Regular,
    /// Google Sans Medium (titles, labels).
    Medium,
    /// Google Sans Text Regular (small body text).
    Text,
}

type GlyphKey = (Weight, u32, char);

/// The three font cuts plus a rasterisation cache.
pub struct Fonts {
    regular: Font,
    medium: Font,
    text: Font,
    cache: RefCell<HashMap<GlyphKey, (Metrics, Vec<u8>)>>,
}

impl std::fmt::Debug for Fonts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Fonts")
    }
}

fn load(bytes: &'static [u8]) -> Font {
    Font::from_bytes(bytes, FontSettings::default()).expect("bundled font is valid")
}

impl Fonts {
    /// Loads the bundled fonts.
    pub fn load() -> Fonts {
        Fonts {
            regular: load(include_bytes!("../../assets/fonts/GoogleSans-Regular.ttf")),
            medium: load(include_bytes!("../../assets/fonts/GoogleSans-Medium.ttf")),
            text: load(include_bytes!(
                "../../assets/fonts/GoogleSansText-Regular.ttf"
            )),
            cache: RefCell::new(HashMap::new()),
        }
    }

    fn font(&self, w: Weight) -> &Font {
        match w {
            Weight::Regular => &self.regular,
            Weight::Medium => &self.medium,
            Weight::Text => &self.text,
        }
    }

    /// Advance width of `text` at `size` pixels.
    pub fn measure(&self, w: Weight, size: f32, text: &str) -> f32 {
        let font = self.font(w);
        let mut width = 0.0;
        let mut prev = None;
        for c in text.chars() {
            if let Some(p) = prev {
                width += font.horizontal_kern(p, c, size).unwrap_or(0.0);
            }
            width += font.metrics(c, size).advance_width;
            prev = Some(c);
        }
        width
    }

    /// Kerning between two characters.
    pub fn kern(&self, w: Weight, size: f32, a: char, b: char) -> f32 {
        self.font(w).horizontal_kern(a, b, size).unwrap_or(0.0)
    }

    /// Coverage bitmap for one glyph (cached).
    pub fn glyph<R>(
        &self,
        w: Weight,
        size: f32,
        c: char,
        f: impl FnOnce(&Metrics, &[u8]) -> R,
    ) -> R {
        let key = (w, (size * 4.0).round() as u32, c);
        let mut cache = self.cache.borrow_mut();
        let (m, bitmap) = cache
            .entry(key)
            .or_insert_with(|| self.font(w).rasterize(c, size));
        f(m, bitmap)
    }

    /// Truncates `text` with an ellipsis so it fits in `max` pixels.
    pub fn ellipsize(&self, w: Weight, size: f32, text: &str, max: f32) -> String {
        if self.measure(w, size, text) <= max {
            return text.to_string();
        }
        let mut out: String = text.to_string();
        while !out.is_empty() && self.measure(w, size, &format!("{out}…")) > max {
            out.pop();
        }
        format!("{}…", out.trim_end())
    }
}
