use std::path::PathBuf;

use cardroid_keyagent::screens::{
    Screen, ScreenError, ScreenKind, ScreenSet, file_name, load_dir, read_container,
    write_container,
};

/// A short real H.264 stream: codec configuration and three access units.
fn clip_screen(width: u32, height: u32, fps: u8) -> Screen {
    let clip = cardroid_fakephone::synthetic_clip(width, height, 3);
    Screen {
        fps,
        codec_config: clip[0].clone(),
        frames: clip[1..].to_vec(),
    }
}

fn tiny(fps: u8) -> Screen {
    Screen {
        fps,
        codec_config: vec![0, 0, 0, 1, 0x67, fps],
        frames: vec![vec![0, 0, 0, 1, 0x65, fps]],
    }
}

fn container(screen: &Screen) -> Vec<u8> {
    let mut out = Vec::new();
    write_container(screen, &mut out);
    out
}

#[test]
fn container_round_trips() {
    let screen = clip_screen(320, 240, 10);
    let bytes = container(&screen);
    assert!(bytes.starts_with(b"CARDSCR1"));
    assert_eq!(read_container(&bytes), Ok(screen.clone()));

    // Appended to existing bytes, the container starts where `out` ended.
    let mut out = vec![1, 2, 3];
    write_container(&screen, &mut out);
    assert_eq!(&out[3..], bytes.as_slice());

    let mut bad = bytes.clone();
    bad[0] = b'X';
    assert_eq!(read_container(&bad), Err(ScreenError::BadMagic));
    for cut in [0, 4, 8, 9, 12, bytes.len() - 1] {
        assert_eq!(
            read_container(&bytes[..cut]),
            Err(if cut < 8 {
                ScreenError::BadMagic
            } else {
                ScreenError::Truncated
            }),
            "cut at {cut}"
        );
    }
    let mut long = bytes.clone();
    long.push(0);
    assert_eq!(read_container(&long), Err(ScreenError::TrailingBytes));

    // Nothing to show is not a screen.
    let zero_fps = Screen { fps: 0, ..tiny(1) };
    assert_eq!(
        read_container(&container(&zero_fps)),
        Err(ScreenError::ZeroFps)
    );
    let no_frames = Screen {
        frames: Vec::new(),
        ..tiny(1)
    };
    assert_eq!(
        read_container(&container(&no_frames)),
        Err(ScreenError::NoFrames)
    );
    let no_config = Screen {
        codec_config: Vec::new(),
        ..tiny(1)
    };
    assert_eq!(
        read_container(&container(&no_config)),
        Err(ScreenError::NoCodecConfig)
    );

    // A stream that does not start with a keyframe cannot be shown from its first frame.
    let no_keyframe = Screen {
        frames: vec![vec![0, 0, 0, 1, 0x41, 1], vec![0, 0, 0, 1, 0x65, 2]],
        ..tiny(1)
    };
    assert_eq!(
        read_container(&container(&no_keyframe)),
        Err(ScreenError::NoKeyframe)
    );

    // A frame count far beyond the data is truncation, not a huge allocation.
    let mut huge = b"CARDSCR1".to_vec();
    huge.push(10);
    huge.extend_from_slice(&1u32.to_be_bytes());
    huge.push(0x67);
    huge.extend_from_slice(&u32::MAX.to_be_bytes());
    assert_eq!(read_container(&huge), Err(ScreenError::Truncated));
}

#[test]
fn night_falls_back_to_day_not_to_other_sizes() {
    let mut set = ScreenSet::new();
    assert!(set.is_empty());
    set.insert(ScreenKind::Waiting, 1280, 720, false, tiny(1));
    set.insert(ScreenKind::Waiting, 1280, 720, true, tiny(2));
    set.insert(ScreenKind::Paused, 1280, 720, false, tiny(3));
    set.insert(ScreenKind::Paused, 800, 480, true, tiny(4));
    assert_eq!(set.len(), 4);

    let fps = |set: &ScreenSet, kind, w, h, night| set.get(kind, w, h, night).map(|s| s.fps);
    use ScreenKind::{Error, Paused, Waiting};
    assert_eq!(fps(&set, Waiting, 1280, 720, false), Some(1));
    assert_eq!(fps(&set, Waiting, 1280, 720, true), Some(2));
    assert_eq!(
        fps(&set, Paused, 1280, 720, true),
        Some(3),
        "night falls back to day"
    );
    assert_eq!(
        fps(&set, Paused, 800, 480, false),
        None,
        "day never uses night"
    );
    assert_eq!(fps(&set, Paused, 800, 480, true), Some(4));
    assert_eq!(
        fps(&set, Waiting, 800, 480, false),
        None,
        "never another size"
    );
    assert_eq!(fps(&set, Waiting, 1920, 1080, true), None);
    assert_eq!(
        fps(&set, Error, 1280, 720, false),
        None,
        "never another kind"
    );

    // A later insert replaces the screen.
    set.insert(Waiting, 1280, 720, false, tiny(9));
    assert_eq!(fps(&set, Waiting, 1280, 720, false), Some(9));
    assert_eq!(set.len(), 4);
}

#[test]
fn load_dir_skips_broken_files() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("screens-load-dir");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    assert_eq!(
        file_name(ScreenKind::Waiting, 1280, 720, false),
        "waiting-1280x720.cardroidscr"
    );
    assert_eq!(
        file_name(ScreenKind::Paused, 800, 480, true),
        "paused-800x480-night.cardroidscr"
    );
    let waiting = clip_screen(1280, 720, 10);
    let paused = tiny(5);
    let write = |name: &str, bytes: &[u8]| std::fs::write(dir.join(name), bytes).unwrap();
    write("waiting-1280x720.cardroidscr", &container(&waiting));
    write("paused-800x480-night.cardroidscr", &container(&paused));
    // Broken content, odd names and other files are skipped.
    write("error-1280x720.cardroidscr", b"not a screen");
    let mut cut = container(&paused);
    cut.truncate(cut.len() - 2);
    write("paused-1280x720.cardroidscr", &cut);
    write("bogus-1280x720.cardroidscr", &container(&paused));
    let no_keyframe = Screen {
        frames: vec![vec![0, 0, 0, 1, 0x41, 1]],
        ..tiny(1)
    };
    write("waiting-800x480.cardroidscr", &container(&no_keyframe));
    write("waiting-1280x720x.cardroidscr", &container(&paused));
    write("waiting-0x720.cardroidscr", &container(&paused));
    write("waiting-1280x720.png", &container(&paused));
    write("README", b"screens");
    std::fs::create_dir_all(dir.join("error-800x480.cardroidscr")).unwrap();

    let set = load_dir(&dir);
    assert_eq!(set.len(), 2);
    assert_eq!(
        set.get(ScreenKind::Waiting, 1280, 720, false),
        Some(&waiting)
    );
    assert_eq!(set.get(ScreenKind::Paused, 800, 480, true), Some(&paused));
    assert_eq!(set.get(ScreenKind::Error, 1280, 720, false), None);
    assert_eq!(set.get(ScreenKind::Paused, 1280, 720, false), None);
    assert_eq!(set.get(ScreenKind::Waiting, 800, 480, false), None);

    // A missing directory is an empty set, not a panic.
    assert!(load_dir(&dir.join("missing")).is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}
