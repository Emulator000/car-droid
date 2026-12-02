//! The key's branding: the pictures listed by a key profile's `brand.toml`, and the mark on
//! the agent's own screens.

use std::path::{Path, PathBuf};

use cardroid_screens::brand::{
    BrandKind, BrandProfile, DEFAULT_TITLE, brand_image, encode_png, write_brand,
};
use cardroid_screens::{KINDS, ScreenImage, default_image, default_image_titled};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn smartbox() -> BrandProfile {
    BrandProfile::load(&repo().join("profiles/keys/smartbox/brand.toml")).unwrap()
}

fn pixel(img: &ScreenImage, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * img.width + x) * 4) as usize;
    img.rgba[i..i + 4].try_into().unwrap()
}

#[test]
fn smartbox_profile_lists_the_vendor_pictures() {
    let profile = smartbox();
    assert_eq!(profile.title, "Car Droid");
    assert_eq!(profile.font, "app/my.ttf");
    let listed: Vec<(&str, u32, u32, bool, BrandKind)> = profile
        .pictures
        .iter()
        .map(|p| (p.path.as_str(), p.width, p.height, p.alpha, p.kind))
        .collect();
    assert_eq!(
        listed,
        [
            ("app/logo/800x480.png", 800, 480, false, BrandKind::Start),
            ("app/logo/1024x480.png", 1024, 480, false, BrandKind::Start),
            ("app/logo/768x884.png", 768, 884, false, BrandKind::Start),
            ("app/logo/aa-n.png", 256, 256, true, BrandKind::Icon),
            ("app/logo/bg.png", 800, 480, true, BrandKind::Background),
            ("app/logo/update.png", 127, 113, true, BrandKind::Update),
        ]
    );
}

#[test]
fn brand_pictures_match_their_declared_size_and_alpha() {
    let profile = smartbox();
    for picture in &profile.pictures {
        let img = brand_image(picture.kind, picture.width, picture.height, &profile.title);
        assert_eq!((img.width, img.height), (picture.width, picture.height));
        let bytes = encode_png(&img, picture.alpha).unwrap();
        let reader = png::Decoder::new(std::io::Cursor::new(bytes))
            .read_info()
            .unwrap();
        let info = reader.info();
        assert_eq!((info.width, info.height), (picture.width, picture.height));
        let expected = if picture.alpha {
            png::ColorType::Rgba
        } else {
            png::ColorType::Rgb
        };
        assert_eq!(info.color_type, expected, "{}", picture.path);
    }
}

#[test]
fn start_keeps_the_text_corner_plain() {
    for (w, h) in [(800, 480), (1024, 480), (768, 884), (1280, 720)] {
        let img = brand_image(BrandKind::Start, w, h, DEFAULT_TITLE);
        let (x0, y0) = (w * 7 / 10, h * 85 / 100);
        let first = pixel(&img, x0, y0);
        for y in y0..h {
            for x in x0..w {
                assert_eq!(pixel(&img, x, y), first, "{w}x{h} at {x},{y}");
            }
        }
        // ...and the picture is not one colour everywhere.
        let drawn = (0..h).any(|y| (0..w).any(|x| pixel(&img, x, y) != first));
        assert!(drawn, "{w}x{h}");
    }
}

#[test]
fn title_is_configurable() {
    let a = brand_image(BrandKind::Start, 800, 480, DEFAULT_TITLE);
    let b = brand_image(BrandKind::Start, 800, 480, "Car Cinema");
    assert_ne!(a.rgba, b.rgba);
    assert_eq!(a, brand_image(BrandKind::Start, 800, 480, DEFAULT_TITLE));
}

#[test]
fn default_screens_show_the_mark() {
    let (w, h) = (800, 480);
    for kind in KINDS {
        for night in [false, true] {
            let with = default_image_titled(kind, w, h, night, Some(DEFAULT_TITLE));
            let without = default_image_titled(kind, w, h, night, None);
            assert_eq!(default_image(kind, w, h, night), with);
            let mut changed = 0;
            for y in 0..h {
                for x in 0..w {
                    if pixel(&with, x, y) != pixel(&without, x, y) {
                        changed += 1;
                        assert!(y < h * 36 / 100, "{} night={night}: {x},{y}", kind.name());
                    }
                }
            }
            assert!(changed > 1000, "{} night={night}: no mark", kind.name());
        }
    }
}

