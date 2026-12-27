//! The car-facing session: the agent plays the phone toward the car.
//!
//! After the link layer has done the version exchange and TLS, the agent asks the car for
//! its services, opens the channels it serves itself (video, audio sinks, input, sensors)
//! and acts as the media source for the car's sinks, with the car's own flow-control
//! windows. Everything else (the microphone, every other service, unknown messages) is
//! handed to the phone side unchanged, byte for byte. Sans-IO: plaintext messages in,
//! messages and events out. Malformed input from the car becomes [`CarEvent::Error`],
//! never a panic.

use std::collections::BTreeMap;
use std::time::Duration;

use cardroid_protocol::aap;
use cardroid_protocol::ids::*;
use cardroid_protocol::message::{MediaPayload, Message};

use crate::config::AgentConfig;
use crate::pipe::{MediaPipe, PushOutcome, StreamKind, Unit};

/// Session id of every stream the agent starts toward the car.
const SESSION_ID: i32 = 1;
/// Queue capacity of the video pipe, in access units.
const VIDEO_QUEUE: usize = 8;
/// Queue capacity of each audio pipe, in packets.
const AUDIO_QUEUE: usize = 20;
/// Density assumed when the car's video configuration has none (Android's baseline).
const DEFAULT_DENSITY: u32 = 160;

/// What a car channel is to the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelRole {
    /// The car's main video sink; the agent is its source.
    Video,
    /// An audio sink of the given `aap::AudioStreamType`; the agent is its source.
    Audio(i32),
    /// Touch and keys from the car.
    Input,
    /// Sensors from the car.
    Sensor,
    /// The car's microphone: relayed between car and phone.
    Mic,
    /// Any other service: relayed between car and phone.
    Relay,
}

impl ChannelRole {
    /// Channels the agent opens and serves itself.
    pub(crate) fn is_core(self) -> bool {
        matches!(
            self,
            ChannelRole::Video | ChannelRole::Audio(_) | ChannelRole::Input | ChannelRole::Sensor
        )
    }
}

/// The role of every channel the car offers.
///
/// The first main-display video sink, the first sink of each audio type, the first input
/// source and the first sensor source belong to the agent; any further service of the same
/// kind (a cluster display, a second touchscreen) is relayed. Services whose id is not a
/// valid channel (0, negative, above 255) are skipped; a repeated id keeps its first role.
pub fn classify(sdr: &aap::ServiceDiscoveryResponse) -> BTreeMap<u8, ChannelRole> {
    let mut roles = BTreeMap::new();
    let mut taken: Vec<ChannelRole> = Vec::new();
    for service in &sdr.services {
        let Ok(channel) = u8::try_from(service.id) else {
            continue;
        };
        if channel == CONTROL_CHANNEL || roles.contains_key(&channel) {
            continue;
        }
        let mut role = role_of(service);
        if role.is_core() {
            if taken.contains(&role) {
                role = ChannelRole::Relay;
            } else {
                taken.push(role);
            }
        }
        roles.insert(channel, role);
    }
    roles
}

fn role_of(service: &aap::Service) -> ChannelRole {
    if let Some(sink) = &service.media_sink_service {
        if sink.video_configs.is_empty() {
            return sink
                .audio_type
                .map_or(ChannelRole::Relay, ChannelRole::Audio);
        }
        let main_display = sink
            .display_type
            .is_none_or(|t| t == aap::DisplayType::Main as i32);
        return if main_display {
            ChannelRole::Video
        } else {
            ChannelRole::Relay
        };
    }
    if service.sensor_source_service.is_some() {
        ChannelRole::Sensor
    } else if service.input_source_service.is_some() {
        ChannelRole::Input
    } else if service.media_source_service.is_some() {
        ChannelRole::Mic
    } else {
        ChannelRole::Relay
    }
}

