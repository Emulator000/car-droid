//! What the head unit tells the app, and what the app asks of it.

use cardroid_protocol::message::Message;

use crate::channels::{AudioStream, ChannelKind};

/// One result of feeding the head unit a message or a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output {
    /// A message to send to the phone.
    Send(Message),
    /// Something the app may want to show or act on.
    Event(HuEvent),
}

/// Events for the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HuEvent {
    /// The phone introduced itself in service discovery.
    PhoneInfo {
        /// Device name.
        device_name: String,
        /// Label text.
        label: String,
    },
    /// The phone opened a channel.
    ChannelOpened {
        /// Channel id.
        channel: u8,
        /// What the channel carries.
        kind: ChannelKind,
    },
    /// Video started; a new stream (decoders should reset).
    VideoStarted {
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
        /// Frames per second.
        fps: u8,
    },
    /// One H.264 access unit or codec configuration (Annex B).
    VideoFrame {
        /// Presentation timestamp in microseconds, absent for codec configuration.
        timestamp_us: Option<u64>,
        /// Encoded data.
        data: Vec<u8>,
        /// True for SPS/PPS codec configuration.
        codec_config: bool,
    },
    /// Video stopped.
    VideoStopped,
    /// An audio stream started.
    AudioStarted {
        /// Which stream.
        stream: AudioStream,
        /// Sample rate in Hz.
        sample_rate: u32,
        /// Channel count.
        channels: u8,
    },
    /// PCM samples (S16LE) for an audio stream.
    AudioData {
        /// Which stream.
        stream: AudioStream,
        /// Interleaved S16LE samples.
        pcm: Vec<u8>,
    },
    /// An audio stream stopped.
    AudioStopped {
        /// Which stream.
        stream: AudioStream,
    },
    /// The phone wants microphone audio.
    MicOpened,
    /// The phone no longer wants microphone audio.
    MicClosed,
    /// The assistant started or stopped listening.
    VoiceSession {
        /// True while a voice session runs.
        active: bool,
    },
    /// A status message (navigation, media playback) that is only logged.
    Status {
        /// Channel id.
        channel: u8,
        /// Message id.
        id: u16,
        /// Body length in bytes.
        len: usize,
    },
    /// A message the head unit does not handle.
    Unhandled {
        /// Channel id.
        channel: u8,
        /// Message id.
        id: u16,
    },
    /// A message that could not be decoded or is not valid now.
    Error {
        /// Channel id.
        channel: u8,
        /// Message id.
        id: u16,
        /// What went wrong.
        reason: String,
    },
    /// The session is over (bye-bye exchanged).
    SessionEnded {
        /// Why.
        reason: String,
    },
}

/// Touch phases.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchAction {
    /// Finger down.
    Down,
    /// Finger moved.
    Move,
    /// Finger up.
    Up,
}

/// Commands from the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HuCommand {
    /// A touch at video coordinates.
    Touch {
        /// Phase.
        action: TouchAction,
        /// X in video pixels.
        x: u32,
        /// Y in video pixels.
        y: u32,
    },
    /// A car key press or release (Android keycode).
    Key {
        /// Android keycode.
        keycode: u32,
        /// Pressed (true) or released (false).
        down: bool,
    },
    /// Parked (false) or driving (true).
    SetDriving(bool),
    /// Day (false) or night (true).
    SetNight(bool),
    /// The car shows a screen of its own, as a reverse camera does (true: an unsolicited native
    /// video focus), or gives the screen back to the phone (false: projected again).
    SetCamera(bool),
    /// Microphone samples, 16 kHz mono S16LE.
    MicPcm(Vec<u8>),
    /// Tells the phone which parts of the screen it must leave alone (`UPDATE_UI_CONFIG_REQUEST`):
    /// [`margins`](Self::UiConfig::margins) it must not draw in at all, content insets it may draw
    /// under but must keep its controls out of; each left, top, right, bottom in video pixels.
    UiConfig {
        /// Margins: left, top, right, bottom.
        margins: [u32; 4],
        /// Content insets (also the stable ones): left, top, right, bottom.
        insets: [u32; 4],
    },
    /// End the session politely (bye-bye).
    Quit,
}
