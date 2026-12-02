//! Message ids and well-known channel ids, taken from the generated schema enums.

use crate::aap::{
    ControlMessageType as C, InputMessageId as I, MediaMessageId as M, SensorMessageId as S,
};

/// The control channel.
pub const CONTROL_CHANNEL: u8 = 0;

/// Control channel (and control-type messages on service channels).
pub const VERSION_REQUEST: u16 = C::MessageVersionRequest as u16;
#[allow(missing_docs)]
pub const VERSION_RESPONSE: u16 = C::MessageVersionResponse as u16;
#[allow(missing_docs)]
pub const ENCAPSULATED_SSL: u16 = C::MessageEncapsulatedSsl as u16;
#[allow(missing_docs)]
pub const AUTH_COMPLETE: u16 = C::MessageAuthComplete as u16;
#[allow(missing_docs)]
pub const SERVICE_DISCOVERY_REQUEST: u16 = C::MessageServiceDiscoveryRequest as u16;
#[allow(missing_docs)]
pub const SERVICE_DISCOVERY_RESPONSE: u16 = C::MessageServiceDiscoveryResponse as u16;
#[allow(missing_docs)]
pub const CHANNEL_OPEN_REQUEST: u16 = C::MessageChannelOpenRequest as u16;
#[allow(missing_docs)]
pub const CHANNEL_OPEN_RESPONSE: u16 = C::MessageChannelOpenResponse as u16;
#[allow(missing_docs)]
pub const PING_REQUEST: u16 = C::MessagePingRequest as u16;
#[allow(missing_docs)]
pub const PING_RESPONSE: u16 = C::MessagePingResponse as u16;
#[allow(missing_docs)]
pub const NAV_FOCUS_REQUEST: u16 = C::MessageNavFocusRequest as u16;
#[allow(missing_docs)]
pub const NAV_FOCUS_NOTIFICATION: u16 = C::MessageNavFocusNotification as u16;
#[allow(missing_docs)]
pub const BYEBYE_REQUEST: u16 = C::MessageByebyeRequest as u16;
#[allow(missing_docs)]
pub const BYEBYE_RESPONSE: u16 = C::MessageByebyeResponse as u16;
#[allow(missing_docs)]
pub const VOICE_SESSION_NOTIFICATION: u16 = C::MessageVoiceSessionNotification as u16;
#[allow(missing_docs)]
pub const AUDIO_FOCUS_REQUEST: u16 = C::MessageAudioFocusRequest as u16;
#[allow(missing_docs)]
pub const AUDIO_FOCUS_NOTIFICATION: u16 = C::MessageAudioFocusNotification as u16;

/// Media channels (sinks and the microphone source).
pub const MEDIA_DATA: u16 = M::MediaMessageData as u16;
#[allow(missing_docs)]
pub const MEDIA_CODEC_CONFIG: u16 = M::MediaMessageCodecConfig as u16;
#[allow(missing_docs)]
pub const MEDIA_SETUP: u16 = M::MediaMessageSetup as u16;
#[allow(missing_docs)]
pub const MEDIA_START: u16 = M::MediaMessageStart as u16;
#[allow(missing_docs)]
pub const MEDIA_STOP: u16 = M::MediaMessageStop as u16;
#[allow(missing_docs)]
pub const MEDIA_CONFIG: u16 = M::MediaMessageConfig as u16;
#[allow(missing_docs)]
pub const MEDIA_ACK: u16 = M::MediaMessageAck as u16;
#[allow(missing_docs)]
pub const MIC_REQUEST: u16 = M::MediaMessageMicrophoneRequest as u16;
#[allow(missing_docs)]
pub const MIC_RESPONSE: u16 = M::MediaMessageMicrophoneResponse as u16;
#[allow(missing_docs)]
pub const VIDEO_FOCUS_REQUEST: u16 = M::MediaMessageVideoFocusRequest as u16;
#[allow(missing_docs)]
pub const VIDEO_FOCUS_NOTIFICATION: u16 = M::MediaMessageVideoFocusNotification as u16;
#[allow(missing_docs)]
pub const UPDATE_UI_CONFIG_REQUEST: u16 = M::MediaMessageUpdateUiConfigRequest as u16;
#[allow(missing_docs)]
pub const UPDATE_UI_CONFIG_REPLY: u16 = M::MediaMessageUpdateUiConfigReply as u16;

/// Sensor channel.
pub const SENSOR_REQUEST: u16 = S::SensorMessageRequest as u16;
#[allow(missing_docs)]
pub const SENSOR_RESPONSE: u16 = S::SensorMessageResponse as u16;
#[allow(missing_docs)]
pub const SENSOR_BATCH: u16 = S::SensorMessageBatch as u16;

/// Input channel.
pub const INPUT_REPORT: u16 = I::InputMessageInputReport as u16;
#[allow(missing_docs)]
pub const KEY_BINDING_REQUEST: u16 = I::InputMessageKeyBindingRequest as u16;
#[allow(missing_docs)]
pub const KEY_BINDING_RESPONSE: u16 = I::InputMessageKeyBindingResponse as u16;
