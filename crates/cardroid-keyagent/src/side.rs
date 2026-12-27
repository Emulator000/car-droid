//! Side channel between the key agent and the phone companion app.
//!
//! The companion streams H.264 video and PCM audio of the phone's apps to the key; the key
//! sends back the car's touches and keys, status and control messages. This module holds only
//! the protocol: message types, framing, an incremental decoder and the HMAC-SHA256
//! challenge-response used to authenticate the companion with a pairing token.
//!
//! Frame: `[len u32 BE][type u8][payload]`, where `len` counts the type byte and the payload.
//! Integers are big-endian, booleans are one byte (0 or 1), strings are `u16` length-prefixed
//! UTF-8, byte blobs (video, PCM) are `u32` length-prefixed.
//!
//! Keep-alive (part of version 1): once it has sent `Auth`, the companion sends at least one
//! message every [`KEEPALIVE_EVERY`] (2 s). Its video counts; when it has nothing else to
//! send (waiting for `Welcome`, which the key sends only once the car's video is known, or
//! not mirroring) it sends `Ping`, which the key answers with `Pong`. The key drops an
//! authenticated companion it has received nothing from for [`SILENCE_LIMIT`] (5 s), because
//! a Wi-Fi drop rarely closes the connection: in Mirror the car then returns to the phone's
//! Android Auto.

use std::time::Duration;

use crate::mode::Mode;
use hmac::{Hmac, Mac};
use sha2::Sha256;

/// Version of the side-channel protocol sent in `Hello`.
pub const SIDE_VERSION: u16 = 1;
/// Largest accepted frame (type byte plus payload).
pub const MAX_SIDE_FRAME: usize = 4 * 1024 * 1024;
/// Longest gap allowed between two messages from an authenticated companion.
pub const KEEPALIVE_EVERY: Duration = Duration::from_secs(2);
/// The key drops an authenticated companion it has received nothing from for this long.
pub const SILENCE_LIMIT: Duration = Duration::from_secs(5);

/// Video and audio format the key asks the companion to produce.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamOffer {
    pub width: u32,
    pub height: u32,
    pub fps: u8,
    pub density: u32,
    pub profile_idc: u8,
    pub level_idc: u8,
    pub max_bitrate_kbps: u32,
    pub audio_sample_rate: u32,
    pub audio_channels: u8,
}

