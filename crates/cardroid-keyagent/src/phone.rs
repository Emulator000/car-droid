//! The phone-facing session: the agent plays the head unit toward the phone.
//!
//! After the link layer has done the version exchange and TLS, the phone asks for the head
//! unit's services and gets the car's own discovery response, so it encodes for the car's
//! real screen. The agent answers the opens and media setup of the channels it serves
//! itself (video, audio sinks, input, sensors) with deep flow-control windows and
//! acknowledges every media frame on arrival, so the Wi-Fi round trip never stalls the
//! phone; frames go to the agent core as units. Everything else (the microphone, every
//! other service, unknown messages) is handed to the car side unchanged, byte for byte.
//! Sans-IO: plaintext messages in, events out. Malformed input from the phone becomes
//! [`PhoneEvent::Error`], never a panic.

use std::collections::{BTreeMap, BTreeSet};

use cardroid_protocol::aap;
use cardroid_protocol::ids::*;
use cardroid_protocol::message::{MediaPayload, Message};

use crate::car::{ChannelRole, classify};
use crate::config::AgentConfig;
use crate::pipe::{StreamKind, Unit};

/// What the phone side produces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PhoneEvent {
    /// Send this message to the phone.
    Send(Message),
    /// The phone asked for the head unit's services.
    Hello { device_name: String },
    /// The phone started its video stream.
    VideoStarted,
    /// A video access unit (or codec configuration) from the phone, already acknowledged.
    VideoUnit(Unit),
    /// The phone stopped its video stream.
    VideoStopped,
    /// The phone started the audio stream of `channel`.
    AudioStarted { channel: u8 },
    /// An audio packet from the phone, already acknowledged, with the timestamp the phone
    /// put on it (`None` for codec configuration).
    AudioUnit {
        channel: u8,
        unit: Unit,
        timestamp_us: Option<u64>,
    },
    /// The phone stopped the audio stream of `channel`.
    AudioStopped { channel: u8 },
    /// The phone opens a relayed channel: open it on the car
    /// ([`crate::car::CarSide::open_for_phone`]); the car's answer goes back unchanged.
    OpenOnCar(u8),
    /// A message for the car, unchanged.
    ForCar(Message),
    /// The phone asked for a sensor type (an `aap::SensorType`).
    SensorsWanted(i32),
    /// The phone asks for the car's screen (`projected`) or gives it up (its "exit"). The
    /// agent forwards the request to the car or answers it with
    /// [`PhoneSide::answer_focus_request`].
    VideoFocusRequest { projected: bool },
    /// The session with the phone ended.
    ByeBye,
    /// A message from the phone could not be handled; the session goes on.
    Error {
        channel: u8,
        id: u16,
        reason: String,
    },
}

/// Where the phone's service discovery stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Discovery {
    NotAsked,
    /// Asked before the car's response was known.
    Held,
    Answered,
}

/// Sans-IO phone-facing session.
#[derive(Debug)]
pub struct PhoneSide {
    video_window: u32,
    audio_window: u32,
    car_sdr: Option<aap::ServiceDiscoveryResponse>,
    /// The car's video configuration index, passed to the phone in its `CONFIG`.
    video_config_index: u32,
    roles: BTreeMap<u8, ChannelRole>,
    discovery: Discovery,
    /// Session id of every started media stream, by channel.
    sessions: BTreeMap<u8, i32>,
    /// The video channel, once the phone set it up.
    video_channel: Option<u8>,
    /// The focus the phone should have: projected unless the agent says otherwise.
    projected: bool,
    /// Sensor types the phone asked for.
    sensors: BTreeSet<i32>,
}

/// A handler's result: events, or why the message could not be handled.
type Handled = Result<Vec<PhoneEvent>, String>;

fn decode<M: prost::Message + Default>(msg: &Message) -> Result<M, String> {
    msg.decode().map_err(|e| e.to_string())
}