/// The video size, rate and density of the car's video configuration `index` on `channel`.
///
/// # Errors
/// The configuration is not offered, or its resolution is unknown.
pub fn video_params_of(
    sdr: &aap::ServiceDiscoveryResponse,
    channel: u8,
    index: u32,
) -> Result<VideoParams, String> {
    let config = sdr
        .services
        .iter()
        .find(|s| s.id == i32::from(channel))
        .and_then(|s| s.media_sink_service.as_ref())
        .and_then(|sink| sink.video_configs.get(usize::try_from(index).ok()?))
        .ok_or_else(|| format!("the car picked video configuration {index}, not offered"))?;
    let code = config.codec_resolution.unwrap_or_default();
    let (width, height) =
        resolution(code).ok_or_else(|| format!("unknown video resolution {code}"))?;
    // Anything but an explicit 60 fps is treated as 30, the safe choice.
    let fps = if config.frame_rate == Some(aap::VideoFrameRateType::VideoFps60 as i32) {
        60
    } else {
        30
    };
    Ok(VideoParams {
        width,
        height,
        fps,
        density: config.density.unwrap_or(DEFAULT_DENSITY),
        config_index: index,
    })
}

/// Size of the car's first touchscreen in its discovery.
pub fn touch_size_of(sdr: &aap::ServiceDiscoveryResponse) -> Option<(u32, u32)> {
    let screen = sdr
        .services
        .iter()
        .filter_map(|s| s.input_source_service.as_ref())
        .find_map(|input| input.touchscreen.first())?;
    Some((
        u32::try_from(screen.width).ok()?,
        u32::try_from(screen.height).ok()?,
    ))
}

/// `report` with its touch points moved from the car's touchscreen (`touch`) into the video's
/// pixels (`video`); unchanged when the two match.
pub fn touch_to_video(
    report: aap::InputReport,
    touch: (u32, u32),
    video: (u32, u32),
) -> aap::InputReport {
    touch_to_area(report, touch, video, [0, 0, video.0, video.1])
}

/// `report` with its touch points moved from the car's touchscreen (`touch`) into the part of a
/// `video`-sized picture the car shows (`area`, `[left, top, right, bottom]` in the video's
/// pixels, see [`visible_area`]): the touchscreen covers what the driver sees, as Android Auto
/// takes it. Unchanged when the touchscreen is the size of the whole video.
pub fn touch_to_area(
    mut report: aap::InputReport,
    touch: (u32, u32),
    video: (u32, u32),
    area: [u32; 4],
) -> aap::InputReport {
    let (width, height) = touch;
    let [left, top, right, bottom] = area;
    if touch == video || width == 0 || height == 0 || right <= left || bottom <= top {
        return report;
    }
    if let Some(t) = report.touch_event.as_mut() {
        for p in &mut t.pointer_data {
            p.x = left + rescale(p.x, width, right - left);
            p.y = top + rescale(p.y, height, bottom - top);
        }
    }
    report
}

/// The part of the car's started video it shows, `[left, top, right, bottom]` in the video's
/// pixels: the video less the margins of its configuration on `channel`, per side from its UI
/// configuration when the car gives them, else its width and height margins split evenly. The
/// whole video without margins, or with margins that would leave nothing.
pub fn visible_area(
    sdr: &aap::ServiceDiscoveryResponse,
    channel: u8,
    video: &VideoParams,
) -> [u32; 4] {
    let (width, height) = (video.width, video.height);
    let whole = [0, 0, width, height];
    let Some(config) = sdr
        .services
        .iter()
        .find(|s| s.id == i32::from(channel))
        .and_then(|s| s.media_sink_service.as_ref())
        .and_then(|sink| {
            sink.video_configs
                .get(usize::try_from(video.config_index).ok()?)
        })
    else {
        return whole;
    };
    let (left, top, right, bottom) = match config.ui_config.as_ref().and_then(|u| u.margins) {
        Some(m) => (
            m.left.unwrap_or(0),
            m.top.unwrap_or(0),
            m.right.unwrap_or(0),
            m.bottom.unwrap_or(0),
        ),
        None => {
            let (w, h) = (
                config.width_margin.unwrap_or(0),
                config.height_margin.unwrap_or(0),
            );
            (w / 2, h / 2, w - w / 2, h - h / 2)
        }
    };
    if left.saturating_add(right) >= width || top.saturating_add(bottom) >= height {
        return whole;
    }
    [left, top, width - right, height - bottom]
}