/// One touch point, in the pixels of the video the car shows (the offer's `width` and
/// `height`), whatever the size of the car's touchscreen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pointer {
    pub id: u32,
    pub x: u32,
    pub y: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchKind {
    Down,
    Up,
    Move,
    PointerDown,
    PointerUp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlCode {
    StartMirror,
    StopMirror,
    RequestKeyframe,
    /// Companion → key: keep Android Auto drawing in the background during the mirror (the phone
    /// keeps its video focus, its video goes nowhere), for its map in the companion's launcher.
    KeepAndroidAuto,
    /// Companion → key: stop that.
    ReleaseAndroidAuto,
    /// Companion → key: send the key's log (its black box first, then the lines as they
    /// come) in [`SideMsg::KeyLog`], for the companion's debug page. An older key skips it.
    KeyLogOn,
    /// Companion → key: stop that.
    KeyLogOff,
}

/// A side-channel message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SideMsg {
    Hello {
        version: u16,
        client: String,
    },
    Challenge {
        nonce: [u8; 16],
    },
    Auth {
        mac: [u8; 32],
    },
    Welcome {
        offer: StreamOffer,
    },
    Reject {
        reason: String,
    },
    /// `timestamp_us` is the phone's boot-time clock in microseconds (Android's
    /// `elapsedRealtime`), the clock Android Auto stamps its sound with: the agent holds
    /// frames to that sound ([`crate::sync`]).
    Video {
        timestamp_us: u64,
        keyframe: bool,
        codec_config: bool,
        data: Vec<u8>,
    },
    Audio {
        pcm: Vec<u8>,
    },
    /// Key → companion: the car's touches during the mirror. Companion → key: a touch on Android
    /// Auto's map in the companion's launcher, already on the spot of Android Auto's picture, for
    /// Android Auto drawing behind the mirror (`KeepAndroidAuto`); the key hands it to Android Auto
    /// as the car's. An older key ignores it.
    Touch {
        timestamp_us: u64,
        kind: TouchKind,
        action_index: u8,
        pointers: Vec<Pointer>,
    },
    Key {
        keycode: u32,
        down: bool,
        longpress: bool,
    },
    Status {
        mode: Mode,
        mirror_allowed: bool,
        driving: bool,
        night: bool,
    },
    Control(ControlCode),
    /// Companion → key: the part of Android Auto's picture the companion's launcher shows (its
    /// map in a window), in the video's pixels; the whole picture when it shows all of it, or
    /// none. While Android Auto draws behind the mirror the key tells it the rest is covered
    /// (content insets), so the map keeps its cards and buttons where they can be seen.
    AndroidAutoView {
        left: u16,
        top: u16,
        right: u16,
        bottom: u16,
    },
    Speed {
        mm_per_s: u32,
    },
    Ping(u64),
    Pong(u64),
    Bye,
    /// A companion without a token, instead of `Auth`: asks a key with `auto_pair` on for its
    /// token. Only on the key's own Wi-Fi, whose password the key gives only to the phone it
    /// paired with over Bluetooth.
    PairRequest,
    /// The key's answer to `PairRequest`: its pairing token. The companion stores it and
    /// answers the same challenge with `Auth`.
    Paired {
        token: Vec<u8>,
    },
    /// Key → companion, after `KeyLogOn`: lines of the key's log, each ending in a newline.
    KeyLog {
        text: String,
    },
    /// Companion → key, once authenticated: which part of the video does the car show? A key
    /// that knows answers with `VideoArea` (after `Welcome`); an older one skips the question.
    AreaRequest,
    /// Key → companion, only to one that sent `AreaRequest`: the part of the offer's video the
    /// car shows, in its pixels (the car's margins left out; the whole video without margins).
    /// The car's touches land in it.
    VideoArea {
        left: u16,
        top: u16,
        right: u16,
        bottom: u16,
    },
}

/// Why a frame could not be decoded.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SideError {
    #[error("frame of {0} bytes exceeds the limit")]
    TooLarge(usize),
    #[error("unknown message type {0:#04x}")]
    UnknownType(u8),
    #[error("malformed message: {0}")]
    Malformed(&'static str),
}

const T_HELLO: u8 = 1;
const T_CHALLENGE: u8 = 2;
const T_AUTH: u8 = 3;
const T_WELCOME: u8 = 4;
const T_REJECT: u8 = 5;
const T_VIDEO: u8 = 6;
const T_AUDIO: u8 = 7;
const T_TOUCH: u8 = 8;
const T_KEY: u8 = 9;
const T_STATUS: u8 = 10;
const T_CONTROL: u8 = 11;
const T_SPEED: u8 = 12;
const T_PING: u8 = 13;
const T_PONG: u8 = 14;
const T_BYE: u8 = 15;
const T_PAIR_REQUEST: u8 = 16;
const T_PAIRED: u8 = 17;
const T_ANDROID_AUTO_VIEW: u8 = 18;
const T_KEY_LOG: u8 = 19;
const T_AREA_REQUEST: u8 = 20;
const T_VIDEO_AREA: u8 = 21;

const POINTER_LEN: usize = 12;

fn put_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_be_bytes());
}
fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_be_bytes());
}
fn put_u64(out: &mut Vec<u8>, v: u64) {
    out.extend_from_slice(&v.to_be_bytes());
}
fn put_bool(out: &mut Vec<u8>, v: bool) {
    out.push(u8::from(v));
}
fn put_str(out: &mut Vec<u8>, s: &str) {
    // Strings longer than u16::MAX are truncated at a char boundary.
    let mut end = s.len().min(u16::MAX as usize);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    put_u16(out, end as u16);
    out.extend_from_slice(&s.as_bytes()[..end]);
}
fn put_blob(out: &mut Vec<u8>, b: &[u8]) {
    put_u32(out, b.len() as u32);
    out.extend_from_slice(b);
}

