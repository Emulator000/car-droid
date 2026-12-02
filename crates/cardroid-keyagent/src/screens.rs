//! Key screens: short H.264 streams the agent shows on the car when nothing else is
//! (waiting for the phone, mirror paused while driving). They are encoded on the PC, so the
//! key needs no encoder, and kept one per kind, size and day or night. The error screen is
//! reserved: it is rendered, embedded and loaded, but nothing shows it yet.
//!
//! Container (`.cardroidscr`): the magic `CARDSCR1`, the frame rate (`u8`), the codec
//! configuration (`u32` BE length, then the bytes), the frame count (`u32` BE), then every
//! frame (`u32` BE length, then one Annex B access unit). Files are named
//! `<kind>-<w>x<h>[-night].cardroidscr`.

use std::collections::BTreeMap;
use std::path::Path;

use crate::phone::has_idr;

/// First bytes of every screen container.
pub const MAGIC: &[u8; 8] = b"CARDSCR1";
/// File extension of screen containers.
pub const EXTENSION: &str = "cardroidscr";

/// What a screen tells the driver.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ScreenKind {
    /// Waiting for the phone.
    Waiting,
    /// Mirror paused while driving.
    Paused,
    /// Something went wrong. Reserved: nothing shows it yet.
    Error,
    /// The key's home screen: Android Auto or the phone's apps ([`crate::home`]).
    Home,
    /// The home screen with the phone's apps greyed out (no companion, or driving).
    HomeAaOnly,
    /// The mirror started and the companion's picture has not come yet.
    Starting,
}

impl ScreenKind {
    /// The name used in screen file names.
    pub fn name(self) -> &'static str {
        match self {
            ScreenKind::Waiting => "waiting",
            ScreenKind::Paused => "paused",
            ScreenKind::Error => "error",
            ScreenKind::Home => "home",
            ScreenKind::HomeAaOnly => "home-aa-only",
            ScreenKind::Starting => "starting",
        }
    }

    fn from_name(name: &str) -> Option<ScreenKind> {
        [
            ScreenKind::Waiting,
            ScreenKind::Paused,
            ScreenKind::Error,
            ScreenKind::Home,
            ScreenKind::HomeAaOnly,
            ScreenKind::Starting,
        ]
        .into_iter()
        .find(|k| k.name() == name)
    }
}

/// One screen: a still (one frame, repeated) or an animation (looped at `fps`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    pub fps: u8,
    /// SPS and PPS, Annex B.
    pub codec_config: Vec<u8>,
    /// Access units, Annex B; the first one is a keyframe ([`read_container`] checks it).
    pub frames: Vec<Vec<u8>>,
}

/// The screens the agent can show, by kind, size and day or night.
#[derive(Debug, Clone, Default)]
pub struct ScreenSet {
    screens: BTreeMap<(ScreenKind, u32, u32, bool), Screen>,
}

impl ScreenSet {
    pub fn new() -> ScreenSet {
        ScreenSet::default()
    }

    /// Adds a screen, replacing any with the same kind, size and day or night.
    pub fn insert(
        &mut self,
        kind: ScreenKind,
        width: u32,
        height: u32,
        night: bool,
        screen: Screen,
    ) {
        self.screens.insert((kind, width, height, night), screen);
    }

    /// The screen for this kind and size; a night request falls back to the day screen.
    /// There is never a fallback to another size or kind.
    pub fn get(&self, kind: ScreenKind, width: u32, height: u32, night: bool) -> Option<&Screen> {
        let day = || self.screens.get(&(kind, width, height, false));
        if night {
            self.screens.get(&(kind, width, height, true)).or_else(day)
        } else {
            day()
        }
    }

    pub fn len(&self) -> usize {
        self.screens.len()
    }

    pub fn is_empty(&self) -> bool {
        self.screens.is_empty()
    }
}

/// Why a screen container could not be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ScreenError {
    #[error("not a screen container")]
    BadMagic,
    #[error("the screen container is truncated")]
    Truncated,
    #[error("bytes after the last frame")]
    TrailingBytes,
    #[error("the frame rate is zero")]
    ZeroFps,
    #[error("no codec configuration")]
    NoCodecConfig,
    #[error("no frames")]
    NoFrames,
    #[error("the first frame is not a keyframe (IDR)")]
    NoKeyframe,
}

