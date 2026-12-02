//! Channel layout of the emulated car and the service discovery response built from it.

use cardroid_protocol::aap;
use cardroid_protocol::ids;

use crate::profile::{CarProfile, DriverSide, Resolution};

/// Fixed channel ids. Only channels enabled by the profile are advertised.
pub mod ch {
    /// Sensors (driving status, night mode).
    pub const SENSOR: u8 = 1;
    /// Main video sink.
    pub const VIDEO: u8 = 2;
    /// Touch and keys.
    pub const INPUT: u8 = 3;
    /// Media audio sink (48 kHz stereo).
    pub const AUDIO_MEDIA: u8 = 4;
    /// Guidance audio sink (16 kHz mono).
    pub const AUDIO_GUIDANCE: u8 = 5;
    /// System audio sink (16 kHz mono).
    pub const AUDIO_SYSTEM: u8 = 6;
    /// Microphone source (16 kHz mono).
    pub const MIC: u8 = 7;
    /// Navigation status.
    pub const NAV_STATUS: u8 = 8;
    /// Media playback status.
    pub const MEDIA_STATUS: u8 = 9;
}

/// Audio sink streams.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AudioStream {
    /// Music and other media, 48 kHz stereo.
    Media,
    /// Navigation prompts, 16 kHz mono.
    Guidance,
    /// System sounds and assistant, 16 kHz mono.
    System,
}

impl AudioStream {
    /// Sample rate and channel count of this stream.
    pub fn format(self) -> (u32, u8) {
        match self {
            AudioStream::Media => (48_000, 2),
            AudioStream::Guidance | AudioStream::System => (16_000, 1),
        }
    }
}

/// What a channel carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChannelKind {
    /// Channel 0.
    Control,
    /// Sensor source.
    Sensor,
    /// Video sink.
    Video,
    /// Input source.
    Input,
    /// Audio sink.
    Audio(AudioStream),
    /// Microphone source.
    Mic,
    /// Navigation status.
    NavStatus,
    /// Media playback status.
    MediaStatus,
}

/// The kind of `channel` in this car, or `None` when the car does not offer it.
pub fn kind_of(p: &CarProfile, channel: u8) -> Option<ChannelKind> {
    let kind = match channel {
        0 => ChannelKind::Control,
        ch::SENSOR => ChannelKind::Sensor,
        ch::VIDEO => ChannelKind::Video,
        ch::INPUT => ChannelKind::Input,
        ch::AUDIO_MEDIA if p.audio.media => ChannelKind::Audio(AudioStream::Media),
        ch::AUDIO_GUIDANCE if p.audio.guidance => ChannelKind::Audio(AudioStream::Guidance),
        ch::AUDIO_SYSTEM if p.audio.system => ChannelKind::Audio(AudioStream::System),
        ch::MIC if p.audio.microphone => ChannelKind::Mic,
        ch::NAV_STATUS => ChannelKind::NavStatus,
        ch::MEDIA_STATUS => ChannelKind::MediaStatus,
        _ => return None,
    };
    Some(kind)
}

/// The channel id of an audio stream.
pub fn audio_channel(stream: AudioStream) -> u8 {
    match stream {
        AudioStream::Media => ch::AUDIO_MEDIA,
        AudioStream::Guidance => ch::AUDIO_GUIDANCE,
        AudioStream::System => ch::AUDIO_SYSTEM,
    }
}

fn resolution_type(r: Resolution) -> aap::VideoCodecResolutionType {
    match r {
        Resolution::R800x480 => aap::VideoCodecResolutionType::Video800x480,
        Resolution::R1280x720 => aap::VideoCodecResolutionType::Video1280x720,
        Resolution::R1920x1080 => aap::VideoCodecResolutionType::Video1920x1080,
        Resolution::R2560x1440 => aap::VideoCodecResolutionType::Video2560x1440,
    }
}

