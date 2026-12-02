// SPDX-License-Identifier: GPL-3.0-or-later
use cardroid_brand::{
    PALETTE_KEYS, active_palette, get, palette, palettes, parse_hex, resolve, rgb, rgb_with, tokens,
};

fn colour_tokens() -> impl Iterator<Item = &'static cardroid_brand::Token> {
    tokens().iter().filter(|t| t.kind == "color")
}

#[test]
fn every_colour_resolves_in_every_palette() {
    assert!(palettes().len() >= 2);
    for p in palettes() {
        for t in colour_tokens() {
            let v = t.value.as_str().unwrap_or_default();
            assert!(resolve(v, p).is_some(), "{}: {v} in {}", t.name(), p.id);
        }
    }
}

#[test]
fn the_active_palette_is_cobalt_and_ice() {
    let p = active_palette();
    assert_eq!(p.id, "cobalt-ice");
    assert_eq!(p.get("accent1"), Some([0x3F, 0x7B, 0xFF]));
    assert_eq!(p.get("field"), Some([0x2B, 0x2F, 0x38]));
}

#[test]
fn roles_follow_the_palette() {
    let cobalt = palette("cobalt-ice").unwrap();
    let rose = palette("rose-blush").unwrap();
    assert_eq!(rgb_with("color.dark.shape1", cobalt), cobalt.get("accent1"));
    assert_eq!(rgb_with("color.dark.shape1", rose), rose.get("accent1"));
    assert_ne!(
        rgb_with("color.light.primary", cobalt),
        rgb_with("color.light.primary", rose)
    );
}

#[test]
fn mixes_follow_css_color_mix() {
    let p = active_palette();
    // 50 % of white and black is mid grey, rounded.
    assert_eq!(
        resolve("color-mix(in srgb, #FFFFFF 50%, #000000)", p),
        Some([128, 128, 128])
    );
    // 70 % paper into ink.
    let (paper, ink) = (p.get("paper").unwrap(), p.get("ink").unwrap());
    let mixed = resolve("color-mix(in srgb, {palette.paper} 70%, {palette.ink})", p).unwrap();
    for i in 0..3 {
        let want = (f32::from(paper[i]) * 0.7 + f32::from(ink[i]) * 0.3).round() as u8;
        assert_eq!(mixed[i], want);
    }
    assert_eq!(resolve("{palette.nothing}", p), None);
    assert_eq!(resolve("color-mix(in srgb, #FFFFFF, #000000)", p), None);
}

#[test]
fn both_schemes_have_the_same_roles() {
    let roles = |scheme: &str| -> Vec<String> {
        tokens()
            .iter()
            .filter(|t| t.path.len() == 3 && t.path[0] == "color" && t.path[1] == scheme)
            .map(|t| t.path[2].clone())
            .collect()
    };
    assert_eq!(roles("dark"), roles("light"));
    assert!(roles("dark").len() >= 30);
}

#[test]
fn the_names_the_key_screens_use_exist() {
    for scheme in ["dark", "light"] {
        for role in [
            "surface",
            "onSurface",
            "onSurfaceVariant",
            "surfaceContainer",
            "field",
            "onField",
            "onFieldVariant",
            "shape1",
            "shape2",
            "error",
            "disabled",
        ] {
            rgb(&format!("color.{scheme}.{role}"));
        }
    }
    for role in ["display", "headline", "title", "body", "label", "overline"] {
        assert!(get(&format!("typography.{role}")).is_some(), "{role}");
    }
    assert_eq!(PALETTE_KEYS.len(), 5);
    assert!(parse_hex("#17191E").is_some());
}