/// The car's own UI configuration of its video configuration `index` on `channel`, its content
/// insets spelled out (zero where the car gave none): the layout Android Auto goes back to.
pub fn ui_config_of(sdr: &aap::ServiceDiscoveryResponse, channel: u8, index: u32) -> aap::UiConfig {
    let mut ui = sdr
        .services
        .iter()
        .find(|s| s.id == i32::from(channel))
        .and_then(|s| s.media_sink_service.as_ref())
        .and_then(|sink| sink.video_configs.get(usize::try_from(index).ok()?))
        .and_then(|v| v.ui_config)
        .unwrap_or_default();
    let zero = aap::Insets {
        left: Some(0),
        top: Some(0),
        right: Some(0),
        bottom: Some(0),
    };
    ui.content_insets.get_or_insert(zero);
    ui.stable_content_insets.get_or_insert(zero);
    ui
}

/// The video stream the car negotiated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoParams {
    pub width: u32,
    pub height: u32,
    pub fps: u8,
    pub density: u32,
    /// Index into the car's video configurations, sent back in `START`.
    pub config_index: u32,
}

/// What the car side produces.
#[derive(Debug, Clone, PartialEq)]
pub enum CarEvent {
    /// Send this message to the car.
    Send(Message),
    /// The car's service discovery response arrived.
    Discovered(aap::ServiceDiscoveryResponse),
    /// The video stream started (`START` sent); push units for the car's video channel.
    VideoReady(VideoParams),
    /// The car's video focus changed after the stream started, or left projection.
    VideoFocus { projected: bool },
    /// An audio sink is configured; [`CarSide::start_audio`] starts it.
    AudioReady { channel: u8 },
    /// A sensor batch from the car.
    Sensors(aap::SensorBatch),
    /// A touch or key report from the car.
    Input(aap::InputReport),
    /// A message for the phone, unchanged.
    ForPhone(Message),
    /// The car ended the session.
    ByeBye,
    /// A message from the car could not be handled; the session goes on.
    Error {
        channel: u8,
        id: u16,
        reason: String,
    },
}

/// One media stream toward a car sink.
#[derive(Debug)]
struct Stream {
    pipe: MediaPipe,
    /// Configuration index from the car's `CONFIG`; `None` until the car is ready.
    config_index: Option<u32>,
    /// `START` sent and no `STOP` (or new `CONFIG`) since.
    started: bool,
}

/// Sans-IO car-facing session.
#[derive(Debug)]
pub struct CarSide {
    phone_name: String,
    /// [`AgentConfig::max_video_lines`].
    max_video_lines: u32,
    sdr: Option<aap::ServiceDiscoveryResponse>,
    roles: BTreeMap<u8, ChannelRole>,
    streams: BTreeMap<u8, Stream>,
    video_channel: Option<u8>,
    /// The car's latest video focus is projected.
    projected: bool,
    video: Option<VideoParams>,
}

fn error(msg: &Message, reason: impl ToString) -> CarEvent {
    CarEvent::Error {
        channel: msg.channel,
        id: msg.id,
        reason: reason.to_string(),
    }
}

/// A handler's result: events, or why the message could not be handled.
type Handled = Result<Vec<CarEvent>, String>;

fn decode<M: prost::Message + Default>(msg: &Message) -> Result<M, String> {
    msg.decode().map_err(|e| e.to_string())
}

fn open_request(channel: u8) -> Message {
    let req = aap::ChannelOpenRequest {
        priority: 0,
        service_id: i32::from(channel),
    };
    Message::proto(channel, CHANNEL_OPEN_REQUEST, &req).control()
}

/// A `VIDEO_FOCUS_REQUEST` for the car: the phone's projection, or the car's own screen.
fn focus_request(channel: u8, projected: bool) -> Message {
    use aap::{VideoFocusMode as F, VideoFocusReason as R};
    let (mode, reason) = if projected {
        (F::VideoFocusProjected, R::Unknown)
    } else {
        (F::VideoFocusNative, R::LaunchNative)
    };
    let req = aap::VideoFocusRequestNotification {
        mode: Some(mode as i32),
        reason: Some(reason as i32),
        ..Default::default()
    };
    Message::proto(channel, VIDEO_FOCUS_REQUEST, &req)
}