fn audio_sink(id: u8, stream: AudioStream) -> aap::Service {
    let (rate, channels) = stream.format();
    let audio_type = match stream {
        AudioStream::Media => aap::AudioStreamType::AudioStreamMedia,
        AudioStream::Guidance => aap::AudioStreamType::AudioStreamGuidance,
        AudioStream::System => aap::AudioStreamType::AudioStreamSystemAudio,
    };
    aap::Service {
        id: i32::from(id),
        media_sink_service: Some(aap::MediaSinkService {
            available_type: Some(aap::MediaCodecType::MediaCodecAudioPcm as i32),
            audio_type: Some(audio_type as i32),
            audio_configs: vec![aap::AudioConfiguration {
                sampling_rate: rate,
                number_of_bits: 16,
                number_of_channels: u32::from(channels),
            }],
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// The service discovery response this car sends.
pub fn service_discovery_response(p: &CarProfile) -> aap::ServiceDiscoveryResponse {
    let (width, height) = p.display.resolution.size();
    let frame_rate = if p.display.fps == 30 {
        aap::VideoFrameRateType::VideoFps30
    } else {
        aap::VideoFrameRateType::VideoFps60
    };
    let mut services = vec![
        aap::Service {
            id: i32::from(ch::SENSOR),
            sensor_source_service: Some(aap::SensorSourceService {
                sensors: [
                    aap::SensorType::SensorDrivingStatusData,
                    aap::SensorType::SensorNightMode,
                ]
                .into_iter()
                .map(|t| aap::sensor_source_service::Sensor {
                    sensor_type: t as i32,
                })
                .collect(),
                ..Default::default()
            }),
            ..Default::default()
        },
        aap::Service {
            id: i32::from(ch::VIDEO),
            media_sink_service: Some(aap::MediaSinkService {
                available_type: Some(aap::MediaCodecType::MediaCodecVideoH264Bp as i32),
                video_configs: p
                    .display
                    .video_resolutions()
                    .map(|r| aap::VideoConfiguration {
                        codec_resolution: Some(resolution_type(r) as i32),
                        frame_rate: Some(frame_rate as i32),
                        width_margin: Some(p.display.width_margin),
                        height_margin: Some(p.display.height_margin),
                        density: Some(p.display.density_for(r)),
                        ..Default::default()
                    })
                    .collect(),
                available_while_in_call: Some(true),
                ..Default::default()
            }),
            ..Default::default()
        },
        aap::Service {
            id: i32::from(ch::INPUT),
            input_source_service: Some(aap::InputSourceService {
                keycodes_supported: p.input.keycodes.iter().map(|&k| k as i32).collect(),
                touchscreen: if p.input.touchscreen {
                    vec![aap::input_source_service::TouchScreen {
                        width: width as i32,
                        height: height as i32,
                        r#type: Some(aap::TouchScreenType::Capacitive as i32),
                        ..Default::default()
                    }]
                } else {
                    Vec::new()
                },
                ..Default::default()
            }),
            ..Default::default()
        },
    ];
    for (enabled, id, stream) in [
        (p.audio.media, ch::AUDIO_MEDIA, AudioStream::Media),
        (p.audio.guidance, ch::AUDIO_GUIDANCE, AudioStream::Guidance),
        (p.audio.system, ch::AUDIO_SYSTEM, AudioStream::System),
    ] {
        if enabled {
            services.push(audio_sink(id, stream));
        }
    }
    if p.audio.microphone {
        services.push(aap::Service {
            id: i32::from(ch::MIC),
            media_source_service: Some(aap::MediaSourceService {
                available_type: Some(aap::MediaCodecType::MediaCodecAudioPcm as i32),
                audio_config: Some(aap::AudioConfiguration {
                    sampling_rate: 16_000,
                    number_of_bits: 16,
                    number_of_channels: 1,
                }),
                ..Default::default()
            }),
            ..Default::default()
        });
    }
    services.push(aap::Service {
        id: i32::from(ch::NAV_STATUS),
        // Both fields are `required` in the schema: report turn-by-turn as enum events,
        // at most every 500 ms.
        navigation_status_service: Some(aap::NavigationStatusService {
            minimum_interval_ms: 500,
            r#type: aap::navigation_status_service::InstrumentClusterType::Enum as i32,
            image_options: None,
        }),
        ..Default::default()
    });
    services.push(aap::Service {
        id: i32::from(ch::MEDIA_STATUS),
        media_playback_service: Some(aap::MediaPlaybackStatusService::default()),
        ..Default::default()
    });

    let id = &p.identity;
    aap::ServiceDiscoveryResponse {
        services,
        driver_position: Some(match p.driver_position {
            DriverSide::Left => aap::DriverPosition::Left,
            DriverSide::Right => aap::DriverPosition::Right,
        } as i32),
        display_name: Some(id.display_name.clone()),
        headunit_info: Some(aap::common::HeadUnitInfo {
            make: Some(id.make.clone()),
            model: Some(id.model.clone()),
            year: Some(id.year.clone()),
            vehicle_id: Some(id.vehicle_id.clone()),
            head_unit_make: Some(id.head_unit_make.clone()),
            head_unit_model: Some(id.head_unit_model.clone()),
            head_unit_software_build: Some(id.sw_build.clone()),
            head_unit_software_version: Some(id.sw_version.clone()),
        }),
        ..Default::default()
    }
}

/// Human-readable name of message `id` on a channel of `kind`, for traces.
pub fn message_name(kind: ChannelKind, id: u16) -> &'static str {
    let common = match id {
        ids::CHANNEL_OPEN_REQUEST => Some("CHANNEL_OPEN_REQUEST"),
        ids::CHANNEL_OPEN_RESPONSE => Some("CHANNEL_OPEN_RESPONSE"),
        _ => None,
    };
    match kind {
        ChannelKind::Control => match id {
            ids::VERSION_REQUEST => "VERSION_REQUEST",
            ids::VERSION_RESPONSE => "VERSION_RESPONSE",
            ids::ENCAPSULATED_SSL => "ENCAPSULATED_SSL",
            ids::AUTH_COMPLETE => "AUTH_COMPLETE",
            ids::SERVICE_DISCOVERY_REQUEST => "SERVICE_DISCOVERY_REQUEST",
            ids::SERVICE_DISCOVERY_RESPONSE => "SERVICE_DISCOVERY_RESPONSE",
            ids::PING_REQUEST => "PING_REQUEST",
            ids::PING_RESPONSE => "PING_RESPONSE",
            ids::NAV_FOCUS_REQUEST => "NAV_FOCUS_REQUEST",
            ids::NAV_FOCUS_NOTIFICATION => "NAV_FOCUS_NOTIFICATION",
            ids::BYEBYE_REQUEST => "BYEBYE_REQUEST",
            ids::BYEBYE_RESPONSE => "BYEBYE_RESPONSE",
            ids::VOICE_SESSION_NOTIFICATION => "VOICE_SESSION_NOTIFICATION",
            ids::AUDIO_FOCUS_REQUEST => "AUDIO_FOCUS_REQUEST",
            ids::AUDIO_FOCUS_NOTIFICATION => "AUDIO_FOCUS_NOTIFICATION",
            _ => "UNKNOWN",
        },
        ChannelKind::Video | ChannelKind::Audio(_) | ChannelKind::Mic => match id {
            ids::MEDIA_DATA => "MEDIA_DATA",
            ids::MEDIA_CODEC_CONFIG => "MEDIA_CODEC_CONFIG",
            ids::MEDIA_SETUP => "MEDIA_SETUP",
            ids::MEDIA_START => "MEDIA_START",
            ids::MEDIA_STOP => "MEDIA_STOP",
            ids::MEDIA_CONFIG => "MEDIA_CONFIG",
            ids::MEDIA_ACK => "MEDIA_ACK",
            ids::MIC_REQUEST => "MIC_REQUEST",
            ids::MIC_RESPONSE => "MIC_RESPONSE",
            ids::VIDEO_FOCUS_REQUEST => "VIDEO_FOCUS_REQUEST",
            ids::VIDEO_FOCUS_NOTIFICATION => "VIDEO_FOCUS_NOTIFICATION",
            _ => common.unwrap_or("UNKNOWN"),
        },
        ChannelKind::Sensor => match id {
            ids::SENSOR_REQUEST => "SENSOR_REQUEST",
            ids::SENSOR_RESPONSE => "SENSOR_RESPONSE",
            ids::SENSOR_BATCH => "SENSOR_BATCH",
            _ => common.unwrap_or("UNKNOWN"),
        },
        ChannelKind::Input => match id {
            ids::INPUT_REPORT => "INPUT_REPORT",
            ids::KEY_BINDING_REQUEST => "KEY_BINDING_REQUEST",
            ids::KEY_BINDING_RESPONSE => "KEY_BINDING_RESPONSE",
            _ => common.unwrap_or("UNKNOWN"),
        },
        ChannelKind::NavStatus => common.unwrap_or("NAV_STATUS"),
        ChannelKind::MediaStatus => common.unwrap_or("MEDIA_STATUS"),
    }
}
