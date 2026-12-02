use cardroid_keyagent::screens::{self, ScreenKind};
use cardroid_screens::{
    KINDS, SIZES, ScreenImage, ScreensError, convert_dir, default_image, encode, fit, load_png,
};
use openh264::decoder::Decoder;
use openh264::formats::YUVSource;

fn nal_types(annex_b: &[u8]) -> Vec<u8> {
    openh264::nal_units(annex_b)
        .map(|n| {
            let start = if n.starts_with(&[0, 0, 0, 1]) { 4 } else { 3 };
            n[start] & 0x1f
        })
        .collect()
}

fn solid(width: u32, height: u32, rgb: [u8; 3]) -> ScreenImage {
    let mut rgba = Vec::new();
    for _ in 0..width * height {
        rgba.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
    }
    ScreenImage {
        width,
        height,
        rgba,
    }
}

fn pixel(img: &ScreenImage, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * img.width + x) * 4) as usize;
    img.rgba[i..i + 4].try_into().unwrap()
}

fn save_png(img: &ScreenImage, path: &std::path::Path) {
    let mut pm = tiny_skia::Pixmap::new(img.width, img.height).unwrap();
    for (dst, src) in pm.pixels_mut().iter_mut().zip(img.rgba.chunks(4)) {
        *dst = tiny_skia::ColorU8::from_rgba(src[0], src[1], src[2], src[3]).premultiply();
    }
    pm.save_png(path).unwrap();
}

#[test]
fn default_screens_decode_at_every_size() {
    for (w, h) in SIZES {
        for kind in KINDS {
            for night in [false, true] {
                let img = default_image(kind, w, h, night);
                assert_eq!((img.width, img.height), (w, h));
                let screen = encode(&[img], 10).unwrap();
                let config = nal_types(&screen.codec_config);
                assert!(config.contains(&7) && config.contains(&8), "SPS and PPS");
                assert!(
                    nal_types(&screen.frames[0]).contains(&5),
                    "first frame is IDR"
                );
                let mut decoder = Decoder::new().unwrap();
                decoder.decode(&screen.codec_config).unwrap();
                let yuv = decoder
                    .decode(&screen.frames[0])
                    .unwrap()
                    .expect("a decoded picture");
                assert_eq!(yuv.dimensions(), (w as usize, h as usize));
            }
        }
    }
}

#[test]
fn night_and_day_defaults_differ() {
    let day = default_image(ScreenKind::Waiting, 800, 480, false);
    let night = default_image(ScreenKind::Waiting, 800, 480, true);
    assert_ne!(day.rgba, night.rgba);
}

#[test]
fn png_is_letterboxed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("square.png");
    save_png(&solid(100, 100, [255, 0, 0]), &path);
    let img = load_png(&path).unwrap();
    assert_eq!((img.width, img.height), (100, 100));
    let out = fit(&img, 800, 480);
    assert_eq!((out.width, out.height), (800, 480));
    assert_eq!(pixel(&out, 0, 240), [0, 0, 0, 255]);
    assert_eq!(pixel(&out, 159, 240), [0, 0, 0, 255]);
    assert_eq!(pixel(&out, 400, 240), [255, 0, 0, 255]);
    assert_eq!(pixel(&out, 641, 240), [0, 0, 0, 255]);
    assert_eq!(pixel(&out, 799, 479), [0, 0, 0, 255]);
    // A tall picture gets bars above and below instead.
    let wide = fit(&solid(200, 50, [0, 255, 0]), 800, 480);
    assert_eq!(pixel(&wide, 400, 0), [0, 0, 0, 255]);
    assert_eq!(pixel(&wide, 400, 240), [0, 255, 0, 255]);
}

#[test]
fn bad_png_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bad.png");
    std::fs::write(&path, b"this is not a png").unwrap();
    assert!(matches!(load_png(&path), Err(ScreensError::Png { .. })));
    assert!(load_png(&dir.path().join("missing.png")).is_err());
}

#[test]
fn sequence_keeps_frame_count() {
    let frames: Vec<_> = (0..5).map(|i| solid(320, 240, [i * 40, 10, 10])).collect();
    let screen = encode(&frames, 12).unwrap();
    assert_eq!(screen.fps, 12);
    assert_eq!(screen.frames.len(), 5);
    assert!(nal_types(&screen.frames[0]).contains(&5));
    let mut decoder = Decoder::new().unwrap();
    decoder.decode(&screen.codec_config).unwrap();
    let mut decoded = 0;
    for f in &screen.frames {
        if decoder.decode(f).unwrap().is_some() {
            decoded += 1;
        }
    }
    assert_eq!(decoded, 5);
}

#[test]
fn encode_rejects_bad_input() {
    assert!(matches!(encode(&[], 10), Err(ScreensError::NoFrames)));
    let img = solid(64, 64, [1, 2, 3]);
    assert!(matches!(
        encode(std::slice::from_ref(&img), 0),
        Err(ScreensError::BadFps)
    ));
    assert!(matches!(
        encode(&[solid(63, 64, [0; 3])], 10),
        Err(ScreensError::OddSize { .. })
    ));
    assert!(matches!(
        encode(&[img, solid(32, 32, [0; 3])], 10),
        Err(ScreensError::MixedSizes)
    ));
}

