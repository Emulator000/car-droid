// SPDX-License-Identifier: GPL-3.0-or-later
//! Car Droid's design tokens, the single source of the brand.
//!
//! - `assets/brand/palettes.json`: the palettes, five colours each (field, ink, paper, accent1,
//!   accent2), and which one is `active`.
//! - `assets/brand/tokens.json` (W3C Design Tokens format): every other token. A colour is a hex
//!   value, a palette colour (`{palette.ink}`) or a mix of two (`color-mix(in srgb, {palette.paper}
//!   70%, {palette.ink})`, the CSS syntax), so switching palettes is one word in `palettes.json`.
//!
//! The key's screens read the resolved colours here ([`rgb`]); [`css`] writes `web/tokens.css`
//! (palette colours as custom properties, roles referring to them, every palette selectable with
//! `data-palette` on `<html>`), [`kotlin`] writes the app's `BrandTokens.kt` and [`mark_svg`]
//! the mark (`cargo run -p cardroid-brand --example css|kotlin|mark|icon`; `tests/generated.rs`
//! fails when a committed file drifts).

use std::fmt::Write as _;
use std::sync::OnceLock;

#[cfg(feature = "desktop")]
pub mod desktop;

use serde_json::Value;

/// The tokens file, built in.
pub const TOKENS_JSON: &str = include_str!("../../../assets/brand/tokens.json");
/// The palettes file, built in.
pub const PALETTES_JSON: &str = include_str!("../../../assets/brand/palettes.json");

/// The five colours of a palette, in order.
pub const PALETTE_KEYS: [&str; 5] = ["field", "ink", "paper", "accent1", "accent2"];

/// The monogram's C on its 100-unit grid: an open half-stadium 12 thick.
pub const MONOGRAM_C: &str = "M48 18H38A32 32 0 0 0 38 82H48V70H38A20 20 0 0 1 38 30H48Z";
/// The monogram's D on its 100-unit grid: a solid half-stadium. Together C and D span x 6–94,
/// y 18–82.
pub const MONOGRAM_D: &str = "M54 18H62A32 32 0 0 1 62 82H54Z";

/// One token: its path in the file (`["color", "dark", "primary"]`), its `$type` and `$value`.
#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub path: Vec<String>,
    pub kind: String,
    pub value: Value,
}

impl Token {
    /// The path joined with dots: `color.dark.primary`.
    pub fn name(&self) -> String {
        self.path.join(".")
    }
}

/// A palette from `palettes.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palette {
    /// Its key (`cobalt-ice`).
    pub id: String,
    /// Its display name (`Cobalt & Ice`).
    pub name: String,
    /// The five colours in [`PALETTE_KEYS`] order.
    pub colours: [[u8; 3]; 5],
}

impl Palette {
    /// The colour named `key` (one of [`PALETTE_KEYS`]).
    pub fn get(&self, key: &str) -> Option<[u8; 3]> {
        PALETTE_KEYS
            .iter()
            .position(|k| *k == key)
            .map(|i| self.colours[i])
    }
}

fn walk(path: &mut Vec<String>, node: &Value, inherited: Option<&str>, out: &mut Vec<Token>) {
    let Value::Object(map) = node else { return };
    let kind = map.get("$type").and_then(Value::as_str).or(inherited);
    if let Some(value) = map.get("$value") {
        out.push(Token {
            path: path.clone(),
            kind: kind.unwrap_or_default().to_owned(),
            value: value.clone(),
        });
        return;
    }
    for (key, child) in map {
        if key.starts_with('$') {
            continue;
        }
        path.push(key.clone());
        walk(path, child, kind, out);
        path.pop();
    }
}

/// Every token of `json`, in file order.
///
/// # Errors
/// When `json` is not valid JSON.
pub fn parse(json: &str) -> Result<Vec<Token>, serde_json::Error> {
    let root: Value = serde_json::from_str(json)?;
    let mut out = Vec::new();
    walk(&mut Vec::new(), &root, None, &mut out);
    Ok(out)
}

