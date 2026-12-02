//! Material Symbols (Rounded, weight 400, Apache-2.0) as vector paths.

use std::sync::OnceLock;

use svgtypes::{SimplePathSegment, SimplifyingPathParser};
use tiny_skia::{Path, PathBuilder};

/// Icons used by the emulator UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum Icon {
    Car,
    Phone,
    Usb,
    WirelessKey,
    Bluetooth,
    Check,
    Error,
    Info,
    Speed,
    DarkMode,
    LightMode,
    ChevronRight,
    Shield,
    Progress,
    Link,
    LinkOff,
    Mic,
    Volume,
    Touch,
    Power,
}

impl Icon {
    /// Every icon.
    pub const ALL: [Icon; 20] = [
        Icon::Car,
        Icon::Phone,
        Icon::Usb,
        Icon::WirelessKey,
        Icon::Bluetooth,
        Icon::Check,
        Icon::Error,
        Icon::Info,
        Icon::Speed,
        Icon::DarkMode,
        Icon::LightMode,
        Icon::ChevronRight,
        Icon::Shield,
        Icon::Progress,
        Icon::Link,
        Icon::LinkOff,
        Icon::Mic,
        Icon::Volume,
        Icon::Touch,
        Icon::Power,
    ];

    fn svg(self) -> &'static str {
        macro_rules! icon {
            ($f:literal) => {
                include_str!(concat!("../../assets/icons/", $f, ".svg"))
            };
        }
        match self {
            Icon::Car => icon!("directions_car-fill"),
            Icon::Phone => icon!("mobile"),
            Icon::Usb => icon!("usb"),
            Icon::WirelessKey => icon!("wifi_tethering"),
            Icon::Bluetooth => icon!("bluetooth"),
            Icon::Check => icon!("check_circle-fill"),
            Icon::Error => icon!("error-fill"),
            Icon::Info => icon!("info"),
            Icon::Speed => icon!("speed"),
            Icon::DarkMode => icon!("dark_mode"),
            Icon::LightMode => icon!("light_mode"),
            Icon::ChevronRight => icon!("chevron_right"),
            Icon::Shield => icon!("shield"),
            Icon::Progress => icon!("progress_activity"),
            Icon::Link => icon!("link"),
            Icon::LinkOff => icon!("link_off"),
            Icon::Mic => icon!("mic"),
            Icon::Volume => icon!("volume_up"),
            Icon::Touch => icon!("touch_app"),
            Icon::Power => icon!("power_settings_new"),
        }
    }

    /// The icon outline in Material Symbols units (`viewBox="0 -960 960 960"`).
    pub fn path(self) -> &'static Path {
        static CACHE: [OnceLock<Path>; 20] = [const { OnceLock::new() }; 20];
        let index = Icon::ALL
            .iter()
            .position(|&i| i == self)
            .expect("listed icon");
        CACHE[index].get_or_init(|| parse(self.svg()).expect("bundled icon parses"))
    }
}

fn parse(svg: &str) -> Option<Path> {
    let start = svg.find(" d=\"")? + 4;
    let end = start + svg[start..].find('"')?;
    let mut pb = PathBuilder::new();
    for seg in SimplifyingPathParser::from(&svg[start..end]) {
        match seg.ok()? {
            SimplePathSegment::MoveTo { x, y } => pb.move_to(x as f32, y as f32),
            SimplePathSegment::LineTo { x, y } => pb.line_to(x as f32, y as f32),
            SimplePathSegment::Quadratic { x1, y1, x, y } => {
                pb.quad_to(x1 as f32, y1 as f32, x as f32, y as f32)
            }
            SimplePathSegment::CurveTo {
                x1,
                y1,
                x2,
                y2,
                x,
                y,
            } => {
                pb.cubic_to(
                    x1 as f32, y1 as f32, x2 as f32, y2 as f32, x as f32, y as f32,
                );
            }
            SimplePathSegment::ClosePath => pb.close(),
        }
    }
    pb.finish()
}