pub(crate) fn resolution(code: i32) -> Option<(u32, u32)> {
    use aap::VideoCodecResolutionType as R;
    Some(match R::try_from(code).ok()? {
        R::Video800x480 => (800, 480),
        R::Video1280x720 => (1280, 720),
        R::Video1920x1080 => (1920, 1080),
        R::Video2560x1440 => (2560, 1440),
        R::Video3840x2160 => (3840, 2160),
        R::Video720x1280 => (720, 1280),
        R::Video1080x1920 => (1080, 1920),
        R::Video1440x2560 => (1440, 2560),
        R::Video2160x3840 => (2160, 3840),
    })
}

/// `v` on a scale of `from` pixels, on a scale of `to` (kept inside it).
fn rescale(v: u32, from: u32, to: u32) -> u32 {
    let scaled = u64::from(v) * u64::from(to) / u64::from(from);
    u32::try_from(scaled)
        .unwrap_or(u32::MAX)
        .min(to.saturating_sub(1))
}

impl CarSide {
    pub fn new(config: &AgentConfig) -> CarSide {
        CarSide {
            phone_name: config.phone_name.clone(),
            max_video_lines: config.max_video_lines,
            sdr: None,
            roles: BTreeMap::new(),
            streams: BTreeMap::new(),
            video_channel: None,
            projected: false,
            video: None,
        }
    }

    /// The link is authenticated: ask the car for its services.
    pub fn on_authenticated(&mut self) -> Vec<CarEvent> {
        let req = aap::ServiceDiscoveryRequest {
            device_name: Some(self.phone_name.clone()),
            label_text: Some(self.phone_name.clone()),
            ..Default::default()
        };
        vec![CarEvent::Send(Message::proto(
            CONTROL_CHANNEL,
            SERVICE_DISCOVERY_REQUEST,
            &req,
        ))]
    }

    /// Handles one plaintext message from the car.
    pub fn on_message(&mut self, msg: Message) -> Vec<CarEvent> {
        let (channel, id) = (msg.channel, msg.id);
        let result = if channel == CONTROL_CHANNEL {
            self.control(msg)
        } else {
            match self.roles.get(&msg.channel).copied() {
                Some(role) if role.is_core() && msg.id == CHANNEL_OPEN_RESPONSE => {
                    self.opened(&msg, role)
                }
                Some(ChannelRole::Video) => self.media(msg, StreamKind::Video),
                Some(ChannelRole::Audio(_)) => self.media(msg, StreamKind::Audio),
                Some(ChannelRole::Input) => Self::input(msg),
                Some(ChannelRole::Sensor) => Self::sensor(msg),
                Some(ChannelRole::Mic | ChannelRole::Relay) | None => {
                    Ok(vec![CarEvent::ForPhone(msg)])
                }
            }
        };
        result.unwrap_or_else(|reason| {
            vec![CarEvent::Error {
                channel,
                id,
                reason,
            }]
        })
    }

    /// A keep-alive `PING_REQUEST` for the car (the phone's own pings never reach it);
    /// the car's answer is accepted silently.
    pub fn ping(&mut self, timestamp: i64) -> Message {
        let req = aap::PingRequest {
            timestamp,
            bug_report: None,
            data: None,
        };
        Message::proto(CONTROL_CHANNEL, PING_REQUEST, &req)
    }

    /// The agent's own `VIDEO_FOCUS_REQUEST` toward the car: the phone's projection
    /// (`projected`) or the car's own screen (the phone's "exit"). The answer comes back as
    /// [`CarEvent::VideoFocus`]. Nothing before the car's video channel is known.
    pub fn video_focus_request(&mut self, projected: bool) -> Vec<Message> {
        self.video_channel
            .map(|channel| focus_request(channel, projected))
            .into_iter()
            .collect()
    }

    /// Opens a relayed channel for the phone; the car's answer comes back as
    /// [`CarEvent::ForPhone`].
    pub fn open_for_phone(&mut self, channel: u8) -> Vec<CarEvent> {
        let owned = self.roles.get(&channel).is_some_and(|r| r.is_core());
        if channel == CONTROL_CHANNEL || owned {
            return vec![CarEvent::Error {
                channel,
                id: CHANNEL_OPEN_REQUEST,
                reason: "the agent serves this channel itself".into(),
            }];
        }
        vec![CarEvent::Send(open_request(channel))]
    }

