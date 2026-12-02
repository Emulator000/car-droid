//! Design tokens: Material 3 dark color scheme (Google blue seed), shapes, spacing, type.

use crate::ui::text::Weight;

/// A straight (non-premultiplied) RGBA color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgba {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
    /// Alpha.
    pub a: u8,
}

impl Rgba {
    /// Opaque color from `0xRRGGBB`.
    pub const fn hex(v: u32) -> Rgba {
        Rgba {
            r: ((v >> 16) & 0xff) as u8,
            g: ((v >> 8) & 0xff) as u8,
            b: (v & 0xff) as u8,
            a: 255,
        }
    }

    /// Same color with alpha `a`.
    pub const fn alpha(self, a: u8) -> Rgba {
        Rgba { a, ..self }
    }

    /// As a tiny-skia color.
    pub fn skia(self) -> tiny_skia::Color {
        tiny_skia::Color::from_rgba8(self.r, self.g, self.b, self.a)
    }
}

/// Material 3 color roles used by the emulator (dark scheme).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)]
pub struct Theme {
    pub surface: Rgba,
    pub surface_container_low: Rgba,
    pub surface_container: Rgba,
    pub surface_container_high: Rgba,
    pub surface_container_highest: Rgba,
    pub on_surface: Rgba,
    pub on_surface_variant: Rgba,
    pub outline: Rgba,
    pub outline_variant: Rgba,
    pub primary: Rgba,
    pub on_primary: Rgba,
    pub primary_container: Rgba,
    pub on_primary_container: Rgba,
    pub secondary_container: Rgba,
    pub on_secondary_container: Rgba,
    pub tertiary: Rgba,
    pub error: Rgba,
    pub error_container: Rgba,
    pub on_error_container: Rgba,
    pub inverse_surface: Rgba,
    pub inverse_on_surface: Rgba,
}

impl Theme {
    /// The dark scheme (Google Material 3 values for a Google-blue seed).
    pub const fn dark() -> Theme {
        Theme {
            surface: Rgba::hex(0x131314),
            surface_container_low: Rgba::hex(0x1B1B1B),
            surface_container: Rgba::hex(0x1E1F20),
            surface_container_high: Rgba::hex(0x282A2C),
            surface_container_highest: Rgba::hex(0x333537),
            on_surface: Rgba::hex(0xE3E3E3),
            on_surface_variant: Rgba::hex(0xC4C7C5),
            outline: Rgba::hex(0x8E918F),
            outline_variant: Rgba::hex(0x444746),
            primary: Rgba::hex(0xA8C7FA),
            on_primary: Rgba::hex(0x062E6F),
            primary_container: Rgba::hex(0x0842A0),
            on_primary_container: Rgba::hex(0xD3E3FD),
            secondary_container: Rgba::hex(0x004A77),
            on_secondary_container: Rgba::hex(0xC2E7FF),
            tertiary: Rgba::hex(0x6DD58C),
            error: Rgba::hex(0xF2B8B5),
            error_container: Rgba::hex(0x8C1D18),
            on_error_container: Rgba::hex(0xF9DEDC),
            inverse_surface: Rgba::hex(0xE3E3E3),
            inverse_on_surface: Rgba::hex(0x303030),
        }
    }
}

/// Corner radii (dp).
pub mod shape {
    /// Snackbars.
    pub const EXTRA_SMALL: f32 = 4.0;
    /// Chips.
    pub const SMALL: f32 = 8.0;
    /// Cards.
    pub const MEDIUM: f32 = 12.0;
    /// List items, sheets.
    pub const LARGE: f32 = 16.0;
    /// Hero cards, dialogs.
    pub const EXTRA_LARGE: f32 = 28.0;
}

/// Spacing scale (dp).
pub mod space {
    #![allow(missing_docs)]
    pub const XS: f32 = 4.0;
    pub const S: f32 = 8.0;
    pub const M: f32 = 12.0;
    pub const L: f32 = 16.0;
    pub const XL: f32 = 24.0;
    pub const XXL: f32 = 32.0;
}

/// Material 3 type roles used by the emulator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum TypeRole {
    HeadlineSmall,
    TitleLarge,
    TitleMedium,
    BodyLarge,
    BodyMedium,
    LabelLarge,
    LabelMedium,
}

impl TypeRole {
    /// `(weight, size, line height)` in dp.
    pub const fn spec(self) -> (Weight, f32, f32) {
        match self {
            TypeRole::HeadlineSmall => (Weight::Regular, 24.0, 32.0),
            TypeRole::TitleLarge => (Weight::Regular, 22.0, 28.0),
            TypeRole::TitleMedium => (Weight::Medium, 16.0, 24.0),
            TypeRole::BodyLarge => (Weight::Regular, 16.0, 24.0),
            TypeRole::BodyMedium => (Weight::Text, 14.0, 20.0),
            TypeRole::LabelLarge => (Weight::Medium, 14.0, 20.0),
            TypeRole::LabelMedium => (Weight::Medium, 12.0, 16.0),
        }
    }
}