/// The palettes of `json` and the id of the active one.
///
/// # Errors
/// When `json` is not valid JSON or a palette lacks a colour or has one that is not hex.
pub fn parse_palettes(json: &str) -> Result<(Vec<Palette>, String), String> {
    let root: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let active = root
        .get("active")
        .and_then(Value::as_str)
        .ok_or("no `active` palette")?
        .to_owned();
    let Some(Value::Object(map)) = root.get("palettes") else {
        return Err("no `palettes`".into());
    };
    let mut out = Vec::new();
    for (id, p) in map {
        let mut colours = [[0; 3]; 5];
        for (i, key) in PALETTE_KEYS.iter().enumerate() {
            let hex = p
                .get(*key)
                .and_then(Value::as_str)
                .and_then(parse_hex)
                .ok_or_else(|| format!("palette {id}: no hex `{key}`"))?;
            colours[i] = [hex[0], hex[1], hex[2]];
        }
        let name = p
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(id)
            .to_owned();
        out.push(Palette {
            id: id.clone(),
            name,
            colours,
        });
    }
    Ok((out, active))
}

/// The built-in tokens (parsed once; `tests/tokens.rs` keeps the file valid).
pub fn tokens() -> &'static [Token] {
    static TOKENS: OnceLock<Vec<Token>> = OnceLock::new();
    TOKENS.get_or_init(|| parse(TOKENS_JSON).expect("assets/brand/tokens.json is valid JSON"))
}

fn built_in_palettes() -> &'static (Vec<Palette>, String) {
    static PALETTES: OnceLock<(Vec<Palette>, String)> = OnceLock::new();
    PALETTES
        .get_or_init(|| parse_palettes(PALETTES_JSON).expect("assets/brand/palettes.json is valid"))
}

/// Every built-in palette.
pub fn palettes() -> &'static [Palette] {
    &built_in_palettes().0
}

/// The palette called `id`.
pub fn palette(id: &str) -> Option<&'static Palette> {
    palettes().iter().find(|p| p.id == id)
}

/// The palette the brand uses (`active` in `palettes.json`).
///
/// # Panics
/// When `active` names no palette (`tests/tokens.rs` checks it).
pub fn active_palette() -> &'static Palette {
    let id = &built_in_palettes().1;
    palette(id).unwrap_or_else(|| panic!("the active palette {id} does not exist"))
}

/// The token named `name` (`color.dark.primary`).
pub fn get(name: &str) -> Option<&'static Token> {
    tokens().iter().find(|t| t.name() == name)
}

/// `#RRGGBB` or `#RRGGBBAA` as RGBA.
pub fn parse_hex(s: &str) -> Option<[u8; 4]> {
    let hex = s.strip_prefix('#')?;
    let byte = |i: usize| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
    match hex.len() {
        6 => Some([byte(0)?, byte(2)?, byte(4)?, 255]),
        8 => Some([byte(0)?, byte(2)?, byte(4)?, byte(6)?]),
        _ => None,
    }
}

fn operand(s: &str, p: &Palette) -> Option<[u8; 3]> {
    let s = s.trim();
    if let Some(key) = s
        .strip_prefix("{palette.")
        .and_then(|k| k.strip_suffix('}'))
    {
        return p.get(key);
    }
    let c = parse_hex(s)?;
    Some([c[0], c[1], c[2]])
}

/// A colour value against palette `p`: hex, `{palette.<key>}` or `color-mix(in srgb, A n%, B)`
/// (n % of A, the rest of B, in sRGB as CSS mixes them).
pub fn resolve(expr: &str, p: &Palette) -> Option<[u8; 3]> {
    let expr = expr.trim();
    let Some(inner) = expr
        .strip_prefix("color-mix(in srgb,")
        .and_then(|s| s.strip_suffix(')'))
    else {
        return operand(expr, p);
    };
    let (first, second) = inner.split_once(',')?;
    let (a, amount) = first.trim().rsplit_once(' ')?;
    let share = amount.strip_suffix('%')?.parse::<f32>().ok()? / 100.0;
    let (a, b) = (operand(a, p)?, operand(second, p)?);
    let mut out = [0; 3];
    for i in 0..3 {
        let v = f32::from(a[i]) * share + f32::from(b[i]) * (1.0 - share);
        out[i] = v.round().clamp(0.0, 255.0) as u8;
    }
    Some(out)
}