pub(crate) fn focus_notification(channel: u8, projected: bool, unsolicited: bool) -> Message {
    let focus = if projected {
        aap::VideoFocusMode::VideoFocusProjected
    } else {
        aap::VideoFocusMode::VideoFocusNative
    };
    let n = aap::VideoFocusNotification {
        focus: Some(focus as i32),
        unsolicited: Some(unsolicited),
    };
    Message::proto(channel, VIDEO_FOCUS_NOTIFICATION, &n)
}

/// The Annex B data holds an IDR slice: a start code followed by a NAL unit of type 5.
/// A 4-byte start code ends with the 3-byte one, so scanning for `00 00 01` finds both.
pub(crate) fn has_idr(data: &[u8]) -> bool {
    data.windows(4)
        .any(|w| w[..3] == [0, 0, 1] && w[3] & 0x1f == 5)
}

/// Calls `$m!` with every `SensorBatch` field and the sensor type it carries (each field
/// has the number of its sensor type).
macro_rules! with_sensor_fields {
    ($m:ident) => {
        $m!(
            location_data: SensorLocation,
            compass_data: SensorCompass,
            speed_data: SensorSpeed,
            rpm_data: SensorRpm,
            odometer_data: SensorOdometer,
            fuel_data: SensorFuel,
            parking_brake_data: SensorParkingBrake,
            gear_data: SensorGear,
            diagnostics_data: SensorObdiiDiagnosticCode,
            night_mode_data: SensorNightMode,
            environment_data: SensorEnvironmentData,
            hvac_data: SensorHvacData,
            driving_status_data: SensorDrivingStatusData,
            dead_reckoning_data: SensorDeadReckoningData,
            passenger_data: SensorPassengerData,
            door_data: SensorDoorData,
            light_data: SensorLightData,
            tire_pressure_data: SensorTirePressureData,
            accelerometer_data: SensorAccelerometerData,
            gyroscope_data: SensorGyroscopeData,
            gps_satellite_data: SensorGpsSatelliteData,
            toll_card_data: SensorTollCard,
        )
    };
}

/// The readings of `batch` whose sensor type is in `wanted`.
pub(crate) fn filter_batch(batch: &aap::SensorBatch, wanted: &BTreeSet<i32>) -> aap::SensorBatch {
    use aap::SensorType as T;
    let mut out = aap::SensorBatch::default();
    macro_rules! keep {
        ($($field:ident: $sensor:ident),* $(,)?) => {
            $(if wanted.contains(&(T::$sensor as i32)) {
                out.$field.clone_from(&batch.$field);
            })*
        };
    }
    with_sensor_fields!(keep);
    out
}

/// Keeps in `cache` the latest reading of every sensor type `batch` carries.
pub(crate) fn keep_latest(cache: &mut aap::SensorBatch, batch: &aap::SensorBatch) {
    macro_rules! latest {
        ($($field:ident: $sensor:ident),* $(,)?) => {
            $(if let Some(last) = batch.$field.last() {
                cache.$field = vec![last.clone()];
            })*
        };
    }
    with_sensor_fields!(latest);
}

impl PhoneSide {
    pub fn new(config: &AgentConfig) -> PhoneSide {
        PhoneSide {
            video_window: config.video_window,
            audio_window: config.audio_window,
            car_sdr: None,
            video_config_index: 0,
            roles: BTreeMap::new(),
            discovery: Discovery::NotAsked,
            sessions: BTreeMap::new(),
            video_channel: None,
            projected: true,
            sensors: BTreeSet::new(),
        }
    }

    /// The car's discovery response and the video configuration it picked. Answers the
    /// phone's discovery request if it is waiting for this. The phone is answered once: a
    /// later call only replaces what later `SETUP`s are answered with.
    pub fn set_car_sdr(
        &mut self,
        sdr: &aap::ServiceDiscoveryResponse,
        video_config_index: u32,
    ) -> Vec<PhoneEvent> {
        self.roles = classify(sdr);
        self.car_sdr = Some(sdr.clone());
        self.video_config_index = video_config_index;
        self.answer_discovery()
    }

