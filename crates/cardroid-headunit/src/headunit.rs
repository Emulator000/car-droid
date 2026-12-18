//! The head-unit state machine: messages and commands in, messages and events out.

use cardroid_protocol::aap;
use cardroid_protocol::ids::*;
use cardroid_protocol::message::{Message, MessageError};

use std::collections::{HashMap, HashSet};

use crate::channels::{ChannelKind, kind_of, service_discovery_response};
use crate::events::{HuCommand, HuEvent, Output};
use crate::media::{MediaState, Sink};
use crate::profile::CarProfile;

/// Sans-IO head unit for one session.
#[derive(Debug)]
pub struct HeadUnit {
    pub(crate) profile: CarProfile,
    pub(crate) media: HashMap<u8, MediaState>,
    pub(crate) sensors_requested: HashSet<i32>,
    pub(crate) driving: bool,
    pub(crate) night: bool,
    /// The car shows its own screen (`SetCamera`); video from the phone meanwhile is counted.
    pub(crate) own_screen: bool,
    pub(crate) frames_on_own_screen: u32,
    /// Video data after the phone stopped its stream and before it started it again.
    pub(crate) frames_on_stopped_stream: u32,
    pub(crate) mic_open: bool,
    pub(crate) mic_session: i32,
}

pub(crate) fn send(m: Message) -> Output {
    Output::Send(m)
}

pub(crate) fn event(e: HuEvent) -> Output {
    Output::Event(e)
}

/// Microseconds since the UNIX epoch.
pub(crate) fn now_us() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_micros() as u64)
        .unwrap_or(0)
}

pub(crate) fn decode_error(msg: &Message, e: MessageError) -> Output {
    event(HuEvent::Error {
        channel: msg.channel,
        id: msg.id,
        reason: e.to_string(),
    })
}

impl HeadUnit {
    /// A head unit behaving like the car described by `profile`.
    pub fn new(profile: CarProfile) -> HeadUnit {
        HeadUnit {
            profile,
            media: HashMap::new(),
            sensors_requested: HashSet::new(),
            driving: false,
            night: false,
            own_screen: false,
            frames_on_own_screen: 0,
            frames_on_stopped_stream: 0,
            mic_open: false,
            mic_session: 0,
        }
    }

    /// The car profile.
    pub fn profile(&self) -> &CarProfile {
        &self.profile
    }

    /// Handles one plaintext message from the phone.
    pub fn on_message(&mut self, msg: Message) -> Vec<Output> {
        let Some(kind) = kind_of(&self.profile, msg.channel) else {
            return self.unknown_channel(&msg);
        };
        if msg.channel != 0 && msg.id == CHANNEL_OPEN_REQUEST {
            return self.channel_open(&msg, kind);
        }
        match kind {
            ChannelKind::Control => self.control(&msg),
            ChannelKind::Video => self.media(&msg, Sink::Video),
            ChannelKind::Audio(stream) => self.media(&msg, Sink::Audio(stream)),
            ChannelKind::Input => self.input(&msg),
            ChannelKind::Sensor => self.sensor(&msg),
            ChannelKind::Mic => self.mic(&msg),
            ChannelKind::NavStatus | ChannelKind::MediaStatus => vec![event(HuEvent::Status {
                channel: msg.channel,
                id: msg.id,
                len: msg.body.len(),
            })],
        }
    }

    /// Handles one command from the app.
    pub fn on_command(&mut self, cmd: HuCommand) -> Vec<Output> {
        match cmd {
            HuCommand::Quit => {
                let req = aap::ByeByeRequest {
                    reason: aap::ByeByeReason::UserSelection as i32,
                };
                vec![send(Message::proto(0, BYEBYE_REQUEST, &req))]
            }
            HuCommand::Touch { action, x, y } => vec![Self::touch(action, x, y)],
            HuCommand::Key { keycode, down } => vec![Self::key(keycode, down)],
            HuCommand::SetDriving(d) => self.set_driving(d),
            HuCommand::SetNight(n) => self.set_night(n),
            HuCommand::SetCamera(on) => self.set_camera(on),
            HuCommand::MicPcm(pcm) => self.mic_pcm(&pcm),
            HuCommand::UiConfig { margins, insets } => {
                let to = |[left, top, right, bottom]: [u32; 4]| aap::Insets {
                    left: Some(left),
                    top: Some(top),
                    right: Some(right),
                    bottom: Some(bottom),
                };
                let req = aap::UpdateUiConfigRequest {
                    ui_config: Some(aap::UiConfig {
                        margins: Some(to(margins)),
                        content_insets: Some(to(insets)),
                        stable_content_insets: Some(to(insets)),
                        ..Default::default()
                    }),
                };
                vec![send(Message::proto(
                    crate::channels::ch::VIDEO,
                    UPDATE_UI_CONFIG_REQUEST,
                    &req,
                ))]
            }
        }
    }