#[test]
fn write_brand_writes_pictures_font_and_license() {
    let profile = BrandProfile::parse(
        r#"
title = "Car Cinema"
font = "app/fonts/my.ttf"
[[picture]]
path = "app/logo/800x480.png"
width = 800
height = 480
alpha = false
kind = "start"
[[picture]]
path = "app/logo/update.png"
width = 127
height = 113
alpha = true
kind = "update"
"#,
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let written = write_brand(&profile, dir.path()).unwrap();
    assert_eq!(written.len(), 4);
    for p in &profile.pictures {
        let bytes = std::fs::read(dir.path().join(&p.path)).unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    }
    let font = std::fs::read(dir.path().join("app/fonts/my.ttf")).unwrap();
    assert_eq!(&font[..4], &[0, 1, 0, 0], "a TrueType font");
    let license = std::fs::read_to_string(dir.path().join("app/fonts/OFL.txt")).unwrap();
    assert!(license.contains("SIL OPEN FONT LICENSE"));
}

#[test]
fn brand_profile_refuses_unsafe_or_odd_entries() {
    let entry = |path: &str, width: u32| {
        BrandProfile::parse(&format!(
            "title = \"t\"\nfont = \"app/my.ttf\"\n[[picture]]\npath = \"{path}\"\n\
             width = {width}\nheight = 10\nalpha = false\nkind = \"icon\"\n"
        ))
    };
    assert!(entry("app/logo/a.png", 10).is_ok());
    assert!(entry("../a.png", 10).is_err());
    assert!(entry("/abs/a.png", 10).is_err());
    assert!(entry("app/logo/a.png", 0).is_err());
    assert!(entry("app/logo/a.png", 8193).is_err());
    assert!(
        BrandProfile::parse("title = \"t\"\nfont = \"../my.ttf\"\n").is_err(),
        "the font path is checked too"
    );
}

#[test]
fn the_device_name_goes_into_the_image_as_a_file() {
    let profile = smartbox();
    assert_eq!(profile.device_name.as_deref(), Some("CarDroid"));
    let dir = tempfile::tempdir().unwrap();
    let written = write_brand(&profile, dir.path()).unwrap();
    let name = dir.path().join("device-name");
    assert!(written.contains(&name), "{written:?}");
    assert_eq!(std::fs::read_to_string(&name).unwrap(), "CarDroid");

    // Without a device name the key keeps the vendor's.
    let plain = BrandProfile::parse("title = \"t\"\nfont = \"app/my.ttf\"\n").unwrap();
    assert_eq!(plain.device_name, None);
    let dir = tempfile::tempdir().unwrap();
    write_brand(&plain, dir.path()).unwrap();
    assert!(!dir.path().join("device-name").exists());
}

#[test]
fn a_device_name_is_one_short_word() {
    let named = |name: &str| {
        BrandProfile::parse(&format!(
            "title = \"t\"\nfont = \"app/my.ttf\"\ndevice_name = \"{name}\"\n"
        ))
    };
    for good in [
        "AndroidAutoTV",
        "Car.Cinema_2",
        "TV-Box",
        "a",
        "abcdefghijklmnopqrst",
    ] {
        assert!(named(good).is_ok(), "{good}");
    }
    // The vendor's scripts use the name unquoted, and a Wi-Fi name holds 32 bytes with the
    // vendor's "-XXXX" after it.
    for bad in [
        "",
        "Car Droid",
        "abcdefghijklmnopqrstu",
        "a'b",
        "a/b",
        "a$b",
        "Ä",
    ] {
        assert!(named(bad).is_err(), "{bad}");
    }
}

#[test]
fn the_icon_is_the_monogram_on_the_field() {
    let img = brand_image(BrandKind::Icon, 256, 256, DEFAULT_TITLE);
    let p = cardroid_brand::active_palette();
    let want = ["field", "accent1", "accent2"].map(|k| p.get(k).unwrap());
    let mut seen = [false; 3];
    for y in 0..256 {
        for x in 0..256 {
            let [r, g, b, a] = pixel(&img, x, y);
            for (i, c) in want.iter().enumerate() {
                seen[i] |= a == 255 && [r, g, b] == *c;
            }
        }
    }
    assert_eq!(seen, [true; 3], "field, accent 1 and accent 2");
    assert_eq!(pixel(&img, 0, 0)[3], 0, "rounded corners");
}

#[test]
fn the_vendor_font_becomes_instrument_sans() {
    let profile = BrandProfile::parse("title = \"Car Droid\"\nfont = \"app/my.ttf\"\n").unwrap();
    let dir = tempfile::tempdir().unwrap();
    write_brand(&profile, dir.path()).unwrap();
    let font = std::fs::read(dir.path().join("app/my.ttf")).unwrap();
    // The name table holds the family name in UTF-16 (big-endian).
    let utf16: Vec<u8> = "Instrument Sans"
        .encode_utf16()
        .flat_map(u16::to_be_bytes)
        .collect();
    assert!(
        font.windows(utf16.len()).any(|w| w == utf16.as_slice()),
        "the brand's text face"
    );
}
