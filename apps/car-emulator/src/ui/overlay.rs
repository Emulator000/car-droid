//! The session panel (F1): a translucent Material card with live stats and the emulator's tools,
//! clicked with the mouse: parked or driving, day or night, another screen, another frame rate.

use crate::stats::StatsSnapshot;
use crate::ui::icons::Icon;
use crate::ui::painter::Painter;
use crate::ui::text::Fonts;
use crate::ui::theme::{Rgba, Theme, TypeRole, shape, space};

/// What the panel shows.
#[derive(Debug, Clone)]
pub struct OverlayModel<'a> {
    /// Negotiated video size.
    pub video: (u32, u32),
    /// Frame rate the car asked for.
    pub fps_target: u8,
    /// Last-second statistics.
    pub stats: StatsSnapshot,
    /// Car reports driving.
    pub driving: bool,
    /// Night mode.
    pub night: bool,
    /// Connected device.
    pub device: &'a str,
    /// Car profile name.
    pub car: &'a str,
    /// The screens on offer: each car profile's name and its chip's label.
    pub screens: &'a [(String, String)],
}

/// What a click on the panel asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelAction {
    /// Parked ⇄ driving.
    ToggleDriving,
    /// Day ⇄ night.
    ToggleNight,
    /// Emulate this built-in car (its screen): the session starts again.
    Screen(String),
    /// This frame rate: the session starts again.
    Fps(u8),
}

/// A control of the panel, in the panel's pixels.
#[derive(Debug, Clone)]
pub struct Chip {
    #[allow(missing_docs)]
    pub x: f32,
    #[allow(missing_docs)]
    pub y: f32,
    #[allow(missing_docs)]
    pub w: f32,
    #[allow(missing_docs)]
    pub h: f32,
    /// What a click asks for.
    pub action: PanelAction,
    /// Its text.
    pub label: String,
    /// Its icon, if any.
    pub icon: Option<Icon>,
    /// Drawn selected (the car's current state).
    pub on: bool,
}

