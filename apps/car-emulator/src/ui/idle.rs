//! The car's own screen when no Android Auto session is showing.

use cardroid_usb::candidate::DeviceSummary;
use tiny_skia::Rect;

use crate::ui::icons::Icon;
use crate::ui::painter::Painter;
use crate::ui::text::Fonts;
use crate::ui::theme::{Rgba, Theme, TypeRole, shape, space};

/// What the car is doing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdlePhase {
    /// Nothing connected.
    Waiting,
    /// No USB: connecting to this TCP endpoint (and again every 2 seconds).
    WaitingFor(String),
    /// Switching a device to accessory mode / handshaking.
    Connecting(String),
    /// Session up, waiting for the first video frame.
    Connected(String),
}

/// Everything the idle screen shows.
#[derive(Debug)]
pub struct IdleModel<'a> {
    /// Car profile name.
    pub car: &'a str,
    /// Car display size.
    pub size: (u32, u32),
    /// Current phase.
    pub phase: IdlePhase,
    /// Devices that can be picked.
    pub candidates: &'a [DeviceSummary],
    /// Last error or end reason (shown as a snackbar).
    pub last: Option<&'a str>,
    /// Row under the pointer.
    pub hover: Option<usize>,
    /// Seconds since start (animations).
    pub time: f32,
}

/// Geometry of the clickable device rows.
#[derive(Debug, Clone, PartialEq)]
pub struct IdleLayout {
    /// UI scale relative to a 1280×720 design.
    pub scale: f32,
    /// Window size.
    pub window: (u32, u32),
    /// Hero card.
    pub hero: Rect,
    /// One rectangle per visible device row.
    pub rows: Vec<Rect>,
}

const ROW_H: f32 = 72.0;
const ROW_GAP: f32 = space::S;

/// Lays out the idle screen for a window and a number of candidates.
pub fn layout(window: (u32, u32), candidates: usize) -> IdleLayout {
    let (w, h) = (window.0 as f32, window.1 as f32);
    let s = (w / 1280.0).min(h / 720.0).clamp(0.6, 2.0);
    let margin = space::XXL * s;
    // Never let the content collapse to zero width (tiny or minimised windows).
    let content_w = (w - 2.0 * margin).min(960.0 * s).max(1.0);
    let left = (w - content_w) / 2.0;
    let hero = Rect::from_xywh(left, 88.0 * s, content_w, 136.0 * s)
        .unwrap_or_else(|| Rect::from_xywh(0.0, 0.0, 1.0, 1.0).expect("unit rect"));
    let list_top = hero.bottom() + 64.0 * s;
    let bottom_reserved = 120.0 * s;
    let fit = (((h - bottom_reserved - list_top) / ((ROW_H + ROW_GAP) * s))
        .floor()
        .max(0.0)) as usize;
    let rows = (0..candidates.min(fit).min(9))
        .filter_map(|i| {
            Rect::from_xywh(
                left,
                list_top + i as f32 * (ROW_H + ROW_GAP) * s,
                content_w,
                ROW_H * s,
            )
        })
        .collect();
    IdleLayout {
        scale: s,
        window,
        hero,
        rows,
    }
}

impl IdleLayout {
    /// The row at a window point.
    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        self.rows
            .iter()
            .position(|r| x >= r.left() && x < r.right() && y >= r.top() && y < r.bottom())
    }
}

fn is_phone(d: &DeviceSummary) -> bool {
    d.interfaces.contains(&(0xff, 0x42, 0x01))
}

#[allow(clippy::too_many_arguments)]
fn text(
    p: &mut Painter,
    f: &Fonts,
    role: TypeRole,
    s: f32,
    x: f32,
    top: f32,
    c: Rgba,
    t: &str,
) -> f32 {
    let (weight, size, line) = role.spec();
    let baseline = top + (line * s + size * s * 0.72) / 2.0;
    p.text(f, weight, size * s, x, baseline, c, t)
}