    /// Queues a media unit for a started stream; units for any other channel are dropped.
    pub fn push_media(&mut self, channel: u8, unit: Unit) -> PushOutcome {
        match self.streams.get_mut(&channel) {
            Some(stream) if stream.started => stream.pipe.push(unit),
            _ => PushOutcome::Dropped,
        }
    }

    /// Every unit the car's windows allow now, as media messages stamped `now_us`.
    pub fn drain(&mut self, now_us: u64) -> Vec<Message> {
        let mut out = Vec::new();
        for (&channel, stream) in &mut self.streams {
            if !stream.started {
                continue;
            }
            while let Some(unit) = stream.pipe.pop_ready(Duration::from_micros(now_us)) {
                out.push(if unit.codec_config {
                    Message::raw(channel, MEDIA_CODEC_CONFIG, unit.data)
                } else {
                    Message::raw(
                        channel,
                        MEDIA_DATA,
                        MediaPayload::encode_data(now_us, &unit.data),
                    )
                });
            }
        }
        out
    }

    /// Starts a configured audio sink. Does nothing if it is not configured or already started.
    pub fn start_audio(&mut self, channel: u8) -> Vec<Message> {
        let Some(stream) = self.audio_stream(channel) else {
            return Vec::new();
        };
        let Some(index) = stream.config_index.filter(|_| !stream.started) else {
            return Vec::new();
        };
        stream.started = true;
        let start = aap::Start {
            session_id: SESSION_ID,
            configuration_index: index,
        };
        vec![Message::proto(channel, MEDIA_START, &start)]
    }

    /// Stops a started audio sink and drops what is still queued for it.
    pub fn stop_audio(&mut self, channel: u8) -> Vec<Message> {
        let Some(stream) = self.audio_stream(channel).filter(|s| s.started) else {
            return Vec::new();
        };
        stream.started = false;
        stream.pipe.reset();
        vec![Message::proto(channel, MEDIA_STOP, &aap::Stop {})]
    }

    /// Drops the queued video (the caller switches source and sends a new codec config).
    pub fn reset_video(&mut self) {
        if let Some(stream) = self.video_channel.and_then(|c| self.streams.get_mut(&c)) {
            stream.pipe.reset();
        }
    }

    /// The running video stream, once `START` was sent.
    pub fn video(&self) -> Option<VideoParams> {
        self.video
    }

    pub fn sdr(&self) -> Option<&aap::ServiceDiscoveryResponse> {
        self.sdr.as_ref()
    }

    /// Size of the car's first touchscreen.
    pub fn touch_size(&self) -> Option<(u32, u32)> {
        touch_size_of(self.sdr.as_ref()?)
    }

    /// The car's discovery response as the phone should see it once the video has started:
    /// a single video configuration, the started one, the first touchscreen at its size, and
    /// the navigation key among the keys.
    /// The phone then draws and reads touches for exactly the picture the car shows, whichever
    /// size the agent picked; [`CarSide::touch_for_video`] moves the car's touches to match.
    /// `None` until the video has started.
    pub fn sdr_for_phone(&self) -> Option<aap::ServiceDiscoveryResponse> {
        let video = self.video?;
        let channel = self.video_channel?;
        let mut sdr = self.sdr.clone()?;
        let sink = sdr
            .services
            .iter_mut()
            .find(|s| s.id == i32::from(channel))?
            .media_sink_service
            .as_mut()?;
        let started = *sink
            .video_configs
            .get(usize::try_from(video.config_index).ok()?)?;
        sink.video_configs = vec![started];
        let screen = sdr
            .services
            .iter_mut()
            .filter_map(|s| s.input_source_service.as_mut())
            .find_map(|input| input.touchscreen.first_mut());
        if let Some(screen) = screen {
            screen.width = i32::try_from(video.width).ok()?;
            screen.height = i32::try_from(video.height).ok()?;
        }
        // The navigation key, as a car's own NAV button: the companion sends it to open Android
        // Auto's navigation app behind the mirror, for its map in the launcher.
        let navigation = aap::KeyCode::KeycodeNavigation as i32;
        if let Some(input) = sdr
            .services
            .iter_mut()
            .find_map(|s| s.input_source_service.as_mut())
            && !input.keycodes_supported.contains(&navigation)
        {
            input.keycodes_supported.push(navigation);
        }
        Some(sdr)
    }