/// Where everything of the panel goes at one UI scale.
#[derive(Debug, Clone)]
pub struct PanelLayout {
    /// The panel's size in pixels.
    pub size: (u32, u32),
    /// Its controls.
    pub chips: Vec<Chip>,
    /// Section titles: text and baseline.
    sections: Vec<(&'static str, f32)>,
}

impl PanelLayout {
    /// The control under a point of the panel, if any.
    pub fn hit(&self, x: f32, y: f32) -> Option<PanelAction> {
        self.chips
            .iter()
            .find(|c| x >= c.x && x < c.x + c.w && y >= c.y && y < c.y + c.h)
            .map(|c| c.action.clone())
    }
}

const W: f32 = 380.0;
const ROW: f32 = 26.0;
const CHIP_H: f32 = 32.0;

fn chip_width(f: &Fonts, s: f32, label: &str, icon: bool) -> f32 {
    let (lw, ls, _) = TypeRole::LabelLarge.spec();
    f.measure(lw, ls * s, label) + 2.0 * space::M * s + if icon { 26.0 * s } else { 0.0 }
}

/// Lays the panel out at UI scale `s`.
pub fn layout(f: &Fonts, m: &OverlayModel<'_>, s: f32) -> PanelLayout {
    let x0 = space::XL * s;
    let right = (W - space::XL) * s;
    let mut chips = Vec::new();
    let mut sections = Vec::new();
    // Under the title and the five stats rows.
    let mut y = 76.0 * s + 4.0 * ROW * s + 22.0 * s;
    let mut row = |title: &'static str,
                   items: Vec<(PanelAction, String, Option<Icon>, bool)>,
                   y: &mut f32,
                   chips: &mut Vec<Chip>| {
        sections.push((title, *y + 14.0 * s));
        *y += 24.0 * s;
        let mut x = x0;
        for (action, label, icon, on) in items {
            let w = chip_width(f, s, &label, icon.is_some());
            if x > x0 && x + w > right {
                x = x0;
                *y += CHIP_H * s + space::S * s;
            }
            chips.push(Chip {
                x,
                y: *y,
                w,
                h: CHIP_H * s,
                action,
                label,
                icon,
                on,
            });
            x += w + space::S * s;
        }
        *y += CHIP_H * s + space::M * s;
    };
    let (drive_icon, drive) = (Icon::Car, if m.driving { "Driving" } else { "Parked" });
    let (night_icon, night) = if m.night {
        (Icon::DarkMode, "Night")
    } else {
        (Icon::LightMode, "Day")
    };
    row(
        "Car",
        vec![
            (
                PanelAction::ToggleDriving,
                drive.into(),
                Some(drive_icon),
                m.driving,
            ),
            (
                PanelAction::ToggleNight,
                night.into(),
                Some(night_icon),
                m.night,
            ),
        ],
        &mut y,
        &mut chips,
    );
    row(
        "Screen (the session starts again)",
        m.screens
            .iter()
            .map(|(name, label)| {
                (
                    PanelAction::Screen(name.clone()),
                    label.clone(),
                    None,
                    name == m.car,
                )
            })
            .collect(),
        &mut y,
        &mut chips,
    );
    row(
        "Frame rate",
        [30u8, 60]
            .iter()
            .map(|&fps| {
                (
                    PanelAction::Fps(fps),
                    format!("{fps} fps"),
                    None,
                    m.fps_target == fps,
                )
            })
            .collect(),
        &mut y,
        &mut chips,
    );
    let h = y + 28.0 * s;
    PanelLayout {
        size: ((W * s).ceil() as u32, h.ceil() as u32),
        chips,
        sections,
    }
}

#[allow(clippy::too_many_arguments)]
fn line(
    p: &mut Painter,
    f: &Fonts,
    role: TypeRole,
    s: f32,
    x: f32,
    baseline: f32,
    c: Rgba,
    t: &str,
) -> f32 {
    let (w, size, _) = role.spec();
    p.text(f, w, size * s, x, baseline, c, t)
}

fn draw_chip(p: &mut Painter, f: &Fonts, t: &Theme, s: f32, c: &Chip) {
    let (lw, ls, _) = TypeRole::LabelLarge.spec();
    if c.on {
        p.fill_rounded_rect(c.x, c.y, c.w, c.h, shape::SMALL * s, t.secondary_container);
    } else {
        p.stroke_rounded_rect(
            c.x,
            c.y,
            c.w,
            c.h,
            shape::SMALL * s,
            1.0 * s,
            t.outline_variant,
        );
    }
    let fg = if c.on {
        t.on_secondary_container
    } else {
        t.on_surface_variant
    };
    let mut x = c.x + space::M * s;
    if let Some(icon) = c.icon {
        p.icon(icon, c.x + space::S * s, c.y + 7.0 * s, 18.0 * s, fg);
        x = c.x + space::S * s + 24.0 * s;
    }
    p.text(f, lw, ls * s, x, c.y + 21.0 * s, fg, &c.label);
}

/// Draws the panel laid out as `l` into a painter of its size.
pub fn draw(p: &mut Painter, f: &Fonts, t: &Theme, m: &OverlayModel<'_>, l: &PanelLayout, s: f32) {
    let (w, h) = (l.size.0 as f32, l.size.1 as f32);
    p.clear(Rgba::hex(0).alpha(0));
    p.fill_rounded_rect(
        0.0,
        0.0,
        w,
        h,
        shape::EXTRA_LARGE * s,
        t.surface_container_high.alpha(235),
    );
    let x = space::XL * s;
    p.icon(Icon::Speed, x, 20.0 * s, 24.0 * s, t.primary);
    line(
        p,
        f,
        TypeRole::TitleMedium,
        s,
        x + 32.0 * s,
        38.0 * s,
        t.on_surface,
        "Session",
    );

    let rows = [
        (
            "Video",
            format!(
                "{}×{}  ·  H.264  ·  {} fps target",
                m.video.0, m.video.1, m.fps_target
            ),
        ),
        (
            "Rate",
            format!("{:.0} fps  ·  {:.0} kbit/s", m.stats.fps, m.stats.kbps),
        ),
        (
            "Decode",
            format!(
                "{:.1} ms avg  ·  {} frames",
                m.stats.avg_decode_ms, m.stats.frames_total
            ),
        ),
        (
            "Device",
            f.ellipsize(
                TypeRole::BodyMedium.spec().0,
                14.0 * s,
                m.device,
                w - x - 92.0 * s,
            ),
        ),
        ("Car", m.car.to_string()),
    ];
    for (i, (k, v)) in rows.iter().enumerate() {
        let baseline = 76.0 * s + i as f32 * ROW * s;
        line(
            p,
            f,
            TypeRole::LabelMedium,
            s,
            x,
            baseline,
            t.on_surface_variant,
            k,
        );
        line(
            p,
            f,
            TypeRole::BodyMedium,
            s,
            x + 68.0 * s,
            baseline,
            t.on_surface,
            v,
        );
    }
    for (title, baseline) in &l.sections {
        line(
            p,
            f,
            TypeRole::LabelMedium,
            s,
            x,
            *baseline,
            t.on_surface_variant,
            title,
        );
    }
    for c in &l.chips {
        draw_chip(p, f, t, s, c);
    }
    line(
        p,
        f,
        TypeRole::LabelMedium,
        s,
        x,
        h - 12.0 * s,
        t.outline,
        "F1 tools  ·  F2 driving  ·  F3 night  ·  Esc end",
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::StatsSnapshot;

    fn model<'a>(screens: &'a [(String, String)]) -> OverlayModel<'a> {
        OverlayModel {
            video: (800, 480),
            fps_target: 30,
            stats: StatsSnapshot::default(),
            driving: false,
            night: true,
            device: "key",
            car: "aftermarket-800x480",
            screens,
        }
    }