    /// Handles one plaintext message from the phone.
    pub fn on_message(&mut self, msg: Message) -> Vec<PhoneEvent> {
        let (channel, id) = (msg.channel, msg.id);
        let result = if channel == CONTROL_CHANNEL {
            self.control(msg)
        } else {
            let role = self.roles.get(&channel).copied();
            match role {
                _ if id == CHANNEL_OPEN_REQUEST => Self::open(&msg, role),
                Some(ChannelRole::Video) => self.media(msg, StreamKind::Video),
                Some(ChannelRole::Audio(_)) => self.media(msg, StreamKind::Audio),
                Some(ChannelRole::Input) => Self::input(msg),
                Some(ChannelRole::Sensor) => self.sensor(msg),
                Some(ChannelRole::Mic | ChannelRole::Relay) | None => {
                    Ok(vec![PhoneEvent::ForCar(msg)])
                }
            }
        };
        result.unwrap_or_else(|reason| {
            vec![PhoneEvent::Error {
                channel,
                id,
                reason,
            }]
        })
    }

    /// Sets the focus the phone should have (`false` while the car shows something else,
    /// such as the mirror). Returns the notification once the phone's video is set up;
    /// before that the focus is kept for the notification that follows `SETUP`.
    pub fn video_focus(&mut self, projected: bool) -> Vec<Message> {
        self.projected = projected;
        self.video_channel
            .map(|channel| focus_notification(channel, projected, true))
            .into_iter()
            .collect()
    }

    /// Tells the phone which part of its picture is covered (an `UPDATE_UI_CONFIG_REQUEST` on
    /// the video channel); nothing before its video is set up.
    pub fn ui_config(&self, ui: aap::UiConfig) -> Vec<Message> {
        let request = aap::UpdateUiConfigRequest {
            ui_config: Some(ui),
        };
        self.video_channel
            .map(|channel| Message::proto(channel, UPDATE_UI_CONFIG_REQUEST, &request))
            .into_iter()
            .collect()
    }

    /// The readings of a car sensor batch the phone asked for, as a `SENSOR_BATCH`;
    /// nothing if none of them was asked for.
    pub fn sensor_batch(&mut self, batch: &aap::SensorBatch) -> Vec<Message> {
        let channel = self
            .roles
            .iter()
            .find_map(|(&c, &r)| (r == ChannelRole::Sensor).then_some(c));
        let filtered = filter_batch(batch, &self.sensors);
        match channel {
            Some(channel) if filtered != aap::SensorBatch::default() => {
                vec![Message::proto(channel, SENSOR_BATCH, &filtered)]
            }
            _ => Vec::new(),
        }
    }

    /// A keep-alive `PING_REQUEST` for the phone: over Wi-Fi a phone can vanish without
    /// closing its connection, and its answers are what tells the driver it is still there.
    /// The answer is accepted silently.
    pub fn ping(&mut self, timestamp: i64) -> Message {
        let req = aap::PingRequest {
            timestamp,
            bug_report: None,
            data: None,
        };
        Message::proto(CONTROL_CHANNEL, PING_REQUEST, &req)
    }

    /// The answer to a [`PhoneEvent::VideoFocusRequest`] the agent handles itself: the
    /// focus the phone should have. Nothing before the phone's video is set up.
    pub fn answer_focus_request(&self) -> Vec<Message> {
        self.video_channel
            .map(|channel| focus_notification(channel, self.projected, false))
            .into_iter()
            .collect()
    }

    /// Asks the phone to end the session; its answer becomes [`PhoneEvent::ByeBye`].
    pub fn start_byebye(&mut self) -> Vec<Message> {
        let req = aap::ByeByeRequest {
            reason: aap::ByeByeReason::UserSelection as i32,
        };
        vec![Message::proto(CONTROL_CHANNEL, BYEBYE_REQUEST, &req)]
    }