/// The colour token `name` resolved against palette `p`.
pub fn rgb_with(name: &str, p: &Palette) -> Option<[u8; 3]> {
    resolve(get(name)?.value.as_str()?, p)
}

/// The colour token `name` in the active palette.
///
/// # Panics
/// When there is no such colour token (`tests/tokens.rs` checks every name the screens use).
pub fn rgb(name: &str) -> [u8; 3] {
    rgb_with(name, active_palette()).unwrap_or_else(|| panic!("no colour token {name}"))
}

fn kebab(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        if ch.is_ascii_uppercase() {
            out.push('-');
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

fn hex(c: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

/// A colour value for CSS: palette references become `var(--cd-palette-*)`.
fn css_colour(expr: &str) -> String {
    let mut out = expr.to_owned();
    for key in PALETTE_KEYS {
        out = out.replace(
            &format!("{{palette.{key}}}"),
            &format!("var(--cd-palette-{key})"),
        );
    }
    out
}

fn css_value(t: &Token) -> String {
    match (t.kind.as_str(), &t.value) {
        ("color", Value::String(s)) => css_colour(s),
        ("fontFamily", Value::Array(names)) => names
            .iter()
            .filter_map(Value::as_str)
            .map(|n| {
                if matches!(n, "system-ui" | "sans-serif" | "serif" | "monospace") {
                    n.to_owned()
                } else {
                    format!("\"{n}\"")
                }
            })
            .collect::<Vec<_>>()
            .join(", "),
        ("cubicBezier", Value::Array(p)) => format!(
            "cubic-bezier({})",
            p.iter()
                .map(Value::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        ("shadow", v) => {
            let f = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("0px");
            format!(
                "{} {} {} {} {}",
                f("offsetX"),
                f("offsetY"),
                f("blur"),
                f("spread"),
                f("color")
            )
        }
        (_, Value::String(s)) => s.clone(),
        (_, v) => v.to_string(),
    }
}

fn css_name(t: &Token) -> String {
    let p: Vec<&str> = t.path.iter().map(String::as_str).collect();
    match p.as_slice() {
        ["color", "dark" | "light", role] => kebab(role),
        ["font", "family", f] => format!("font-{}", kebab(f)),
        ["font", "weight", w] => format!("weight-{}", kebab(w)),
        rest => rest.iter().map(|s| kebab(s)).collect::<Vec<_>>().join("-"),
    }
}

fn css_roles(out: &mut String, indent: &str, scheme: &str) {
    for t in tokens() {
        if t.path.len() == 3 && t.path[0] == "color" && t.path[1] == scheme {
            let _ = writeln!(out, "{indent}--cd-{}: {};", css_name(t), css_value(t));
        }
    }
}

fn css_palette(out: &mut String, indent: &str, p: &Palette) {
    for (key, colour) in PALETTE_KEYS.iter().zip(p.colours) {
        let _ = writeln!(out, "{indent}--cd-palette-{key}: {};", hex(colour));
    }
}

/// `web/tokens.css`: every token as a `--cd-*` custom property. The active palette's five
/// colours by default and any palette with `data-palette="<id>"` on `<html>`; light roles by
/// default, dark roles when the system prefers dark (unless `data-theme="light"`) or with
/// `data-theme="dark"`.
pub fn css() -> String {
    let mut out = String::from(
        "/* Car Droid design tokens. Generated from assets/brand/tokens.json and palettes.json by\n   \
         `cargo run -p cardroid-brand --example css > web/tokens.css`: do not edit by hand.\n   \
         Switch palettes with data-palette on <html>; switch schemes with data-theme. */\n\n",
    );
    out.push_str(":root {\n  color-scheme: light dark;\n");
    css_palette(&mut out, "  ", active_palette());
    for t in tokens() {
        if t.path[0] == "color" {
            continue;
        }
        if t.kind == "typography" {
            let name = kebab(&t.path[1]);
            if let Some(family) = t.value.get("fontFamily").and_then(Value::as_str) {
                let _ = writeln!(out, "  --cd-type-{name}-family: var(--cd-font-{family});");
            }
            for (key, prop) in [
                ("fontWeight", "weight"),
                ("fontSize", "size"),
                ("lineHeight", "line-height"),
                ("letterSpacing", "letter-spacing"),
            ] {
                if let Some(v) = t.value.get(key) {
                    let v = v.as_str().map_or_else(|| v.to_string(), str::to_owned);
                    let _ = writeln!(out, "  --cd-type-{name}-{prop}: {v};");
                }
            }
            continue;
        }
        let _ = writeln!(out, "  --cd-{}: {};", css_name(t), css_value(t));
    }
    css_roles(&mut out, "  ", "light");
    out.push_str("}\n");
    for p in palettes() {
        let _ = writeln!(
            out,
            "\n/* {} */\n:root[data-palette=\"{}\"] {{",
            p.name, p.id
        );
        css_palette(&mut out, "  ", p);
        out.push_str("}\n");
    }
    out.push_str(
        "\n@media (prefers-color-scheme: dark) {\n  :root:not([data-theme=\"light\"]) {\n    \
         color-scheme: dark;\n",
    );
    css_roles(&mut out, "    ", "dark");
    out.push_str("  }\n}\n\n:root[data-theme=\"dark\"] {\n  color-scheme: dark;\n");
    css_roles(&mut out, "  ", "dark");
    out.push_str("}\n");
    out
}

fn argb(c: [u8; 3]) -> String {
    format!("0xFF{:02X}{:02X}{:02X}L", c[0], c[1], c[2])
}

fn number(v: &Value) -> String {
    let s = v.as_str().map_or_else(|| v.to_string(), str::to_owned);
    format!("{}f", s.trim_end_matches("px"))
}

/// The app's `BrandTokens.kt` (package `app.cardroid.core.brand`), resolved for the active
/// palette: colours as ARGB `Long`s, sizes in dp (sp for type), durations in milliseconds.
pub fn kotlin() -> String {
    let p = active_palette();
    let mut out = String::from(
        "// SPDX-License-Identifier: GPL-3.0-or-later\n\
         // Generated from assets/brand/tokens.json and palettes.json by\n\
         // `cargo run -p cardroid-brand --example kotlin`: do not edit by hand.\n\
         package app.cardroid.core.brand\n\n\
         /**\n * Car Droid's design tokens as plain values, resolved for the active palette: colours ARGB,\n \
         * sizes in dp (type in sp), durations in ms.\n */\n\
         @Suppress(\"MemberVisibilityCanBePrivate\")\n\
         object BrandTokens {\n",
    );
    let group = |out: &mut String, title: &str, lines: Vec<String>| {
        if lines.is_empty() {
            return;
        }
        let _ = writeln!(out, "    object {title} {{");
        for line in lines {
            let _ = writeln!(out, "        {line}");
        }
        out.push_str("    }\n\n");
    };
    let mut palette = vec![
        format!("const val id = \"{}\"", p.id),
        format!("const val name = \"{}\"", p.name),
    ];
    for (key, c) in PALETTE_KEYS.iter().zip(p.colours) {
        palette.push(format!("const val {key} = {}", argb(c)));
    }
    group(&mut out, "Palette", palette);
    for (title, scheme) in [("Dark", "dark"), ("Light", "light")] {
        let lines = tokens()
            .iter()
            .filter(|t| t.path.len() == 3 && t.path[0] == "color" && t.path[1] == scheme)
            .map(|t| {
                let c = t
                    .value
                    .as_str()
                    .and_then(|v| resolve(v, p))
                    .unwrap_or([0; 3]);
                format!("const val {} = {}", t.path[2], argb(c))
            })
            .collect();
        group(&mut out, title, lines);
    }
    for (title, group_name, prefix) in [("Radius", "radius", ""), ("Space", "space", "s")] {
        let lines = tokens()
            .iter()
            .filter(|t| t.path[0] == group_name)
            .map(|t| format!("const val {prefix}{} = {}", t.path[1], number(&t.value)))
            .collect();
        group(&mut out, title, lines);
    }
    group(
        &mut out,
        "Mark",
        vec![
            "/** The monogram's C and D as SVG path data on a 100-unit grid. */".to_owned(),
            format!("const val c = \"{MONOGRAM_C}\""),
            format!("const val d = \"{MONOGRAM_D}\""),
        ],
    );
    let durations = tokens()
        .iter()
        .filter(|t| t.path[0] == "duration")
        .map(|t| {
            let ms = t.value.as_str().unwrap_or("0").trim_end_matches("ms");
            format!("const val {} = {ms}", t.path[1])
        })
        .collect();
    group(&mut out, "Duration", durations);
    out.push_str(
        "    /** A type role: family (display or text), weight, size, line height and letter spacing in sp. */\n    \
         class Style(\n        val family: String,\n        val weight: Int,\n        val size: Float,\n        \
         val lineHeight: Float,\n        val letterSpacing: Float,\n    )\n\n",
    );
    let styles = tokens()
        .iter()
        .filter(|t| t.kind == "typography")
        .map(|t| {
            let v = &t.value;
            let family = v
                .get("fontFamily")
                .and_then(Value::as_str)
                .unwrap_or("text");
            let weight = v.get("fontWeight").and_then(Value::as_i64).unwrap_or(400);
            let f = |k: &str| v.get(k).map(number).unwrap_or_else(|| "0f".into());
            format!(
                "val {} = Style(\"{family}\", {weight}, {}, {}, {})",
                t.path[1],
                f("fontSize"),
                f("lineHeight"),
                f("letterSpacing")
            )
        })
        .collect();
    group(&mut out, "Type", styles);
    while out.ends_with('\n') {
        out.pop();
    }
    out.push_str("\n}\n");
    out
}

/// The mark as SVG for palette `p`: the monogram, its C in accent 1 and its D in accent 2;
/// with `tile`, on a field-coloured rounded square at 64 % (the app icon).
pub fn mark_svg(p: &Palette, tile: bool) -> String {
    let c = |k: &str| hex(p.get(k).unwrap_or([0; 3]));
    let mut out = String::from(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 100\" width=\"512\" height=\"512\">\n  \
         <!-- Car Droid's mark, generated by cardroid-brand (its mark and icon examples) from\n       \
         assets/brand/palettes.json: a C (an open half-stadium) in accent 1 and a D (a solid one)\n       \
         in accent 2, on a 100-unit grid. -->\n",
    );
    let (open, close) = if tile {
        let _ = writeln!(
            out,
            "  <rect width=\"100\" height=\"100\" rx=\"22\" fill=\"{}\"/>",
            c("field")
        );
        (
            "  <g transform=\"translate(18 18) scale(0.64)\">\n",
            "  </g>\n",
        )
    } else {
        ("", "")
    };
    out.push_str(open);
    let pad = if tile { "    " } else { "  " };
    let _ = writeln!(
        out,
        "{pad}<path fill=\"{}\" d=\"{MONOGRAM_C}\"/>",
        c("accent1")
    );
    let _ = writeln!(
        out,
        "{pad}<path fill=\"{}\" d=\"{MONOGRAM_D}\"/>",
        c("accent2")
    );
    out.push_str(close);
    out.push_str("</svg>\n");
    out
}

/// Which layer of the Android adaptive icon [`android_icon`] writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconLayer {
    /// The field colour, full bleed.
    Background,
    /// The monogram in its two accents, inside the 66 dp safe zone.
    Foreground,
    /// The monogram in one colour, for themed icons.
    Monochrome,
}

/// A layer of the app's adaptive icon as an Android vector drawable (108 dp canvas, the
/// monogram at 60 %), for palette `p`.
pub fn android_icon(p: &Palette, layer: IconLayer) -> String {
    let argb = |k: &str| {
        let c = p.get(k).unwrap_or([0; 3]);
        format!("#FF{:02X}{:02X}{:02X}", c[0], c[1], c[2])
    };
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <!-- SPDX-License-Identifier: GPL-3.0-or-later -->\n\
         <!-- Generated by cardroid-brand (its android-icon example) from assets/brand: do not edit\n     \
         by hand. -->\n\
         <vector xmlns:android=\"http://schemas.android.com/apk/res/android\"\n    \
         android:width=\"108dp\"\n    android:height=\"108dp\"\n    \
         android:viewportWidth=\"108\"\n    android:viewportHeight=\"108\">\n",
    );
    match layer {
        IconLayer::Background => {
            let _ = writeln!(
                out,
                "    <path\n        android:pathData=\"M0,0 H108 V108 H0 Z\"\n        android:fillColor=\"{}\" />",
                argb("field")
            );
        }
        IconLayer::Foreground | IconLayer::Monochrome => {
            let (c, d) = if layer == IconLayer::Foreground {
                (argb("accent1"), argb("accent2"))
            } else {
                ("#FFFFFFFF".to_owned(), "#FFFFFFFF".to_owned())
            };
            out.push_str(
                "    <group\n        android:translateX=\"24\"\n        android:translateY=\"24\"\n        \
                 android:scaleX=\"0.6\"\n        android:scaleY=\"0.6\">\n",
            );
            let _ = writeln!(
                out,
                "        <path\n            android:pathData=\"{MONOGRAM_C}\"\n            android:fillColor=\"{c}\" />"
            );
            let _ = writeln!(
                out,
                "        <path\n            android:pathData=\"{MONOGRAM_D}\"\n            android:fillColor=\"{d}\" />"
            );
            out.push_str("    </group>\n");
        }
    }
    out.push_str("</vector>\n");
    out
}

/// The tokens Android resources take as colours, each named `brand_<scheme>_<role>`: the car
/// shell's starting window paints the launcher's background (`color.dark.background`).
const ANDROID_COLOURS: [&str; 1] = ["color.dark.background"];

/// Car Droid's colours as Android resources (`res/values/brand_colours.xml`), for palette `p`.
pub fn android_colours(p: &Palette) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <!-- SPDX-License-Identifier: GPL-3.0-or-later -->\n\
         <!-- Generated by cardroid-brand (its android-icon example) from assets/brand: do not edit\n     \
         by hand. -->\n<resources>\n",
    );
    for name in ANDROID_COLOURS {
        let c = get(name)
            .and_then(|t| t.value.as_str())
            .and_then(|v| resolve(v, p))
            .unwrap_or([0; 3]);
        let res = name
            .strip_prefix("color.")
            .unwrap_or(name)
            .replace('.', "_");
        let _ = writeln!(
            out,
            "    <color name=\"brand_{res}\">#FF{:02X}{:02X}{:02X}</color>",
            c[0], c[1], c[2]
        );
    }
    out.push_str("</resources>\n");
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn generated_xml_comments_hold_no_double_hyphen() {
        for p in super::palettes() {
            let mut texts = vec![
                super::mark_svg(p, false),
                super::mark_svg(p, true),
                super::android_colours(p),
            ];
            for layer in [
                super::IconLayer::Background,
                super::IconLayer::Foreground,
                super::IconLayer::Monochrome,
            ] {
                texts.push(super::android_icon(p, layer));
            }
            for text in texts {
                for comment in text.split("<!--").skip(1) {
                    let body = comment.split("-->").next().unwrap_or_default();
                    assert!(!body.contains("--"), "XML comments may not hold --: {body}");
                }
            }
        }
    }
}