    fn screens() -> Vec<(String, String)> {
        [
            ("compact-800x480", "800×480 · 120"),
            ("aftermarket-800x480", "800×480 · 170"),
            ("generic-1280x720", "1280×720"),
            ("fhd-1920x1080", "1920×1080"),
        ]
        .iter()
        .map(|(n, l)| (n.to_string(), l.to_string()))
        .collect()
    }

    #[test]
    fn every_control_answers_a_click_on_it() {
        let f = Fonts::load();
        let sc = screens();
        let m = model(&sc);
        for s in [0.6, 1.0, 1.5] {
            let l = layout(&f, &m, s);
            let (w, h) = l.size;
            let mut want = vec![
                PanelAction::ToggleDriving,
                PanelAction::ToggleNight,
                PanelAction::Fps(30),
                PanelAction::Fps(60),
            ];
            want.extend(sc.iter().map(|(n, _)| PanelAction::Screen(n.clone())));
            for a in &want {
                let c = l
                    .chips
                    .iter()
                    .find(|c| &c.action == a)
                    .unwrap_or_else(|| panic!("{a:?} at {s}"));
                // Inside the panel, and found again where it is drawn.
                assert!(
                    c.x >= 0.0 && c.y >= 0.0 && c.x + c.w <= w as f32 && c.y + c.h <= h as f32,
                    "{a:?} at {s}"
                );
                assert_eq!(
                    l.hit(c.x + c.w / 2.0, c.y + c.h / 2.0),
                    Some(a.clone()),
                    "{a:?} at {s}"
                );
            }
            // No two controls overlap.
            for (i, a) in l.chips.iter().enumerate() {
                for b in &l.chips[i + 1..] {
                    let apart = a.x + a.w <= b.x
                        || b.x + b.w <= a.x
                        || a.y + a.h <= b.y
                        || b.y + b.h <= a.y;
                    assert!(apart, "{:?} and {:?} at {s}", a.action, b.action);
                }
            }
            // Beside the controls nothing answers.
            assert_eq!(l.hit(1.0, 1.0), None);
        }
    }

    #[test]
    fn the_current_states_are_on() {
        let f = Fonts::load();
        let sc = screens();
        let l = layout(&f, &model(&sc), 1.0);
        let on = |a: PanelAction| l.chips.iter().find(|c| c.action == a).unwrap().on;
        assert!(!on(PanelAction::ToggleDriving));
        assert!(on(PanelAction::ToggleNight));
        assert!(on(PanelAction::Fps(30)));
        assert!(!on(PanelAction::Fps(60)));
        assert!(on(PanelAction::Screen("aftermarket-800x480".into())));
        assert!(!on(PanelAction::Screen("fhd-1920x1080".into())));
    }
}