#[test]
fn container_written_by_tool_loads_in_agent() {
    let images = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    save_png(
        &solid(160, 90, [0, 0, 200]),
        &images.path().join("waiting.png"),
    );
    for i in 0..3 {
        save_png(
            &solid(160, 90, [i * 50, 0, 0]),
            &images.path().join(format!("paused-night-{i:03}.png")),
        );
    }
    std::fs::write(images.path().join("notes.txt"), b"ignored").unwrap();
    let written = convert_dir(images.path(), out.path(), 8).unwrap();
    assert_eq!(written.len(), SIZES.len() * 2);

    let set = screens::load_dir(out.path());
    assert_eq!(set.len(), SIZES.len() * 2);
    for (w, h) in SIZES {
        let waiting = set.get(ScreenKind::Waiting, w, h, false).unwrap();
        assert_eq!((waiting.fps, waiting.frames.len()), (8, 1));
        let paused = set.get(ScreenKind::Paused, w, h, true).unwrap();
        assert_eq!(paused.frames.len(), 3);
        assert!(set.get(ScreenKind::Paused, w, h, false).is_none());
        assert!(set.get(ScreenKind::Error, w, h, false).is_none());
    }
    let name = screens::file_name(ScreenKind::Waiting, 800, 480, false);
    assert!(out.path().join(name).exists());
}

#[test]
fn convert_dir_rejects_gaps_and_ambiguity() {
    let images = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let img = solid(16, 16, [9, 9, 9]);
    save_png(&img, &images.path().join("error-000.png"));
    save_png(&img, &images.path().join("error-002.png"));
    let err = convert_dir(images.path(), out.path(), 10).unwrap_err();
    assert!(matches!(err, ScreensError::SequenceGap { .. }), "{err}");

    std::fs::remove_file(images.path().join("error-002.png")).unwrap();
    save_png(&img, &images.path().join("error.png"));
    let err = convert_dir(images.path(), out.path(), 10).unwrap_err();
    assert!(matches!(err, ScreensError::Ambiguous { .. }), "{err}");

    std::fs::write(images.path().join("error.png"), b"junk").unwrap();
    std::fs::remove_file(images.path().join("error-000.png")).unwrap();
    assert!(convert_dir(images.path(), out.path(), 10).is_err());
}

#[test]
fn too_many_frames_is_refused_before_decoding() {
    let images = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    for i in 0..=cardroid_screens::MAX_FRAMES {
        // Not PNGs at all: decoding any of them would give a PNG error instead.
        std::fs::write(images.path().join(format!("waiting-{i:03}.png")), b"junk").unwrap();
    }
    let err = convert_dir(images.path(), out.path(), 10).unwrap_err();
    assert!(matches!(err, ScreensError::TooManyFrames(_)), "{err}");
}

#[test]
fn oversized_picture_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("huge.png");
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend_from_slice(&13u32.to_be_bytes());
    bytes.extend_from_slice(b"IHDR");
    bytes.extend_from_slice(&8193u32.to_be_bytes());
    bytes.extend_from_slice(&1u32.to_be_bytes());
    bytes.extend_from_slice(&[8, 6, 0, 0, 0]);
    std::fs::write(&path, bytes).unwrap();
    let err = load_png(&path).unwrap_err();
    assert!(
        matches!(err, ScreensError::TooLarge { width: 8193, .. }),
        "{err}"
    );
}

#[test]
fn home_tiles_are_drawn_where_the_agent_hit_tests() {
    use cardroid_keyagent::home::{TILES, tile_at};
    let (w, h) = (1280u32, 720u32);
    let img =
        cardroid_screens::default_image(cardroid_keyagent::screens::ScreenKind::Home, w, h, true);
    let px = |x: u32, y: u32| {
        let i = ((y * w + x) * 4) as usize;
        [img.rgba[i], img.rgba[i + 1], img.rgba[i + 2]]
    };
    for (tile, area) in TILES {
        // Just inside the tile's top-left corner (past its rounding and border): the panel's
        // colour, not the background's; and the agent maps that point to the same tile.
        let (x, y) = (
            (area.left * w as f32) as u32 + 16,
            (area.top * h as f32) as u32 + 16,
        );
        let palette = cardroid_brand::active_palette();
        let fill = match tile {
            cardroid_keyagent::home::Tile::AndroidAuto => palette.get("ink").unwrap(),
            cardroid_keyagent::home::Tile::PhoneApps => palette.get("paper").unwrap(),
        };
        assert_eq!(px(x, y), fill, "{tile:?} drawn at its area");
        assert_eq!(tile_at(x, y, w, h), Some(tile));
    }
    // Between the tiles: background, and no tile.
    assert_eq!(tile_at(w / 2, h * 6 / 10, w, h), None);
    assert_eq!(
        px(w / 2, h * 6 / 10),
        cardroid_brand::rgb("color.dark.field"),
        "the field"
    );
}

/// Whether a pixel is the brand's strong accent.
fn accent(c: [u8; 3]) -> bool {
    c == cardroid_brand::rgb("color.dark.shape1")
}

#[test]
fn only_the_car_droid_tile_carries_the_brands_shapes() {
    use cardroid_keyagent::home::{TILES, Tile};
    let (w, h) = (1280u32, 720u32);
    for night in [false, true] {
        let img = cardroid_screens::default_image(ScreenKind::Home, w, h, night);
        for (tile, area) in TILES {
            let (x0, y0) = ((area.left * w as f32) as u32, (area.top * h as f32) as u32);
            let (x1, y1) = (
                (area.right * w as f32) as u32,
                (area.bottom * h as f32) as u32,
            );
            let mut found = false;
            for y in y0..y1 {
                for x in x0..x1 {
                    let p = pixel(&img, x, y);
                    found |= accent([p[0], p[1], p[2]]);
                }
            }
            assert_eq!(found, tile == Tile::PhoneApps, "{tile:?} night={night}");
        }
    }
}