    /// The UI configuration the phone got with the started video (the car's own), with its
    /// content insets spelled out (zero where the car gave none): what the phone goes back to.
    pub fn phone_ui_config(&self) -> aap::UiConfig {
        let mut ui = self
            .sdr_for_phone()
            .and_then(|sdr| {
                sdr.services
                    .into_iter()
                    .find_map(|s| s.media_sink_service)
                    .and_then(|sink| sink.video_configs.into_iter().next())
                    .and_then(|v| v.ui_config)
            })
            .unwrap_or_default();
        let zero = aap::Insets {
            left: Some(0),
            top: Some(0),
            right: Some(0),
            bottom: Some(0),
        };
        ui.content_insets.get_or_insert(zero);
        ui.stable_content_insets.get_or_insert(zero);
        ui
    }

    /// `report` with its touch points moved from the car's touchscreen into the pixels of the
    /// started video, the space the phone and the side work in, inside the part the car shows
    /// ([`visible_area`]). Unchanged when the two sizes match, and before the video starts.
    pub fn touch_for_video(&self, report: aap::InputReport) -> aap::InputReport {
        let (Some(touch), Some(video), Some(area)) =
            (self.touch_size(), self.video, self.visible_area())
        else {
            return report;
        };
        touch_to_area(report, touch, (video.width, video.height), area)
    }

    /// The part of the started video the car shows ([`visible_area`]); none before it starts.
    pub fn visible_area(&self) -> Option<[u32; 4]> {
        let (sdr, channel, video) = (
            self.sdr.as_ref()?,
            self.video_channel?,
            self.video.as_ref()?,
        );
        Some(visible_area(sdr, channel, video))
    }

    fn audio_stream(&mut self, channel: u8) -> Option<&mut Stream> {
        match self.roles.get(&channel) {
            Some(ChannelRole::Audio(_)) => self.streams.get_mut(&channel),
            _ => None,
        }
    }

    fn service(&self, channel: u8) -> Option<&aap::Service> {
        self.sdr
            .as_ref()?
            .services
            .iter()
            .find(|s| s.id == i32::from(channel))
    }

    fn control(&mut self, msg: Message) -> Handled {
        match msg.id {
            SERVICE_DISCOVERY_RESPONSE => self.discovered(&msg),
            PING_REQUEST => {
                let req: aap::PingRequest = decode(&msg)?;
                let resp = aap::PingResponse {
                    timestamp: req.timestamp,
                    data: None,
                };
                Ok(vec![CarEvent::Send(Message::proto(
                    CONTROL_CHANNEL,
                    PING_RESPONSE,
                    &resp,
                ))])
            }
            // The answer to `ping`: accepted silently, whatever its body.
            PING_RESPONSE => Ok(Vec::new()),
            BYEBYE_REQUEST => {
                decode::<aap::ByeByeRequest>(&msg)?;
                let resp = Message::proto(
                    CONTROL_CHANNEL,
                    BYEBYE_RESPONSE,
                    &aap::ByeByeResponse::default(),
                );
                Ok(vec![CarEvent::Send(resp), CarEvent::ByeBye])
            }
            BYEBYE_RESPONSE => Ok(vec![CarEvent::ByeBye]),
            // Focus notifications, voice sessions and anything unknown belong to the phone.
            _ => Ok(vec![CarEvent::ForPhone(msg)]),
        }
    }

    fn discovered(&mut self, msg: &Message) -> Handled {
        if self.sdr.is_some() {
            return Err("duplicate service discovery response".into());
        }
        let sdr: aap::ServiceDiscoveryResponse = decode(msg)?;
        self.roles = classify(&sdr);
        let mut out = vec![CarEvent::Discovered(sdr.clone())];
        for (&channel, &role) in &self.roles {
            let pipe = match role {
                ChannelRole::Video => {
                    self.video_channel = Some(channel);
                    Some(MediaPipe::new(StreamKind::Video, VIDEO_QUEUE))
                }
                ChannelRole::Audio(_) => Some(MediaPipe::new(StreamKind::Audio, AUDIO_QUEUE)),
                _ => None,
            };
            if let Some(pipe) = pipe {
                let stream = Stream {
                    pipe,
                    config_index: None,
                    started: false,
                };
                self.streams.insert(channel, stream);
            }
            if role.is_core() {
                out.push(CarEvent::Send(open_request(channel)));
            }
        }
        self.sdr = Some(sdr);
        Ok(out)
    }

