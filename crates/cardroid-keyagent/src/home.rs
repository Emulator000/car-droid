//! The key's home screen on the car: two tiles, Android Auto and the phone's apps.
//!
//! The pictures are drawn at build time (`cardroid-screens`) from the same layout the agent
//! hit-tests the car's touches against, so a tile reacts exactly where it is drawn. The layout
//! is in fractions of the screen, so it fits every car size.

use std::time::Duration;

/// Without a choice, the home screen gives way to Android Auto after this long: a driver who
/// only wants navigation never has to touch anything.
pub const FALLBACK: Duration = Duration::from_secs(10);

/// A tile of the home screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tile {
    AndroidAuto,
    PhoneApps,
}

/// A tile's area in fractions of the screen: left, top, right, bottom.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Area {
    fn contains(&self, x: f32, y: f32) -> bool {
        (self.left..self.right).contains(&x) && (self.top..self.bottom).contains(&y)
    }
}

/// The two tiles, side by side under the title.
pub const TILES: [(Tile, Area); 2] = [
    (
        Tile::AndroidAuto,
        Area {
            left: 0.08,
            top: 0.36,
            right: 0.48,
            bottom: 0.84,
        },
    ),
    (
        Tile::PhoneApps,
        Area {
            left: 0.52,
            top: 0.36,
            right: 0.92,
            bottom: 0.84,
        },
    ),
];

/// The tile at pixel (`x`, `y`) of a `width`x`height` screen, if any.
pub fn tile_at(x: u32, y: u32, width: u32, height: u32) -> Option<Tile> {
    if width == 0 || height == 0 {
        return None;
    }
    let (fx, fy) = (x as f32 / width as f32, y as f32 / height as f32);
    TILES
        .iter()
        .find(|(_, area)| area.contains(fx, fy))
        .map(|(tile, _)| *tile)
}