fn mode_byte(m: Mode) -> u8 {
    match m {
        Mode::Normal => 0,
        Mode::Mirror => 1,
        Mode::PausedDriving => 2,
    }
}
fn touch_byte(k: TouchKind) -> u8 {
    match k {
        TouchKind::Down => 0,
        TouchKind::Up => 1,
        TouchKind::Move => 2,
        TouchKind::PointerDown => 3,
        TouchKind::PointerUp => 4,
    }
}
fn control_byte(c: ControlCode) -> u8 {
    match c {
        ControlCode::StartMirror => 0,
        ControlCode::StopMirror => 1,
        ControlCode::RequestKeyframe => 2,
        ControlCode::KeepAndroidAuto => 3,
        ControlCode::ReleaseAndroidAuto => 4,
        ControlCode::KeyLogOn => 5,
        ControlCode::KeyLogOff => 6,
    }
}

/// Appends the framed encoding of `msg` to `out`.
pub fn encode(msg: &SideMsg, out: &mut Vec<u8>) {
    let start = out.len();
    out.extend_from_slice(&[0; 4]);
    match msg {
        SideMsg::Hello { version, client } => {
            out.push(T_HELLO);
            put_u16(out, *version);
            put_str(out, client);
        }
        SideMsg::Challenge { nonce } => {
            out.push(T_CHALLENGE);
            out.extend_from_slice(nonce);
        }
        SideMsg::Auth { mac } => {
            out.push(T_AUTH);
            out.extend_from_slice(mac);
        }
        SideMsg::Welcome { offer } => {
            out.push(T_WELCOME);
            put_u32(out, offer.width);
            put_u32(out, offer.height);
            out.push(offer.fps);
            put_u32(out, offer.density);
            out.push(offer.profile_idc);
            out.push(offer.level_idc);
            put_u32(out, offer.max_bitrate_kbps);
            put_u32(out, offer.audio_sample_rate);
            out.push(offer.audio_channels);
        }
        SideMsg::Reject { reason } => {
            out.push(T_REJECT);
            put_str(out, reason);
        }
        SideMsg::Video {
            timestamp_us,
            keyframe,
            codec_config,
            data,
        } => {
            out.push(T_VIDEO);
            put_u64(out, *timestamp_us);
            put_bool(out, *keyframe);
            put_bool(out, *codec_config);
            put_blob(out, data);
        }
        SideMsg::Audio { pcm } => {
            out.push(T_AUDIO);
            put_blob(out, pcm);
        }
        SideMsg::Touch {
            timestamp_us,
            kind,
            action_index,
            pointers,
        } => {
            out.push(T_TOUCH);
            put_u64(out, *timestamp_us);
            out.push(touch_byte(*kind));
            out.push(*action_index);
            put_u16(out, pointers.len().min(u16::MAX as usize) as u16);
            for p in pointers.iter().take(u16::MAX as usize) {
                put_u32(out, p.id);
                put_u32(out, p.x);
                put_u32(out, p.y);
            }
        }
        SideMsg::Key {
            keycode,
            down,
            longpress,
        } => {
            out.push(T_KEY);
            put_u32(out, *keycode);
            put_bool(out, *down);
            put_bool(out, *longpress);
        }
        SideMsg::Status {
            mode,
            mirror_allowed,
            driving,
            night,
        } => {
            out.push(T_STATUS);
            out.push(mode_byte(*mode));
            put_bool(out, *mirror_allowed);
            put_bool(out, *driving);
            put_bool(out, *night);
        }
        SideMsg::Control(c) => {
            out.push(T_CONTROL);
            out.push(control_byte(*c));
        }
        SideMsg::AndroidAutoView {
            left,
            top,
            right,
            bottom,
        } => {
            out.push(T_ANDROID_AUTO_VIEW);
            for v in [left, top, right, bottom] {
                put_u16(out, *v);
            }
        }
        SideMsg::Speed { mm_per_s } => {
            out.push(T_SPEED);
            put_u32(out, *mm_per_s);
        }
        SideMsg::AreaRequest => out.push(T_AREA_REQUEST),
        SideMsg::VideoArea {
            left,
            top,
            right,
            bottom,
        } => {
            out.push(T_VIDEO_AREA);
            for v in [left, top, right, bottom] {
                put_u16(out, *v);
            }
        }
        SideMsg::KeyLog { text } => {
            out.push(T_KEY_LOG);
            put_str(out, text);
        }
        SideMsg::Ping(v) => {
            out.push(T_PING);
            put_u64(out, *v);
        }
        SideMsg::Pong(v) => {
            out.push(T_PONG);
            put_u64(out, *v);
        }
        SideMsg::Bye => out.push(T_BYE),
        SideMsg::PairRequest => out.push(T_PAIR_REQUEST),
        SideMsg::Paired { token } => {
            out.push(T_PAIRED);
            put_blob(out, token);
        }
    }
    let len = (out.len() - start - 4) as u32;
    out[start..start + 4].copy_from_slice(&len.to_be_bytes());
}