    fn answer_discovery(&mut self) -> Vec<PhoneEvent> {
        match (&self.car_sdr, self.discovery) {
            (Some(sdr), Discovery::Held) => {
                self.discovery = Discovery::Answered;
                let resp = Message::proto(CONTROL_CHANNEL, SERVICE_DISCOVERY_RESPONSE, sdr);
                vec![PhoneEvent::Send(resp)]
            }
            _ => Vec::new(),
        }
    }

    fn control(&mut self, msg: Message) -> Handled {
        match msg.id {
            SERVICE_DISCOVERY_REQUEST => {
                if self.discovery != Discovery::NotAsked {
                    return Err("duplicate service discovery request".into());
                }
                let req: aap::ServiceDiscoveryRequest = decode(&msg)?;
                self.discovery = Discovery::Held;
                let mut out = vec![PhoneEvent::Hello {
                    device_name: req.device_name.unwrap_or_default(),
                }];
                out.extend(self.answer_discovery());
                Ok(out)
            }
            PING_REQUEST => {
                let req: aap::PingRequest = decode(&msg)?;
                let resp = aap::PingResponse {
                    timestamp: req.timestamp,
                    data: None,
                };
                let resp = Message::proto(CONTROL_CHANNEL, PING_RESPONSE, &resp);
                Ok(vec![PhoneEvent::Send(resp)])
            }
            // The answer to `ping`: accepted silently, whatever its body (the driver counts
            // its bytes as a sign of life).
            PING_RESPONSE => Ok(Vec::new()),
            BYEBYE_REQUEST => {
                decode::<aap::ByeByeRequest>(&msg)?;
                let resp = Message::proto(
                    CONTROL_CHANNEL,
                    BYEBYE_RESPONSE,
                    &aap::ByeByeResponse::default(),
                );
                Ok(vec![PhoneEvent::Send(resp), PhoneEvent::ByeBye])
            }
            BYEBYE_RESPONSE => Ok(vec![PhoneEvent::ByeBye]),
            // Focus requests, voice sessions and anything unknown belong to the car.
            _ => Ok(vec![PhoneEvent::ForCar(msg)]),
        }
    }

    /// The agent's own channels open here; any other channel opens on the car.
    fn open(msg: &Message, role: Option<ChannelRole>) -> Handled {
        match role {
            Some(role) if role.is_core() => {
                decode::<aap::ChannelOpenRequest>(msg)?;
                let resp = aap::ChannelOpenResponse {
                    status: aap::MessageStatus::StatusSuccess as i32,
                };
                let resp = Message::proto(msg.channel, CHANNEL_OPEN_RESPONSE, &resp).control();
                Ok(vec![PhoneEvent::Send(resp)])
            }
            _ => Ok(vec![PhoneEvent::OpenOnCar(msg.channel)]),
        }
    }