/// Draws the idle screen.
pub fn draw(p: &mut Painter, f: &Fonts, t: &Theme, m: &IdleModel<'_>, l: &IdleLayout) {
    let s = l.scale;
    let (w, h) = (l.window.0 as f32, l.window.1 as f32);
    p.clear(t.surface);

    // Top app bar.
    let left = l.hero.left();
    p.icon(Icon::Car, left, 28.0 * s, 32.0 * s, t.primary);
    text(
        p,
        f,
        TypeRole::TitleLarge,
        s,
        left + 44.0 * s,
        30.0 * s,
        t.on_surface,
        "cardroid-car",
    );
    let chip = format!("{}  ·  {}×{}", m.car, m.size.0, m.size.1);
    let (cw, cs) = (
        f.measure(TypeRole::LabelLarge.spec().0, 14.0 * s, &chip),
        TypeRole::LabelLarge.spec(),
    );
    let chip_w = cw + 2.0 * space::L * s;
    let chip_x = l.hero.right() - chip_w;
    p.stroke_rounded_rect(
        chip_x,
        26.0 * s,
        chip_w,
        32.0 * s,
        shape::SMALL * s,
        1.0 * s,
        t.outline_variant,
    );
    p.text(
        f,
        cs.0,
        cs.1 * s,
        chip_x + space::L * s,
        47.0 * s,
        t.on_surface_variant,
        &chip,
    );

    // Hero card.
    let hero = l.hero;
    p.fill_rounded_rect(
        hero.x(),
        hero.y(),
        hero.width(),
        hero.height(),
        shape::EXTRA_LARGE * s,
        t.surface_container_high,
    );
    let (cx, cy, r) = (
        hero.x() + 36.0 * s + 36.0 * s,
        hero.y() + hero.height() / 2.0,
        36.0 * s,
    );
    p.fill_circle(cx, cy, r, t.primary);
    let (title, body, icon) = match &m.phase {
        IdlePhase::Waiting => (
            "Waiting for a phone or wireless key".to_string(),
            "Plug in a phone with a USB cable, or a wireless Android Auto key, then pick it below."
                .to_string(),
            Some(Icon::Car),
        ),
        IdlePhase::WaitingFor(addr) => (
            format!("Waiting for {addr}"),
            "Connecting to the key agent; trying again every 2 seconds.".to_string(),
            Some(Icon::Link),
        ),
        IdlePhase::Connecting(d) => (
            format!("Connecting to {d}"),
            "Switching to Android Auto accessory mode…".to_string(),
            None,
        ),
        IdlePhase::Connected(d) => (
            format!("Connected to {d}"),
            "Waiting for the first video frame…".to_string(),
            Some(Icon::Link),
        ),
    };
    match icon {
        Some(i) => p.icon(i, cx - 20.0 * s, cy - 20.0 * s, 40.0 * s, t.on_primary),
        None => {
            let spin = (m.time * 360.0) % 360.0;
            let sweep = 90.0 + 180.0 * (0.5 + 0.5 * (m.time * 2.2).sin());
            p.arc(cx, cy, 16.0 * s, spin, sweep, 4.0 * s, t.on_primary);
        }
    }
    let tx = cx + r + space::XL * s;
    let max_w = hero.right() - tx - space::XL * s;
    let (hw, hs, _) = TypeRole::HeadlineSmall.spec();
    let title = f.ellipsize(hw, hs * s, &title, max_w);
    text(
        p,
        f,
        TypeRole::HeadlineSmall,
        s,
        tx,
        hero.y() + 34.0 * s,
        t.on_surface,
        &title,
    );
    let (bw, bs, _) = TypeRole::BodyLarge.spec();
    let body = f.ellipsize(bw, bs * s, &body, max_w);
    text(
        p,
        f,
        TypeRole::BodyLarge,
        s,
        tx,
        hero.y() + 74.0 * s,
        t.on_surface_variant,
        &body,
    );

    // Devices (none over TCP).
    let over_tcp = matches!(m.phase, IdlePhase::WaitingFor(_));
    let list_label_top = hero.bottom() + 28.0 * s;
    if !over_tcp {
        text(
            p,
            f,
            TypeRole::TitleMedium,
            s,
            left + 4.0 * s,
            list_label_top,
            t.primary,
            "Devices",
        );
    }
    if m.candidates.is_empty() && !over_tcp {
        let y = hero.bottom() + 64.0 * s;
        p.fill_rounded_rect(
            left,
            y,
            hero.width(),
            ROW_H * s,
            shape::LARGE * s,
            t.surface_container,
        );
        p.icon(
            Icon::Info,
            left + space::L * s,
            y + 24.0 * s,
            24.0 * s,
            t.on_surface_variant,
        );
        text(
            p,
            f,
            TypeRole::BodyLarge,
            s,
            left + 56.0 * s,
            y + 12.0 * s,
            t.on_surface,
            "No phone or wireless key detected",
        );
        text(
            p,
            f,
            TypeRole::BodyMedium,
            s,
            left + 56.0 * s,
            y + 38.0 * s,
            t.on_surface_variant,
            "Devices appear here as soon as they are plugged in.",
        );
    }
    for (i, (row, d)) in l.rows.iter().zip(m.candidates).enumerate() {
        let hovered = m.hover == Some(i);
        p.fill_rounded_rect(
            row.x(),
            row.y(),
            row.width(),
            row.height(),
            shape::LARGE * s,
            t.surface_container,
        );
        if hovered {
            p.fill_rounded_rect(
                row.x(),
                row.y(),
                row.width(),
                row.height(),
                shape::LARGE * s,
                t.on_surface.alpha(20),
            );
        }
        let (ix, iy) = (
            row.x() + space::L * s + 20.0 * s,
            row.y() + row.height() / 2.0,
        );
        p.fill_circle(ix, iy, 20.0 * s, t.secondary_container);
        let icon = if is_phone(d) { Icon::Phone } else { Icon::Usb };
        p.icon(
            icon,
            ix - 12.0 * s,
            iy - 12.0 * s,
            24.0 * s,
            t.on_secondary_container,
        );
        let name = format!(
            "{} {}",
            d.manufacturer.as_deref().unwrap_or(""),
            d.product.as_deref().unwrap_or("USB device")
        );
        let detail = format!(
            "{:04x}:{:04x}  ·  USB {}  ·  press {}",
            d.vid,
            d.pid,
            d.path(),
            i + 1
        );
        let tx = ix + 20.0 * s + space::L * s;
        text(
            p,
            f,
            TypeRole::BodyLarge,
            s,
            tx,
            row.y() + 12.0 * s,
            t.on_surface,
            name.trim(),
        );
        text(
            p,
            f,
            TypeRole::BodyMedium,
            s,
            tx,
            row.y() + 38.0 * s,
            t.on_surface_variant,
            &detail,
        );
        let chevron = if hovered {
            t.primary
        } else {
            t.on_surface_variant
        };
        p.icon(
            Icon::ChevronRight,
            row.right() - 40.0 * s,
            iy - 12.0 * s,
            24.0 * s,
            chevron,
        );
    }

    // Backup notice.
    let notice_y = h - 92.0 * s;
    p.icon(
        Icon::Shield,
        left + 4.0 * s,
        notice_y,
        20.0 * s,
        t.on_surface_variant,
    );
    text(
        p,
        f,
        TypeRole::BodyMedium,
        s,
        left + 32.0 * s,
        notice_y,
        t.on_surface_variant,
        "Back up a wireless key before its first connection (see AGENTS.md).",
    );

    // Snackbar.
    if let Some(last) = m.last {
        let (lw, ls, _) = TypeRole::BodyMedium.spec();
        let msg = f.ellipsize(
            lw,
            ls * s,
            last,
            w - 2.0 * left - 2.0 * space::L * s - 28.0 * s,
        );
        let sw = f.measure(lw, ls * s, &msg) + 2.0 * space::L * s + 28.0 * s;
        let sx = (w - sw) / 2.0;
        let sy = h - 56.0 * s;
        p.fill_rounded_rect(
            sx,
            sy,
            sw,
            40.0 * s,
            shape::EXTRA_SMALL * s,
            t.inverse_surface,
        );
        p.icon(
            Icon::Info,
            sx + space::M * s,
            sy + 10.0 * s,
            20.0 * s,
            t.inverse_on_surface,
        );
        text(
            p,
            f,
            TypeRole::BodyMedium,
            s,
            sx + space::M * s + 28.0 * s,
            sy + 10.0 * s,
            t.inverse_on_surface,
            &msg,
        );
    }
}