/// Bounds-checked reader over one frame's payload.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], SideError> {
        if self.0.len() < n {
            return Err(SideError::Malformed("truncated payload"));
        }
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(head)
    }
    fn u8(&mut self) -> Result<u8, SideError> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, SideError> {
        Ok(u16::from_be_bytes(
            self.take(2)?.try_into().unwrap_or_default(),
        ))
    }
    fn u32(&mut self) -> Result<u32, SideError> {
        Ok(u32::from_be_bytes(
            self.take(4)?.try_into().unwrap_or_default(),
        ))
    }
    fn u64(&mut self) -> Result<u64, SideError> {
        Ok(u64::from_be_bytes(
            self.take(8)?.try_into().unwrap_or_default(),
        ))
    }
    fn bool(&mut self) -> Result<bool, SideError> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(SideError::Malformed("boolean is not 0 or 1")),
        }
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N], SideError> {
        let mut a = [0; N];
        a.copy_from_slice(self.take(N)?);
        Ok(a)
    }
    fn string(&mut self) -> Result<String, SideError> {
        let n = self.u16()? as usize;
        String::from_utf8(self.take(n)?.to_vec()).map_err(|_| SideError::Malformed("invalid UTF-8"))
    }
    fn blob(&mut self) -> Result<Vec<u8>, SideError> {
        let n = self.u32()? as usize;
        // `take` checks against the bytes actually present before anything is allocated.
        Ok(self.take(n)?.to_vec())
    }
}

fn decode_frame(ty: u8, payload: &[u8]) -> Result<SideMsg, SideError> {
    let mut r = Reader(payload);
    let msg = match ty {
        T_HELLO => SideMsg::Hello {
            version: r.u16()?,
            client: r.string()?,
        },
        T_CHALLENGE => SideMsg::Challenge { nonce: r.array()? },
        T_AUTH => SideMsg::Auth { mac: r.array()? },
        T_WELCOME => SideMsg::Welcome {
            offer: StreamOffer {
                width: r.u32()?,
                height: r.u32()?,
                fps: r.u8()?,
                density: r.u32()?,
                profile_idc: r.u8()?,
                level_idc: r.u8()?,
                max_bitrate_kbps: r.u32()?,
                audio_sample_rate: r.u32()?,
                audio_channels: r.u8()?,
            },
        },
        T_REJECT => SideMsg::Reject {
            reason: r.string()?,
        },
        T_VIDEO => SideMsg::Video {
            timestamp_us: r.u64()?,
            keyframe: r.bool()?,
            codec_config: r.bool()?,
            data: r.blob()?,
        },
        T_AUDIO => SideMsg::Audio { pcm: r.blob()? },
        T_TOUCH => {
            let timestamp_us = r.u64()?;
            let kind = match r.u8()? {
                0 => TouchKind::Down,
                1 => TouchKind::Up,
                2 => TouchKind::Move,
                3 => TouchKind::PointerDown,
                4 => TouchKind::PointerUp,
                _ => return Err(SideError::Malformed("unknown touch kind")),
            };
            let action_index = r.u8()?;
            let count = r.u16()? as usize;
            if r.0.len() < count * POINTER_LEN {
                return Err(SideError::Malformed("pointer count exceeds payload"));
            }
            let mut pointers = Vec::with_capacity(count);
            for _ in 0..count {
                pointers.push(Pointer {
                    id: r.u32()?,
                    x: r.u32()?,
                    y: r.u32()?,
                });
            }
            SideMsg::Touch {
                timestamp_us,
                kind,
                action_index,
                pointers,
            }
        }
        T_KEY => SideMsg::Key {
            keycode: r.u32()?,
            down: r.bool()?,
            longpress: r.bool()?,
        },
        T_STATUS => SideMsg::Status {
            mode: match r.u8()? {
                0 => Mode::Normal,
                1 => Mode::Mirror,
                2 => Mode::PausedDriving,
                _ => return Err(SideError::Malformed("unknown mode")),
            },
            mirror_allowed: r.bool()?,
            driving: r.bool()?,
            night: r.bool()?,
        },
        T_CONTROL => SideMsg::Control(match r.u8()? {
            0 => ControlCode::StartMirror,
            1 => ControlCode::StopMirror,
            2 => ControlCode::RequestKeyframe,
            3 => ControlCode::KeepAndroidAuto,
            4 => ControlCode::ReleaseAndroidAuto,
            5 => ControlCode::KeyLogOn,
            6 => ControlCode::KeyLogOff,
            _ => return Err(SideError::Malformed("unknown control code")),
        }),
        T_SPEED => SideMsg::Speed { mm_per_s: r.u32()? },
        T_PING => SideMsg::Ping(r.u64()?),
        T_PONG => SideMsg::Pong(r.u64()?),
        T_BYE => SideMsg::Bye,
        T_PAIR_REQUEST => SideMsg::PairRequest,
        T_PAIRED => SideMsg::Paired { token: r.blob()? },
        T_ANDROID_AUTO_VIEW => SideMsg::AndroidAutoView {
            left: r.u16()?,
            top: r.u16()?,
            right: r.u16()?,
            bottom: r.u16()?,
        },
        T_KEY_LOG => SideMsg::KeyLog { text: r.string()? },
        T_AREA_REQUEST => SideMsg::AreaRequest,
        T_VIDEO_AREA => SideMsg::VideoArea {
            left: r.u16()?,
            top: r.u16()?,
            right: r.u16()?,
            bottom: r.u16()?,
        },
        other => return Err(SideError::UnknownType(other)),
    };
    if !r.0.is_empty() {
        return Err(SideError::Malformed("trailing bytes"));
    }
    Ok(msg)
}