    /// The car takes its screen for a camera and gives it back, as cars do in reverse. A phone
    /// sends no video meanwhile; a source that does is logged (a strict radio may object).
    fn set_camera(&mut self, on: bool) -> Vec<Output> {
        if on == self.own_screen {
            return Vec::new();
        }
        self.own_screen = on;
        if on {
            self.frames_on_own_screen = 0;
        } else if self.frames_on_own_screen > 0 {
            tracing::warn!(
                frames = self.frames_on_own_screen,
                "the phone sent video while the car showed its own screen"
            );
        }
        let mode = if on {
            aap::VideoFocusMode::VideoFocusNativeTransient
        } else {
            aap::VideoFocusMode::VideoFocusProjected
        };
        let n = aap::VideoFocusNotification {
            focus: Some(mode as i32),
            unsolicited: Some(true),
        };
        vec![send(Message::proto(
            crate::channels::ch::VIDEO,
            VIDEO_FOCUS_NOTIFICATION,
            &n,
        ))]
    }

    fn unknown_channel(&self, msg: &Message) -> Vec<Output> {
        let mut out = Vec::new();
        if msg.id == CHANNEL_OPEN_REQUEST {
            let resp = aap::ChannelOpenResponse {
                status: aap::MessageStatus::StatusInvalidChannel as i32,
            };
            out.push(send(
                Message::proto(msg.channel, CHANNEL_OPEN_RESPONSE, &resp).control(),
            ));
        }
        out.push(event(HuEvent::Unhandled {
            channel: msg.channel,
            id: msg.id,
        }));
        out
    }

    fn channel_open(&self, msg: &Message, kind: ChannelKind) -> Vec<Output> {
        if let Err(e) = msg.decode::<aap::ChannelOpenRequest>() {
            return vec![decode_error(msg, e)];
        }
        let resp = aap::ChannelOpenResponse {
            status: aap::MessageStatus::StatusSuccess as i32,
        };
        vec![
            send(Message::proto(msg.channel, CHANNEL_OPEN_RESPONSE, &resp).control()),
            event(HuEvent::ChannelOpened {
                channel: msg.channel,
                kind,
            }),
        ]
    }

    fn control(&mut self, msg: &Message) -> Vec<Output> {
        let result = match msg.id {
            SERVICE_DISCOVERY_REQUEST => msg.decode::<aap::ServiceDiscoveryRequest>().map(|req| {
                tracing::info!(
                    device = req.device_name.as_deref().unwrap_or(""),
                    label = req.label_text.as_deref().unwrap_or(""),
                    "the phone introduced itself"
                );
                vec![
                    send(Message::proto(
                        0,
                        SERVICE_DISCOVERY_RESPONSE,
                        &service_discovery_response(&self.profile),
                    )),
                    event(HuEvent::PhoneInfo {
                        device_name: req.device_name.unwrap_or_default(),
                        label: req.label_text.unwrap_or_default(),
                    }),
                ]
            }),
            PING_REQUEST => msg.decode::<aap::PingRequest>().map(|req| {
                let resp = aap::PingResponse {
                    timestamp: req.timestamp,
                    data: None,
                };
                vec![send(Message::proto(0, PING_RESPONSE, &resp))]
            }),
            AUDIO_FOCUS_REQUEST => msg
                .decode::<aap::AudioFocusRequestNotification>()
                .map(|req| {
                    use aap::AudioFocusRequestType as R;
                    use aap::AudioFocusStateType as S;
                    let state = match R::try_from(req.request) {
                        Ok(R::AudioFocusGain) => S::AudioFocusStateGain,
                        Ok(R::AudioFocusGainTransient | R::AudioFocusGainTransientMayDuck) => {
                            S::AudioFocusStateGainTransient
                        }
                        Ok(R::AudioFocusRelease) | Err(_) => S::AudioFocusStateLoss,
                    };
                    let n = aap::AudioFocusNotification {
                        focus_state: state as i32,
                        unsolicited: Some(false),
                    };
                    vec![send(Message::proto(0, AUDIO_FOCUS_NOTIFICATION, &n))]
                }),
            NAV_FOCUS_REQUEST => msg.decode::<aap::NavFocusRequestNotification>().map(|_| {
                let n = aap::NavFocusNotification {
                    focus_type: aap::NavFocusType::NavFocusProjected as i32,
                };
                vec![send(Message::proto(0, NAV_FOCUS_NOTIFICATION, &n))]
            }),
            BYEBYE_REQUEST => msg.decode::<aap::ByeByeRequest>().map(|req| {
                vec![
                    send(Message::proto(
                        0,
                        BYEBYE_RESPONSE,
                        &aap::ByeByeResponse::default(),
                    )),
                    event(HuEvent::SessionEnded {
                        reason: format!("phone ended the session (reason {})", req.reason),
                    }),
                ]
            }),
            BYEBYE_RESPONSE => Ok(vec![event(HuEvent::SessionEnded {
                reason: "head unit ended the session".into(),
            })]),
            VOICE_SESSION_NOTIFICATION => msg.decode::<aap::VoiceSessionNotification>().map(|n| {
                let active = n.status == Some(aap::VoiceSessionStatus::VoiceSessionStart as i32);
                vec![event(HuEvent::VoiceSession { active })]
            }),
            id => Ok(vec![event(HuEvent::Unhandled { channel: 0, id })]),
        };
        result.unwrap_or_else(|e| vec![decode_error(msg, e)])
    }
}