/// The file name of a screen: `<kind>-<w>x<h>[-night].cardroidscr`.
pub fn file_name(kind: ScreenKind, width: u32, height: u32, night: bool) -> String {
    let night = if night { "-night" } else { "" };
    format!("{}-{width}x{height}{night}.{EXTENSION}", kind.name())
}

fn parse_name(name: &str) -> Option<(ScreenKind, u32, u32, bool)> {
    let stem = name.strip_suffix(EXTENSION)?.strip_suffix('.')?;
    let (stem, night) = match stem.strip_suffix("-night") {
        Some(stem) => (stem, true),
        None => (stem, false),
    };
    let (kind, size) = stem.split_once('-')?;
    let (width, height) = size.split_once('x')?;
    let (width, height) = (width.parse().ok()?, height.parse().ok()?);
    if width == 0 || height == 0 {
        return None;
    }
    Some((ScreenKind::from_name(kind)?, width, height, night))
}

fn put_blob(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
    out.extend_from_slice(bytes);
}

/// Appends the container of `screen` to `out`.
pub fn write_container(screen: &Screen, out: &mut Vec<u8>) {
    out.extend_from_slice(MAGIC);
    out.push(screen.fps);
    put_blob(out, &screen.codec_config);
    out.extend_from_slice(&(screen.frames.len() as u32).to_be_bytes());
    for frame in &screen.frames {
        put_blob(out, frame);
    }
}

/// Bounds-checked reader: every length is checked against the bytes present before
/// anything is allocated.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], ScreenError> {
        if self.0.len() < n {
            return Err(ScreenError::Truncated);
        }
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(head)
    }

    fn u32(&mut self) -> Result<usize, ScreenError> {
        let mut bytes = [0; 4];
        bytes.copy_from_slice(self.take(4)?);
        Ok(u32::from_be_bytes(bytes) as usize)
    }

    fn blob(&mut self) -> Result<Vec<u8>, ScreenError> {
        let n = self.u32()?;
        Ok(self.take(n)?.to_vec())
    }
}

/// Reads a screen container.
///
/// # Errors
/// [`ScreenError`] when the bytes are not a complete container of a showable screen.
pub fn read_container(bytes: &[u8]) -> Result<Screen, ScreenError> {
    let rest = bytes
        .strip_prefix(MAGIC.as_slice())
        .ok_or(ScreenError::BadMagic)?;
    let mut r = Reader(rest);
    let fps = r.take(1)?[0];
    let codec_config = r.blob()?;
    let count = r.u32()?;
    // Each frame takes at least its length prefix, so a huge count runs out of bytes
    // after a few iterations instead of allocating.
    let mut frames = Vec::new();
    for _ in 0..count {
        frames.push(r.blob()?);
    }
    if !r.0.is_empty() {
        return Err(ScreenError::TrailingBytes);
    }
    if fps == 0 {
        return Err(ScreenError::ZeroFps);
    }
    if codec_config.is_empty() {
        return Err(ScreenError::NoCodecConfig);
    }
    if frames.is_empty() {
        return Err(ScreenError::NoFrames);
    }
    // The car can only start decoding at a keyframe, and a screen starts at its first frame.
    if !has_idr(&frames[0]) {
        return Err(ScreenError::NoKeyframe);
    }
    Ok(Screen {
        fps,
        codec_config,
        frames,
    })
}

/// Loads every `<kind>-<w>x<h>[-night].cardroidscr` file of `dir`. Files that cannot be read
/// or decoded are skipped with a warning, other files are ignored.
pub fn load_dir(dir: &Path) -> ScreenSet {
    let mut set = ScreenSet::new();
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => {
            tracing::warn!(dir = %dir.display(), error = %e, "cannot read the screens directory");
            return set;
        }
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|ext| ext != EXTENSION) {
            continue;
        }
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        let Some((kind, width, height, night)) = parse_name(name) else {
            tracing::warn!(file = %path.display(), "skipped a screen file with an unknown name");
            continue;
        };
        let screen = std::fs::read(&path)
            .map_err(|e| e.to_string())
            .and_then(|bytes| read_container(&bytes).map_err(|e| e.to_string()));
        match screen {
            Ok(screen) => set.insert(kind, width, height, night, screen),
            Err(e) => tracing::warn!(file = %path.display(), error = %e, "skipped a screen file"),
        }
    }
    set
}