/// Incremental frame decoder: feed bytes with `push`, drain messages with `next`.
///
/// After `TooLarge` the stream cannot be resynchronised and the connection should be dropped.
/// After `UnknownType` or `Malformed` the offending frame has been consumed.
#[derive(Debug, Default)]
pub struct SideDecoder {
    buf: Vec<u8>,
}

impl SideDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Result<Option<SideMsg>, SideError> {
        let Some(header) = self.buf.first_chunk::<4>() else {
            return Ok(None);
        };
        let len = u32::from_be_bytes(*header) as usize;
        if len > MAX_SIDE_FRAME {
            return Err(SideError::TooLarge(len));
        }
        if self.buf.len() < 4 + len {
            return Ok(None);
        }
        let result = match self.buf[4..4 + len].split_first() {
            Some((ty, payload)) => decode_frame(*ty, payload),
            None => Err(SideError::Malformed("empty frame")),
        };
        self.buf.drain(..4 + len);
        result.map(Some)
    }
}

type HmacSha256 = Hmac<Sha256>;

fn mac_state(token: &[u8], nonce: &[u8; 16]) -> HmacSha256 {
    // HMAC accepts keys of any length, so this cannot fail.
    let mut mac = HmacSha256::new_from_slice(token).unwrap_or_else(|_| unreachable!());
    mac.update(nonce);
    mac
}

/// HMAC-SHA256 of `nonce` keyed with the pairing token.
pub fn auth_mac(token: &[u8], nonce: &[u8; 16]) -> [u8; 32] {
    mac_state(token, nonce).finalize().into_bytes().into()
}

/// Checks `mac` against the expected one in constant time.
pub fn verify_mac(token: &[u8], nonce: &[u8; 16], mac: &[u8; 32]) -> bool {
    mac_state(token, nonce).verify_slice(mac).is_ok()
}

/// A fresh random challenge nonce, or `None` if the OS random source fails.
///
/// There is no fallback value: a predictable nonce would make the challenge replayable, so the
/// caller must close the connection on `None`.
pub fn new_nonce() -> Option<[u8; 16]> {
    let mut n = [0; 16];
    if getrandom::fill(&mut n).is_err() {
        tracing::error!("OS random source unavailable for the side-channel nonce");
        return None;
    }
    Some(n)
}
