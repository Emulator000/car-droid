//! The default key screens, rendered and encoded at build time (`build.rs`) and embedded.

use cardroid_keyagent::screens::{self, ScreenKind, ScreenSet};

include!(concat!(env!("OUT_DIR"), "/embedded_screens.rs"));

/// The embedded screens, day and night, one per kind and size.
pub fn embedded() -> ScreenSet {
    let mut set = ScreenSet::new();
    for (kind, width, height, night, bytes) in EMBEDDED {
        match screens::read_container(bytes) {
            Ok(screen) => set.insert(*kind, *width, *height, *night, screen),
            Err(e) => tracing::error!(kind = kind.name(), error = %e, "embedded screen is broken"),
        }
    }
    set
}

/// Adds the embedded default to every (kind, size) that has no day screen in `set`, so a
/// custom directory may hold only the screens the user wants to change. A night-only custom
/// screen therefore keeps its night look and gets the default day look; the default night
/// look goes only where the user gave neither (a custom day screen stays theirs at night).
/// Returns how many were added.
pub fn fill_missing(set: &mut ScreenSet) -> usize {
    let defaults = embedded();
    // Decided before anything is added: `get` with night falls back to day, so None means the
    // user gave neither for that kind and size.
    let untouched: Vec<(ScreenKind, u32, u32)> = EMBEDDED
        .iter()
        .map(|(kind, width, height, _, _)| (*kind, *width, *height))
        .filter(|(kind, width, height)| set.get(*kind, *width, *height, true).is_none())
        .collect();
    let mut added = 0;
    for (kind, width, height, night, _) in EMBEDDED {
        let (kind, width, height, night) = (*kind, *width, *height, *night);
        let wanted = if night {
            untouched.contains(&(kind, width, height))
        } else {
            set.get(kind, width, height, false).is_none()
        };
        if wanted && let Some(screen) = defaults.get(kind, width, height, night) {
            set.insert(kind, width, height, night, screen.clone());
            added += 1;
        }
    }
    added
}

#[cfg(test)]
mod tests {
    use super::*;
    use cardroid_keyagent::screens::Screen;

    #[test]
    fn every_kind_and_size_is_embedded() {
        let set = embedded();
        // Six kinds (home and starting screens included), three sizes, day and night.
        assert_eq!(set.len(), 36);
        assert_ne!(
            set.get(ScreenKind::Starting, 800, 480, false),
            set.get(ScreenKind::Error, 800, 480, false),
            "the starting screen is its own"
        );
        for (kind, w, h, night, _) in EMBEDDED {
            let s = set.get(*kind, *w, *h, *night).unwrap();
            assert!(!s.codec_config.is_empty() && !s.frames.is_empty());
        }
        assert_ne!(
            set.get(ScreenKind::Home, 1280, 720, true),
            set.get(ScreenKind::Home, 1280, 720, false),
            "the night home screen is the dark one"
        );
    }

    #[test]
    fn custom_screens_win_and_gaps_are_filled() {
        let mut set = ScreenSet::new();
        let custom = Screen {
            fps: 3,
            codec_config: vec![1],
            frames: vec![vec![2]],
        };
        set.insert(ScreenKind::Paused, 800, 480, false, custom.clone());
        set.insert(ScreenKind::Error, 1280, 720, true, custom.clone());
        // 36 defaults, less the custom day Paused (its night stays the custom day look) and
        // the custom night Error (its day default is added).
        assert_eq!(fill_missing(&mut set), 36 - 3);
        assert_eq!(set.get(ScreenKind::Paused, 800, 480, false), Some(&custom));
        assert_eq!(
            set.get(ScreenKind::Paused, 800, 480, true),
            Some(&custom),
            "a custom day screen stays theirs at night"
        );
        // The night-only custom screen is kept and the day default is added next to it.
        assert_eq!(set.get(ScreenKind::Error, 1280, 720, true), Some(&custom));
        assert_ne!(set.get(ScreenKind::Error, 1280, 720, false), Some(&custom));
        assert!(set.get(ScreenKind::Waiting, 1920, 1080, true).is_some());
    }
}
