//! Fitting the car screen into the window.

/// The picture's rectangle inside the window, aspect ratio preserved.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Letterbox {
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Width.
    pub w: f32,
    /// Height.
    pub h: f32,
}

impl Letterbox {
    /// Largest rectangle with the video's aspect ratio, centred in the window.
    pub fn fit(video: (u32, u32), window: (u32, u32)) -> Letterbox {
        let (vw, vh) = (video.0.max(1) as f32, video.1.max(1) as f32);
        let (ww, wh) = (window.0 as f32, window.1 as f32);
        let scale = (ww / vw).min(wh / vh);
        let (w, h) = (vw * scale, vh * scale);
        Letterbox {
            x: (ww - w) / 2.0,
            y: (wh - h) / 2.0,
            w,
            h,
        }
    }

    /// Window point → video pixel, or `None` outside the picture.
    pub fn to_video(&self, wx: f32, wy: f32, video: (u32, u32)) -> Option<(u32, u32)> {
        let (fx, fy) = ((wx - self.x) / self.w, (wy - self.y) / self.h);
        if !(0.0..1.0).contains(&fx) || !(0.0..1.0).contains(&fy) {
            return None;
        }
        let px = ((fx * video.0 as f32) as u32).min(video.0.saturating_sub(1));
        let py = ((fy * video.1 as f32) as u32).min(video.1.saturating_sub(1));
        Some((px, py))
    }
}

/// The window for a car `screen` on a desktop whose usable part is `usable`: the screen's own
/// size, or within 90 % of the desktop with the screen's shape when it would not fit (a
/// 1920x1080 car on a 1920x1080 desktop). `usable` of zero: the screen's own size.
pub fn window_for(screen: (u32, u32), usable: (u32, u32)) -> (u32, u32) {
    if usable.0 == 0 || usable.1 == 0 {
        return screen;
    }
    let (room_w, room_h) = (usable.0 as f32 * 0.9, usable.1 as f32 * 0.9);
    let (w, h) = (screen.0 as f32, screen.1 as f32);
    if w <= room_w && h <= room_h {
        return screen;
    }
    let scale = (room_w / w).min(room_h / h);
    ((w * scale).round() as u32, (h * scale).round() as u32)
}