    fn media(&mut self, msg: Message, kind: StreamKind) -> Handled {
        let channel = msg.channel;
        match msg.id {
            MEDIA_SETUP => {
                decode::<aap::Setup>(&msg)?;
                let (window, index) = match kind {
                    StreamKind::Video => (self.video_window, self.video_config_index),
                    StreamKind::Audio => (self.audio_window, 0),
                };
                let cfg = aap::Config {
                    status: aap::config::Status::Ready as i32,
                    max_unacked: Some(window),
                    configuration_indices: vec![index],
                };
                let mut out = vec![PhoneEvent::Send(Message::proto(
                    channel,
                    MEDIA_CONFIG,
                    &cfg,
                ))];
                if kind == StreamKind::Video {
                    self.video_channel = Some(channel);
                    let focus = focus_notification(channel, self.projected, false);
                    out.push(PhoneEvent::Send(focus));
                }
                Ok(out)
            }
            MEDIA_START => {
                let start: aap::Start = decode(&msg)?;
                self.sessions.insert(channel, start.session_id);
                Ok(vec![match kind {
                    StreamKind::Video => PhoneEvent::VideoStarted,
                    StreamKind::Audio => PhoneEvent::AudioStarted { channel },
                }])
            }
            MEDIA_STOP => {
                decode::<aap::Stop>(&msg)?;
                self.sessions.remove(&channel);
                Ok(vec![match kind {
                    StreamKind::Video => PhoneEvent::VideoStopped,
                    StreamKind::Audio => PhoneEvent::AudioStopped { channel },
                }])
            }
            MEDIA_DATA | MEDIA_CODEC_CONFIG => self.frame(&msg, kind),
            // The answer to the key's own covered part: the car never asked.
            UPDATE_UI_CONFIG_REPLY if kind == StreamKind::Video => {
                tracing::debug!("the phone took the covered part");
                Ok(Vec::new())
            }
            // The phone wants the car's screen or gives it up: the agent decides who answers.
            VIDEO_FOCUS_REQUEST if kind == StreamKind::Video => {
                let req: aap::VideoFocusRequestNotification = decode(&msg)?;
                use aap::VideoFocusMode as F;
                let projected = matches!(
                    req.mode.and_then(|m| F::try_from(m).ok()),
                    Some(F::VideoFocusProjected | F::VideoFocusProjectedNoInputFocus)
                );
                Ok(vec![PhoneEvent::VideoFocusRequest { projected }])
            }
            _ => Ok(vec![PhoneEvent::ForCar(msg)]),
        }
    }

    /// Acknowledges a media frame at once and hands it on as a unit. A frame the agent
    /// cannot parse is acknowledged too: the phone counted it against its window.
    fn frame(&self, msg: &Message, kind: StreamKind) -> Handled {
        let channel = msg.channel;
        let Some(&session_id) = self.sessions.get(&channel) else {
            return Err("media data before START".into());
        };
        let ack = aap::Ack {
            session_id,
            ack: Some(1),
            receive_timestamp_ns: Vec::new(),
        };
        let mut out = vec![PhoneEvent::Send(Message::proto(channel, MEDIA_ACK, &ack))];
        match MediaPayload::parse(msg.id, &msg.body) {
            Ok(payload) => {
                let codec_config = msg.id == MEDIA_CODEC_CONFIG;
                let keyframe = kind == StreamKind::Video && !codec_config && has_idr(&payload.data);
                let timestamp_us = payload.timestamp_us;
                let unit = Unit {
                    data: payload.data,
                    keyframe,
                    codec_config,
                };
                out.push(match kind {
                    StreamKind::Video => PhoneEvent::VideoUnit(unit),
                    StreamKind::Audio => PhoneEvent::AudioUnit {
                        channel,
                        unit,
                        timestamp_us,
                    },
                });
            }
            Err(e) => out.push(PhoneEvent::Error {
                channel,
                id: msg.id,
                reason: e.to_string(),
            }),
        }
        Ok(out)
    }

    fn input(msg: Message) -> Handled {
        match msg.id {
            KEY_BINDING_REQUEST => {
                decode::<aap::KeyBindingRequest>(&msg)?;
                let resp = aap::KeyBindingResponse { status: 0 };
                let resp = Message::proto(msg.channel, KEY_BINDING_RESPONSE, &resp);
                Ok(vec![PhoneEvent::Send(resp)])
            }
            _ => Ok(vec![PhoneEvent::ForCar(msg)]),
        }
    }

    fn sensor(&mut self, msg: Message) -> Handled {
        match msg.id {
            SENSOR_REQUEST => {
                let req: aap::SensorRequest = decode(&msg)?;
                self.sensors.insert(req.r#type);
                let ok = aap::SensorResponse {
                    status: aap::MessageStatus::StatusSuccess as i32,
                };
                let ok = Message::proto(msg.channel, SENSOR_RESPONSE, &ok);
                Ok(vec![
                    PhoneEvent::Send(ok),
                    PhoneEvent::SensorsWanted(req.r#type),
                ])
            }
            _ => Ok(vec![PhoneEvent::ForCar(msg)]),
        }
    }
}