    /// The car answered one of the agent's own channel opens: set the channel up.
    fn opened(&mut self, msg: &Message, role: ChannelRole) -> Handled {
        let resp: aap::ChannelOpenResponse = decode(msg)?;
        if resp.status != aap::MessageStatus::StatusSuccess as i32 {
            let reason = format!(
                "the car refused to open the channel (status {})",
                resp.status
            );
            return Err(reason);
        }
        let channel = msg.channel;
        let Some(service) = self.service(channel) else {
            return Ok(Vec::new());
        };
        let out = match role {
            ChannelRole::Video | ChannelRole::Audio(_) => {
                let sink = service.media_sink_service.as_ref();
                let fallback = if role == ChannelRole::Video {
                    aap::MediaCodecType::MediaCodecVideoH264Bp
                } else {
                    aap::MediaCodecType::MediaCodecAudioPcm
                };
                let codec = sink
                    .and_then(|s| s.available_type)
                    .unwrap_or(fallback as i32);
                vec![Message::proto(
                    channel,
                    MEDIA_SETUP,
                    &aap::Setup { r#type: codec },
                )]
            }
            ChannelRole::Input => {
                let keycodes = service
                    .input_source_service
                    .as_ref()
                    .map(|i| i.keycodes_supported.clone())
                    .unwrap_or_default();
                let req = aap::KeyBindingRequest { keycodes };
                vec![Message::proto(channel, KEY_BINDING_REQUEST, &req)]
            }
            ChannelRole::Sensor => service
                .sensor_source_service
                .iter()
                .flat_map(|s| &s.sensors)
                .map(|sensor| {
                    let req = aap::SensorRequest {
                        r#type: sensor.sensor_type,
                        min_update_period: 0,
                    };
                    Message::proto(channel, SENSOR_REQUEST, &req)
                })
                .collect(),
            ChannelRole::Mic | ChannelRole::Relay => Vec::new(),
        };
        Ok(out.into_iter().map(CarEvent::Send).collect())
    }

    fn media(&mut self, msg: Message, kind: StreamKind) -> Handled {
        let channel = msg.channel;
        match msg.id {
            MEDIA_CONFIG => {
                let cfg: aap::Config = decode(&msg)?;
                // A waiting car sends another CONFIG once it is ready.
                if cfg.status == aap::config::Status::Wait as i32 {
                    return Ok(Vec::new());
                }
                let index = match kind {
                    StreamKind::Video => self.pick_video(channel, &cfg.configuration_indices),
                    StreamKind::Audio => cfg.configuration_indices.first().copied().unwrap_or(0),
                };
                let Some(stream) = self.streams.get_mut(&channel) else {
                    return Ok(Vec::new());
                };
                // A zero window would stall the stream for good.
                stream.pipe.set_window(cfg.max_unacked.unwrap_or(1).max(1));
                stream.config_index = Some(index);
                // A new CONFIG is a new negotiation: the stream starts over.
                if stream.started {
                    stream.started = false;
                    stream.pipe.reset();
                }
                match kind {
                    StreamKind::Audio => Ok(vec![CarEvent::AudioReady { channel }]),
                    StreamKind::Video => {
                        self.video = None;
                        if self.projected {
                            return Ok(self.start_video(&msg));
                        }
                        // Some cars announce focus only when asked: ask once per CONFIG.
                        Ok(vec![CarEvent::Send(focus_request(channel, true))])
                    }
                }
            }
            MEDIA_ACK => {
                let ack: aap::Ack = decode(&msg)?;
                if let Some(stream) = self.streams.get_mut(&channel) {
                    stream.pipe.on_ack(ack.ack.unwrap_or(1));
                }
                Ok(Vec::new())
            }
            VIDEO_FOCUS_NOTIFICATION if kind == StreamKind::Video => {
                let n: aap::VideoFocusNotification = decode(&msg)?;
                // Without input focus the car still shows the projected video.
                use aap::VideoFocusMode as F;
                self.projected = matches!(
                    n.focus.and_then(|f| F::try_from(f).ok()),
                    Some(F::VideoFocusProjected | F::VideoFocusProjectedNoInputFocus)
                );
                let started = self.streams.get(&channel).is_some_and(|s| s.started);
                if !self.projected || started {
                    Ok(vec![CarEvent::VideoFocus {
                        projected: self.projected,
                    }])
                } else {
                    Ok(self.start_video(&msg))
                }
            }
            _ => Ok(vec![CarEvent::ForPhone(msg)]),
        }
    }

    /// Sends `START` once the video is configured and projected and not yet started.
    fn start_video(&mut self, trigger: &Message) -> Vec<CarEvent> {
        let channel = trigger.channel;
        let Some(stream) = self.streams.get(&channel) else {
            return Vec::new();
        };
        let Some(index) = stream
            .config_index
            .filter(|_| self.projected && !stream.started)
        else {
            return Vec::new();
        };
        let params = match self.video_params(channel, index) {
            Ok(params) => params,
            Err(reason) => return vec![error(trigger, reason)],
        };
        if let Some(stream) = self.streams.get_mut(&channel) {
            stream.started = true;
        }
        self.video = Some(params);
        let start = aap::Start {
            session_id: SESSION_ID,
            configuration_index: index,
        };
        vec![
            CarEvent::Send(Message::proto(channel, MEDIA_START, &start)),
            CarEvent::VideoReady(params),
        ]
    }

    /// The video configuration to start, among those the car accepts (`accepted`, from its
    /// `CONFIG`): the largest within [`AgentConfig::max_video_lines`], else the smallest,
    /// counting only configurations the car offered; the first listed wins a tie. With none
    /// of them offered it is the car's first, and `START` reports the problem.
    fn pick_video(&self, channel: u8, accepted: &[u32]) -> u32 {
        let lines = |index: u32| -> Option<u32> {
            let config = self
                .service(channel)?
                .media_sink_service
                .as_ref()?
                .video_configs
                .get(usize::try_from(index).ok()?)?;
            let (width, height) = resolution(config.codec_resolution?)?;
            Some(width.min(height))
        };
        let offered: Vec<(u32, u32)> = accepted
            .iter()
            .filter_map(|&index| Some((index, lines(index)?)))
            .collect();
        offered
            .iter()
            .filter(|(_, l)| *l <= self.max_video_lines)
            .min_by_key(|(_, l)| std::cmp::Reverse(*l))
            .or_else(|| offered.iter().min_by_key(|(_, l)| *l))
            .map(|(index, _)| *index)
            .unwrap_or_else(|| accepted.first().copied().unwrap_or(0))
    }

    fn video_params(&self, channel: u8, index: u32) -> Result<VideoParams, String> {
        let sdr = self.sdr.as_ref().ok_or("no discovery yet")?;
        video_params_of(sdr, channel, index)
    }

    fn input(msg: Message) -> Handled {
        match msg.id {
            INPUT_REPORT => Ok(vec![CarEvent::Input(decode(&msg)?)]),
            KEY_BINDING_RESPONSE => {
                let resp: aap::KeyBindingResponse = decode(&msg)?;
                if resp.status != 0 {
                    let reason =
                        format!("the car refused the key binding (status {})", resp.status);
                    return Err(reason);
                }
                Ok(Vec::new())
            }
            _ => Ok(vec![CarEvent::ForPhone(msg)]),
        }
    }

    fn sensor(msg: Message) -> Handled {
        match msg.id {
            SENSOR_BATCH => Ok(vec![CarEvent::Sensors(decode(&msg)?)]),
            SENSOR_RESPONSE => {
                let resp: aap::SensorResponse = decode(&msg)?;
                if resp.status != aap::MessageStatus::StatusSuccess as i32 {
                    let reason = format!("the car refused a sensor (status {})", resp.status);
                    return Err(reason);
                }
                Ok(Vec::new())
            }
            _ => Ok(vec![CarEvent::ForPhone(msg)]),
        }
    }
}
