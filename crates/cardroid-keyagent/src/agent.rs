//! The agent core: the car side, the phone side and the side channel composed into one
//! sans-IO state machine, with the driving policy, the mirror controller and the reserved
//! gestures. It decides what the car's screen shows (a key screen, the phone's video or the
//! companion's mirror) and where the car's input goes.
//!
//! The driver calls in with every message, connection change and a tick every 20 ms, and
//! carries out the returned [`Action`]s in order. Time is passed in, never read. Bad input
//! from any peer becomes an [`AgentEvent::Error`] or a debug log, never a panic.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use cardroid_protocol::aap;
use cardroid_protocol::ids::*;
use cardroid_protocol::message::Message;

use crate::car::{CarEvent, CarSide, ChannelRole, VideoParams, classify};
use crate::config::AgentConfig;
use crate::gesture::{Gesture, GestureDetector};
use crate::home::{self, Tile};
use crate::mirror::{MirrorController, MirrorInput, MirrorOut};
use crate::mode::Mode;
use crate::phone::{PhoneEvent, PhoneSide, filter_batch, has_idr, keep_latest};
use crate::pipe::{PushOutcome, Unit};
use crate::policy::DrivingPolicy;
use crate::screens::{Screen, ScreenKind, ScreenSet};
use crate::side::{ControlCode, Pointer, SideMsg, StreamOffer, TouchKind};
use crate::sync::AvSync;

/// Keep-alive interval toward the car and toward the phone.
const PING_EVERY: Duration = Duration::from_secs(1);
/// A still screen is sent again this often.
const STILL_EVERY: Duration = Duration::from_secs(1);
/// H.264 Baseline: what screens and the mirror are encoded in.
const H264: i32 = aap::MediaCodecType::MediaCodecVideoH264Bp as i32;
pub(crate) const PROFILE_BASELINE: u8 = 66;
pub(crate) const MEDIA_AUDIO: ChannelRole =
    ChannelRole::Audio(aap::AudioStreamType::AudioStreamMedia as i32);

/// Who a message or an error comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Peer {
    Car,
    Phone,
    Side,
}

/// What the agent reports to the driver (and its log).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentEvent {
    /// The car's video stream started with this size and frame rate.
    CarReady {
        width: u32,
        height: u32,
        fps: u8,
    },
    /// A phone asked for the head unit's services.
    PhoneConnected {
        device_name: String,
    },
    PhoneDisconnected,
    /// The display mode changed.
    Mode(Mode),
    /// The video frames queued for the car in the last second (configurations not counted)
    /// and those dropped because the car had not taken the earlier ones, once a second for
    /// [`VIDEO_REPORTS_FOR`] after a video stream starts, the mirror starts or the car's focus
    /// changes: for the key's black box.
    CarVideo {
        frames: u32,
        bytes: u64,
        largest: u32,
        dropped: u32,
    },
    /// A frame for the car larger than [`LARGE_FRAME`] (at most one report every
    /// [`LARGE_FRAME_EVERY`]).
    LargeFrame {
        bytes: u32,
    },
    /// Something could not be handled; the session goes on.
    Error {
        from: Peer,
        channel: u8,
        id: u16,
        reason: String,
    },
}

/// What the driver must do, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    ToCar(Message),
    ToPhone(Message),
    ToSide(SideMsg),
    /// Close the phone connection.
    EndPhone,
    Event(AgentEvent),
}

/// Where the car's video comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    /// Nothing is sent; the car keeps its last picture.
    None,
    Screen(ScreenKind),
    Phone,
    Side,
}

/// A key screen being shown.
#[derive(Debug)]
struct Player {
    kind: ScreenKind,
    night: bool,
    /// Which frames are keyframes, found once when the screen starts.
    keyframes: Vec<bool>,
    /// Index of the next frame to send.
    next: usize,
    due: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SideLink {
    /// Authenticated, waiting for the car's video to make an offer.
    Waiting,
    Welcomed,
    /// The car's video cannot be mirrored.
    Rejected,
}

#[derive(Debug)]
struct SideState {
    link: SideLink,
    /// It asked which part of the video the car shows (`AreaRequest`).
    wants_area: bool,
    /// The companion's latest codec configuration.
    config: Option<Vec<u8>>,
    /// The last `Status` sent.
    status: Option<SideMsg>,
}

/// The sans-IO agent core.
#[derive(Debug)]
pub struct Agent {
    config: AgentConfig,
    screens: ScreenSet,
    car: CarSide,
    roles: BTreeMap<u8, ChannelRole>,
    /// The car's video sink takes H.264 (screens and mirror are possible).
    h264: bool,
    /// The car shows the projection (its latest video focus).
    projected: bool,
    /// When the last ping went to the car; `None` before the car link is authenticated.
    last_ping: Option<Duration>,
    car_ended: bool,
    phone: Option<PhoneSide>,
    /// When the last ping went to the phone; `None` while there is no phone.
    phone_ping: Option<Duration>,
    /// The focus last given to the phone.
    phone_focus: bool,
    /// The companion asked to keep Android Auto drawing during the mirror (its map in the launcher).
    keep_phone_drawing: bool,
    /// The part of Android Auto's picture the companion's launcher shows (left, top, right,
    /// bottom in the video's pixels), when it said.
    android_auto_view: Option<[u16; 4]>,
    /// The UI configuration last sent to the phone; `None`: the one in its discovery response.
    ui_sent: Option<aap::UiConfig>,
    /// When to send the car's own UI configuration once more, after the car went back to Android
    /// Auto from a narrowed mirror.
    ui_resend_at: Option<Duration>,
    /// The phone's latest codec configuration while its video runs.
    phone_config: Option<Vec<u8>>,
    /// Car audio channels the phone has started.
    phone_audio: BTreeSet<u8>,
    side: Option<SideState>,
    /// The side's audio owns the car's media channel.
    side_audio: bool,
    policy: DrivingPolicy,
    /// The last decision fed to the mirror controller.
    allowed: Option<bool>,
    mirror: MirrorController,
    gestures: GestureDetector,
    /// The latest reading of every sensor type the car sent.
    sensors: aap::SensorBatch,
    night: bool,
    source: Source,
    player: Option<Player>,
    /// Screens found missing and already reported.
    missing: BTreeSet<(ScreenKind, u32, u32)>,
    /// When the phone's media sound and the companion's video were last logged.
    media_logs: MediaLogs,
    /// Companion frames waiting for the phone's sound.
    sync: AvSync,
    /// The key's home screen while it shows.
    home: Option<HomeShown>,
    /// The home screen showed already for this phone (once per phone session).
    home_offered: bool,
    /// The companion's picture runs: a keyframe after its codec configuration came since the
    /// mirror started or resumed. Until then the car shows the starting screen.
    side_live: bool,
    /// When the mirror started waiting for the companion's picture.
    mirror_waits_since: Option<Duration>,
    /// A codec configuration for the car, held until a frame follows it.
    pending_config: Option<Unit>,
    /// The car's video since the last report.
    video_seen: VideoSeen,
    /// Until when, and when next, the car's video is reported (after the mirror starts).
    video_reports: Option<(Duration, Duration)>,
    /// The size of a large frame for the car not reported yet, and when one last was.
    large_frame: Option<u32>,
    large_frame_reported: Option<Duration>,
}

/// Frames for the car, their bytes and the largest.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct VideoSeen {
    pub(crate) frames: u32,
    pub(crate) bytes: u64,
    pub(crate) largest: u32,
    pub(crate) dropped: u32,
}

impl VideoSeen {
    /// A frame of `size` bytes offered to the car's pipe.
    pub(crate) fn count(&mut self, outcome: PushOutcome, size: usize) {
        if outcome == PushOutcome::Queued {
            self.frames += 1;
            self.bytes += size as u64;
            self.largest = self.largest.max(size as u32);
        } else {
            self.dropped += 1;
        }
    }
}

/// The key's home screen on the car: when it opened and the tile under a finger.
#[derive(Debug)]
struct HomeShown {
    since: Duration,
    pressed: Option<Tile>,
}

/// Rate limit for the debug lines that show the phone's and the companion's media
/// timestamps side by side (once a second each), used to compare their clocks.
#[derive(Debug, Default)]
struct MediaLogs {
    phone_audio: Option<Duration>,
    side_video: Option<Duration>,
    /// Whether picture and sound share a clock was logged for this companion.
    clocks_reported: bool,
    /// Whether the phone's media sound carries timestamps was logged for this companion.
    sound_reported: bool,
}

/// True once a second per `last`, which it then moves to `now`.
fn log_due(last: &mut Option<Duration>, now: Duration) -> bool {
    if last.is_some_and(|t| now.saturating_sub(t) < Duration::from_secs(1)) {
        return false;
    }
    *last = Some(now);
    true
}

fn now_us(now: Duration) -> u64 {
    u64::try_from(now.as_micros()).unwrap_or(u64::MAX)
}

fn error(from: Peer, channel: u8, id: u16, reason: impl Into<String>) -> Action {
    Action::Event(AgentEvent::Error {
        from,
        channel,
        id,
        reason: reason.into(),
    })
}

fn to_car(messages: Vec<Message>) -> impl Iterator<Item = Action> {
    messages.into_iter().map(Action::ToCar)
}

fn to_phone(messages: Vec<Message>) -> impl Iterator<Item = Action> {
    messages.into_iter().map(Action::ToPhone)
}

pub(crate) fn media_sink(
    sdr: &aap::ServiceDiscoveryResponse,
    channel: u8,
) -> Option<&aap::MediaSinkService> {
    sdr.services
        .iter()
        .find(|s| s.id == i32::from(channel))?
        .media_sink_service
        .as_ref()
}

/// H.264 level for the car's stream: 3.1 up to 720p30, 3.2 for 720p60, 4.0 for 1080p30,
/// 4.2 for 1080p60, 5.1 and 5.2 above.
pub(crate) fn level_idc(video: &VideoParams) -> u8 {
    let pixels = u64::from(video.width) * u64::from(video.height);
    let (up_to_30, above_30) = if pixels <= 1280 * 720 {
        (31, 32)
    } else if pixels <= 1920 * 1080 {
        (40, 42)
    } else {
        (51, 52)
    };
    if video.fps > 30 { above_30 } else { up_to_30 }
}

fn period(screen: &Screen) -> Duration {
    if screen.frames.len() <= 1 {
        STILL_EVERY
    } else {
        Duration::from_secs(1) / u32::from(screen.fps.max(1))
    }
}

fn frame_unit(data: &[u8], keyframe: bool) -> Unit {
    Unit {
        data: data.to_vec(),
        keyframe,
        codec_config: false,
    }
}

fn config_unit(data: Vec<u8>) -> Unit {
    Unit {
        data,
        keyframe: false,
        codec_config: true,
    }
}

fn touch_kind(action: Option<i32>) -> Option<TouchKind> {
    use aap::PointerAction as A;
    Some(match A::try_from(action?).ok()? {
        A::ActionDown => TouchKind::Down,
        A::ActionUp => TouchKind::Up,
        A::ActionMoved => TouchKind::Move,
        A::ActionPointerDown => TouchKind::PointerDown,
        A::ActionPointerUp => TouchKind::PointerUp,
    })
}

/// [base] with [ours] added to its content insets (each side the larger of the two).
pub(crate) fn covered_by(base: &aap::UiConfig, ours: &aap::Insets) -> aap::UiConfig {
    fn max(a: Option<&aap::Insets>, b: &aap::Insets) -> aap::Insets {
        let side = |x: Option<u32>, y: Option<u32>| Some(x.unwrap_or(0).max(y.unwrap_or(0)));
        aap::Insets {
            left: side(a.and_then(|a| a.left), b.left),
            top: side(a.and_then(|a| a.top), b.top),
            right: side(a.and_then(|a| a.right), b.right),
            bottom: side(a.and_then(|a| a.bottom), b.bottom),
        }
    }
    aap::UiConfig {
        content_insets: Some(max(base.content_insets.as_ref(), ours)),
        stable_content_insets: Some(max(base.stable_content_insets.as_ref(), ours)),
        ..*base
    }
}

/// How long after the car went back to Android Auto its own layout goes once more.
const UI_RESEND_AFTER: Duration = Duration::from_secs(1);

/// How long after the mirror starts the car's video is reported every second.
pub const VIDEO_REPORTS_FOR: Duration = Duration::from_secs(30);

/// A frame for the car this large is reported: Android Auto's own stay near 80 KB at 800x480.
pub const LARGE_FRAME: usize = 96 * 1024;

/// The shortest time between two reports of a large frame.
pub const LARGE_FRAME_EVERY: Duration = Duration::from_secs(10);

/// How long the mirror waits for the companion's picture (a keyframe after its codec
/// configuration) before the car goes back to Android Auto. The car shows the starting screen
/// meanwhile: it is never left without a picture from the key.
pub const MIRROR_PICTURE_LIMIT: Duration = Duration::from_secs(5);

pub(crate) fn pointer_action(kind: TouchKind) -> aap::PointerAction {
    use aap::PointerAction as A;
    match kind {
        TouchKind::Down => A::ActionDown,
        TouchKind::Up => A::ActionUp,
        TouchKind::Move => A::ActionMoved,
        TouchKind::PointerDown => A::ActionPointerDown,
        TouchKind::PointerUp => A::ActionPointerUp,
    }
}

/// The side's form of a car input report: a touch (if its action is usable) and its keys.
pub(crate) fn side_input(report: &aap::InputReport) -> Vec<SideMsg> {
    let mut out = Vec::new();
    if let Some(touch) = &report.touch_event
        && let Some(kind) = touch_kind(touch.action)
        && let Ok(action_index) = u8::try_from(touch.action_index.unwrap_or(0))
    {
        out.push(SideMsg::Touch {
            timestamp_us: report.timestamp,
            kind,
            action_index,
            pointers: touch
                .pointer_data
                .iter()
                .map(|p| Pointer {
                    id: p.pointer_id,
                    x: p.x,
                    y: p.y,
                })
                .collect(),
        });
    }
    for key in report.key_event.iter().flat_map(|k| &k.keys) {
        out.push(SideMsg::Key {
            keycode: key.keycode,
            down: key.down,
            longpress: key.longpress.unwrap_or(false),
        });
    }
    out
}

impl Agent {
    pub fn new(config: AgentConfig, screens: ScreenSet) -> Agent {
        let sync = AvSync::new(config.av_sync);
        Agent {
            car: CarSide::new(&config),
            policy: DrivingPolicy::new(config.video_while_driving),
            gestures: GestureDetector::new(config.gesture),
            config,
            screens,
            roles: BTreeMap::new(),
            h264: true,
            projected: true,
            last_ping: None,
            car_ended: false,
            phone: None,
            phone_ping: None,
            phone_focus: true,
            keep_phone_drawing: false,
            android_auto_view: None,
            ui_sent: None,
            ui_resend_at: None,
            phone_config: None,
            phone_audio: BTreeSet::new(),
            side: None,
            side_audio: false,
            allowed: None,
            mirror: MirrorController::new(),
            sensors: aap::SensorBatch::default(),
            night: false,
            source: Source::None,
            player: None,
            missing: BTreeSet::new(),
            media_logs: MediaLogs::default(),
            sync,
            home: None,
            home_offered: false,
            side_live: false,
            mirror_waits_since: None,
            pending_config: None,
            video_seen: VideoSeen::default(),
            video_reports: None,
            large_frame: None,
            large_frame_reported: None,
        }
    }

    /// The display mode.
    pub fn mode(&self) -> Mode {
        self.mirror.mode()
    }

    /// The stream the companion should produce, once the car's video is known (and is
    /// H.264).
    pub fn offer(&self) -> Option<StreamOffer> {
        let video = self.car.video().filter(|_| self.h264)?;
        let audio = self
            .channel(MEDIA_AUDIO)
            .zip(self.car.sdr())
            .and_then(|(channel, sdr)| media_sink(sdr, channel))
            .and_then(|sink| sink.audio_configs.first());
        Some(StreamOffer {
            width: video.width,
            height: video.height,
            fps: video.fps,
            density: video.density,
            profile_idc: PROFILE_BASELINE,
            level_idc: level_idc(&video),
            max_bitrate_kbps: self.config.max_bitrate_kbps,
            audio_sample_rate: audio.map_or(0, |a| a.sampling_rate),
            audio_channels: audio.map_or(0, |a| u8::try_from(a.number_of_channels).unwrap_or(0)),
        })
    }

    /// `VideoArea` to the companion, which asked for it: the part of the video the car shows.
    fn send_area(&mut self, out: &mut Vec<Action>) {
        let Some([left, top, right, bottom]) = self.car.visible_area() else {
            return;
        };
        let px = |v: u32| u16::try_from(v).unwrap_or(u16::MAX);
        out.push(Action::ToSide(SideMsg::VideoArea {
            left: px(left),
            top: px(top),
            right: px(right),
            bottom: px(bottom),
        }));
    }

    /// The car ended the session (`BYEBYE`): the driver should finish.
    pub fn car_ended(&self) -> bool {
        self.car_ended
    }

    /// The car link is authenticated: ask the car for its services.
    pub fn on_car_authenticated(&mut self, now: Duration) -> Vec<Action> {
        let mut out = Vec::new();
        self.last_ping = Some(now);
        let events = self.car.on_authenticated();
        self.car_events(events, now, &mut out);
        self.finish(now, &mut out);
        out
    }

    pub fn on_car_message(&mut self, msg: Message, now: Duration) -> Vec<Action> {
        let mut out = Vec::new();
        let events = self.car.on_message(msg);
        self.car_events(events, now, &mut out);
        self.finish(now, &mut out);
        out
    }

    /// A phone link is authenticated; it replaces any previous phone.
    pub fn on_phone_authenticated(&mut self, now: Duration) -> Vec<Action> {
        let mut out = Vec::new();
        self.drop_phone(now, &mut out);
        self.phone = Some(PhoneSide::new(&self.config));
        self.sync_gestures();
        self.ui_sent = None;
        self.phone_ping = Some(now);
        self.phone_focus = true;
        self.sync_phone_focus(&mut out);
        self.feed_phone_sdr(now, &mut out);
        self.finish(now, &mut out);
        out
    }

    pub fn on_phone_message(&mut self, msg: Message, now: Duration) -> Vec<Action> {
        let mut out = Vec::new();
        match self.phone.as_mut() {
            Some(phone) => {
                let events = phone.on_message(msg);
                self.phone_events(events, now, &mut out);
            }
            None => tracing::debug!(
                channel = msg.channel,
                id = msg.id,
                "message without a phone"
            ),
        }
        self.finish(now, &mut out);
        out
    }

    pub fn on_phone_disconnected(&mut self, now: Duration) -> Vec<Action> {
        let mut out = Vec::new();
        self.drop_phone(now, &mut out);
        self.finish(now, &mut out);
        out
    }

    /// A companion authenticated on the side channel; it replaces any previous one. It gets
    /// its `Welcome` now if the car's video is known, otherwise as soon as it is.
    pub fn on_side_connected(&mut self, now: Duration) -> Vec<Action> {
        let mut out = Vec::new();
        self.drop_side(now, &mut out);
        self.side = Some(SideState {
            link: SideLink::Waiting,
            wants_area: false,
            config: None,
            status: None,
        });
        self.welcome(now, &mut out);
        self.finish(now, &mut out);
        out
    }

    pub fn on_side_message(&mut self, msg: SideMsg, now: Duration) -> Vec<Action> {
        let mut out = Vec::new();
        if self
            .side
            .as_ref()
            .is_some_and(|s| s.link != SideLink::Rejected)
        {
            self.side_message(msg, now, &mut out);
        }
        self.finish(now, &mut out);
        out
    }

    pub fn on_side_disconnected(&mut self, now: Duration) -> Vec<Action> {
        let mut out = Vec::new();
        self.drop_side(now, &mut out);
        self.finish(now, &mut out);
        out
    }

    /// Called every 20 ms: gestures held long enough, the keep-alive pings to the car and
    /// the phone, screen frames, policy changes over time and the car's flow-control windows.
    pub fn on_tick(&mut self, now: Duration) -> Vec<Action> {
        let mut out = Vec::new();
        if let Some(gesture) = self.gestures.on_tick(now) {
            self.gesture(gesture, now, &mut out);
        }
        if self
            .home
            .as_ref()
            .is_some_and(|h| now.saturating_sub(h.since) >= home::FALLBACK)
        {
            self.close_home(now, &mut out);
        }
        if self.ui_resend_at.is_some_and(|at| now >= at) {
            self.ui_resend_at = None;
            if self.mirror.mode() != Mode::Mirror
                && let Some(phone) = self.phone.as_ref()
            {
                let base = self.car.phone_ui_config();
                tracing::info!("the car's own layout once more, after a narrowed mirror");
                out.extend(to_phone(phone.ui_config(base)));
            }
        }
        let timestamp = i64::try_from(now.as_micros()).unwrap_or(i64::MAX);
        if let Some(last) = self.last_ping
            && now.saturating_sub(last) >= PING_EVERY
        {
            self.last_ping = Some(now);
            out.push(Action::ToCar(self.car.ping(timestamp)));
        }
        if let (Some(last), Some(phone)) = (self.phone_ping, self.phone.as_mut())
            && now.saturating_sub(last) >= PING_EVERY
        {
            self.phone_ping = Some(now);
            out.push(Action::ToPhone(phone.ping(timestamp)));
        }
        if let Some((until, next)) = self.video_reports
            && now >= next
        {
            let seen = std::mem::take(&mut self.video_seen);
            out.push(Action::Event(AgentEvent::CarVideo {
                frames: seen.frames,
                bytes: seen.bytes,
                largest: seen.largest,
                dropped: seen.dropped,
            }));
            let next = next + Duration::from_secs(1);
            self.video_reports = (next <= until).then_some((until, next));
        }
        if self.mirror.mode() == Mode::Mirror
            && !self.side_live
            && self
                .mirror_waits_since
                .is_some_and(|since| now.saturating_sub(since) >= MIRROR_PICTURE_LIMIT)
        {
            tracing::warn!(
                limit_s = MIRROR_PICTURE_LIMIT.as_secs(),
                "the companion sent no picture: back to Android Auto"
            );
            self.mirror_input(MirrorInput::Stop, now, &mut out);
        }
        self.tick_screen(now);
        self.finish(now, &mut out);
        out
    }

    /// What every entry point ends with: policy changes, the side's status and whatever
    /// the car's windows allow.
    fn finish(&mut self, now: Duration, out: &mut Vec<Action>) {
        self.release_synced(now, out);
        if let Some(bytes) = self.large_frame.take()
            && self
                .large_frame_reported
                .is_none_or(|at| now.saturating_sub(at) >= LARGE_FRAME_EVERY)
        {
            self.large_frame_reported = Some(now);
            out.push(Action::Event(AgentEvent::LargeFrame { bytes }));
        }
        let allowed = self.policy.mirror_allowed(now);
        if self.allowed != Some(allowed) {
            self.allowed = Some(allowed);
            self.mirror_input(MirrorInput::Allowed(allowed), now, out);
        }
        self.send_status(now, out);
        out.extend(to_car(self.car.drain(now_us(now))));
    }

    /// The role of a channel the car offered.
    pub fn channel_role(&self, channel: u8) -> Option<ChannelRole> {
        self.roles.get(&channel).copied()
    }

    fn channel(&self, role: ChannelRole) -> Option<u8> {
        self.roles
            .iter()
            .find_map(|(&channel, &r)| (r == role).then_some(channel))
    }

    // The car.

    fn car_events(&mut self, events: Vec<CarEvent>, now: Duration, out: &mut Vec<Action>) {
        for event in events {
            match event {
                CarEvent::Send(m) => out.push(Action::ToCar(m)),
                CarEvent::Discovered(sdr) => self.discovered(&sdr, out),
                CarEvent::VideoReady(video) => self.video_ready(video, now, out),
                CarEvent::VideoFocus { projected } => self.car_focus(projected, now, out),
                CarEvent::AudioReady { channel } => {
                    // A new CONFIG stopped a stream someone is playing: start it again.
                    if self.phone_audio.contains(&channel) || self.side_owns(channel) {
                        out.extend(to_car(self.car.start_audio(channel)));
                    }
                }
                CarEvent::Sensors(batch) => self.car_sensors(&batch, now, out),
                CarEvent::Input(report) => {
                    let (reports, gesture) = self.gestures.on_input(report, now);
                    for report in reports {
                        self.route_input(report, now, out);
                    }
                    if let Some(gesture) = gesture {
                        self.gesture(gesture, now, out);
                    }
                }
                CarEvent::ForPhone(m) => match self.phone {
                    Some(_) => out.push(Action::ToPhone(m)),
                    None => tracing::debug!(channel = m.channel, id = m.id, "no phone for it"),
                },
                CarEvent::ByeBye => {
                    self.car_ended = true;
                    if let Some(phone) = self.phone.as_mut() {
                        out.extend(to_phone(phone.start_byebye()));
                    }
                }
                CarEvent::Error {
                    channel,
                    id,
                    reason,
                } => out.push(error(Peer::Car, channel, id, reason)),
            }
        }
    }

    fn discovered(&mut self, sdr: &aap::ServiceDiscoveryResponse, out: &mut Vec<Action>) {
        self.roles = classify(sdr);
        if let Some((width, height)) = self.car.touch_size() {
            self.gestures.set_touch_size(width, height);
        }
        let codec = self
            .channel(ChannelRole::Video)
            .and_then(|channel| media_sink(sdr, channel))
            .and_then(|sink| sink.available_type);
        if let Some(codec) = codec.filter(|&c| c != H264) {
            self.h264 = false;
            let reason = format!(
                "the car's video sink takes codec {codec}: no key screens or mirror, only H.264"
            );
            out.push(error(
                Peer::Car,
                CONTROL_CHANNEL,
                SERVICE_DISCOVERY_RESPONSE,
                reason,
            ));
        }
    }

    fn video_ready(&mut self, video: VideoParams, now: Duration, out: &mut Vec<Action>) {
        self.projected = true;
        out.push(Action::Event(AgentEvent::CarReady {
            width: video.width,
            height: video.height,
            fps: video.fps,
        }));
        self.sync_phone_focus(out);
        self.feed_phone_sdr(now, out);
        self.welcome(now, out);
        // A new stream on the car: whatever is shown starts over with its configuration.
        self.source = Source::None;
        self.player = None;
        self.update_source(now, out);
    }

    fn car_focus(&mut self, projected: bool, now: Duration, out: &mut Vec<Action>) {
        self.projected = projected;
        self.watch_video(now);
        if projected && self.mirror.mode() == Mode::Mirror {
            self.send_side(SideMsg::Control(ControlCode::RequestKeyframe), out);
        }
        self.sync_phone_focus(out);
        self.update_source(now, out);
    }

    /// The policy and the phone get every batch: the phone always sees the car's real
    /// values, passenger mode or not.
    fn car_sensors(&mut self, batch: &aap::SensorBatch, now: Duration, out: &mut Vec<Action>) {
        self.policy.on_car_sensors(batch, now);
        keep_latest(&mut self.sensors, batch);
        if let Some(phone) = self.phone.as_mut() {
            out.extend(to_phone(phone.sensor_batch(batch)));
        }
        if let Some(night) = batch.night_mode_data.last().and_then(|n| n.night_mode) {
            self.set_night(night, now, out);
        }
    }

    fn set_night(&mut self, night: bool, now: Duration, out: &mut Vec<Action>) {
        if night == self.night {
            return;
        }
        let old = self.night;
        self.night = night;
        // A screen on show changes to its night (or day) variant if there is one.
        if let (Source::Screen(kind), Some(video)) = (self.source, self.car.video()) {
            let (w, h) = (video.width, video.height);
            let before = self.screens.get(kind, w, h, old).map(std::ptr::from_ref);
            let after = self.screens.get(kind, w, h, night).map(std::ptr::from_ref);
            if before != after {
                self.source = Source::None;
                self.update_source(now, out);
            }
        }
    }

    /// Delivered car input: to the phone in Normal, to the side in Mirror, nowhere while
    /// paused. Touches go out in the video's pixels.
    fn route_input(&mut self, report: aap::InputReport, now: Duration, out: &mut Vec<Action>) {
        // The phone and the side work in the video's pixels, not the car's touchscreen's.
        let report = self.car.touch_for_video(report);
        if self.home.is_some() {
            self.home_touch(&report, now, out);
            return;
        }
        match self.mirror.mode() {
            Mode::Normal => {
                if let (Some(_), Some(channel)) = (&self.phone, self.channel(ChannelRole::Input)) {
                    out.push(Action::ToPhone(Message::proto(
                        channel,
                        INPUT_REPORT,
                        &report,
                    )));
                }
            }
            Mode::Mirror => {
                for msg in side_input(&report) {
                    self.send_side(msg, out);
                }
            }
            Mode::PausedDriving => {}
        }
    }

    // The key's home screen.

    /// The home screen offers the phone's apps: the companion is ready and video is allowed.
    fn phone_apps_offered(&self) -> bool {
        self.allowed == Some(true)
            && self
                .side
                .as_ref()
                .is_some_and(|s| s.link == SideLink::Welcomed)
    }

    fn home_kind(&self) -> ScreenKind {
        if self.phone_apps_offered() {
            ScreenKind::Home
        } else {
            ScreenKind::HomeAaOnly
        }
    }

    /// Shows the home screen over Android Auto (ending the mirror if it runs).
    fn open_home(&mut self, now: Duration, out: &mut Vec<Action>) {
        if self.phone.is_none() || !self.has_screen(ScreenKind::Home) || !self.own_screens() {
            return;
        }
        self.home = Some(HomeShown {
            since: now,
            pressed: None,
        });
        tracing::info!(
            phone_apps = self.phone_apps_offered(),
            "the key's home screen opens"
        );
        self.home_offered = true;
        if self.mirror.mode() != Mode::Normal {
            self.mirror_input(MirrorInput::Stop, now, out);
        }
        self.sync_phone_focus(out);
        self.update_source(now, out);
    }

    fn close_home(&mut self, now: Duration, out: &mut Vec<Action>) {
        if self.home.take().is_some() {
            tracing::info!("the key's home screen closes");
            self.sync_phone_focus(out);
            self.update_source(now, out);
        }
    }

    /// A tile reacts when the finger lifts on the tile it went down on.
    fn home_touch(&mut self, report: &aap::InputReport, now: Duration, out: &mut Vec<Action>) {
        use aap::PointerAction as A;
        let (Some(touch), Some(video)) = (&report.touch_event, self.car.video()) else {
            return;
        };
        let index = touch.action_index.unwrap_or(0) as usize;
        let Some(p) = touch.pointer_data.get(index).or(touch.pointer_data.first()) else {
            return;
        };
        let tile = home::tile_at(p.x, p.y, video.width, video.height);
        let Some(shown) = self.home.as_mut() else {
            return;
        };
        match touch.action.and_then(|a| A::try_from(a).ok()) {
            Some(A::ActionDown) => shown.pressed = tile,
            Some(A::ActionUp) => {
                if let Some(chosen) = shown.pressed.take().filter(|t| Some(*t) == tile) {
                    self.choose(chosen, now, out);
                }
            }
            _ => {}
        }
    }

    fn choose(&mut self, tile: Tile, now: Duration, out: &mut Vec<Action>) {
        match tile {
            Tile::AndroidAuto => self.close_home(now, out),
            Tile::PhoneApps if self.phone_apps_offered() => {
                self.home = None;
                self.mirror_input(MirrorInput::Start, now, out);
            }
            // Greyed out: the tap does nothing.
            Tile::PhoneApps => {}
        }
    }

    /// The reserved gestures: with a home screen, the corner opens or closes it; the Home key
    /// held always leads back to Android Auto.
    fn gesture(&mut self, gesture: Gesture, now: Duration, out: &mut Vec<Action>) {
        let home = self.has_screen(ScreenKind::Home) && self.side.is_some() && self.own_screens();
        tracing::info!(?gesture, home_screen = home, "reserved gesture");
        match gesture {
            Gesture::CornerHold if home => {
                if self.home.is_some() {
                    self.close_home(now, out);
                } else {
                    self.open_home(now, out);
                }
            }
            Gesture::HomeHold if self.home.is_some() => self.close_home(now, out),
            g => self.mirror_input(MirrorInput::Gesture(g), now, out),
        }
    }

    // The phone.

    fn phone_events(&mut self, events: Vec<PhoneEvent>, now: Duration, out: &mut Vec<Action>) {
        for event in events {
            match event {
                PhoneEvent::Send(m) => out.push(Action::ToPhone(m)),
                PhoneEvent::Hello { device_name } => {
                    out.push(Action::Event(AgentEvent::PhoneConnected { device_name }));
                    if !self.home_offered && self.phone_apps_ready() {
                        self.open_home(now, out);
                    }
                }
                // The switch to the phone waits for its codec configuration.
                PhoneEvent::VideoStarted => self.watch_video(now),
                PhoneEvent::VideoUnit(mut unit) => {
                    if !self.h264 && !unit.codec_config {
                        // Keyframes of other codecs are not recognised: never wait for one.
                        unit.keyframe = true;
                    }
                    if unit.codec_config {
                        self.phone_config = Some(unit.data.clone());
                    }
                    self.source_unit(Source::Phone, unit, now, out);
                }
                PhoneEvent::VideoStopped => {
                    self.phone_config = None;
                    self.update_source(now, out);
                }
                PhoneEvent::AudioStarted { channel } => {
                    self.phone_audio.insert(channel);
                    if !self.side_owns(channel) {
                        out.extend(to_car(self.car.start_audio(channel)));
                    }
                }
                // Dropped (the phone side acknowledged it) while side audio owns the channel.
                PhoneEvent::AudioUnit {
                    channel,
                    unit,
                    timestamp_us,
                } => {
                    let media = self.channel(MEDIA_AUDIO) == Some(channel);
                    if media {
                        self.sync.audio(timestamp_us, now);
                        if self.side.is_some() && !self.media_logs.sound_reported {
                            self.media_logs.sound_reported = true;
                            tracing::info!(
                                timestamps = timestamp_us.is_some(),
                                "phone media sound for the mirror's sync"
                            );
                        }
                    }
                    if media && log_due(&mut self.media_logs.phone_audio, now) {
                        tracing::debug!(
                            ?timestamp_us,
                            now_us = now.as_micros(),
                            "phone media audio"
                        );
                    }
                    if !self.side_owns(channel) {
                        self.car.push_media(channel, unit);
                    }
                }
                PhoneEvent::AudioStopped { channel } => {
                    self.phone_audio.remove(&channel);
                    if !self.side_owns(channel) {
                        out.extend(to_car(self.car.stop_audio(channel)));
                    }
                }
                PhoneEvent::OpenOnCar(channel) => {
                    for event in self.car.open_for_phone(channel) {
                        match event {
                            CarEvent::Send(m) => out.push(Action::ToCar(m)),
                            CarEvent::Error {
                                channel,
                                id,
                                reason,
                            } => out.push(error(Peer::Phone, channel, id, reason)),
                            _ => {}
                        }
                    }
                }
                PhoneEvent::ForCar(m) => {
                    let core = m.channel != CONTROL_CHANNEL
                        && self.roles.get(&m.channel).is_some_and(|r| r.is_core());
                    if core {
                        // The agent's own car session owns this channel (a phone's close
                        // must not close the agent's stream).
                        tracing::debug!(channel = m.channel, id = m.id, "phone message dropped");
                    } else {
                        out.push(Action::ToCar(m));
                    }
                }
                PhoneEvent::SensorsWanted(sensor_type) => {
                    let cached = filter_batch(&self.sensors, &BTreeSet::from([sensor_type]));
                    if let Some(phone) = self.phone.as_mut() {
                        out.extend(to_phone(phone.sensor_batch(&cached)));
                    }
                }
                PhoneEvent::VideoFocusRequest { projected } => {
                    self.phone_focus_request(projected, out);
                }
                PhoneEvent::ByeBye => {
                    out.push(Action::EndPhone);
                    self.drop_phone(now, out);
                }
                PhoneEvent::Error {
                    channel,
                    id,
                    reason,
                } => out.push(error(Peer::Phone, channel, id, reason)),
            }
        }
    }

    /// Answers the phone's discovery once the car's response and video configuration are
    /// known (the phone's request is held until then). The phone sees the car with only the
    /// started video configuration (index 0) and a touchscreen of its size.
    fn feed_phone_sdr(&mut self, now: Duration, out: &mut Vec<Action>) {
        let (Some(phone), Some(sdr)) = (self.phone.as_mut(), self.car.sdr_for_phone()) else {
            return;
        };
        let events = phone.set_car_sdr(&sdr, 0);
        self.phone_events(events, now, out);
    }

    /// The phone asks for the car's screen or gives it up. In Normal the car decides: the
    /// request becomes the agent's own toward the car, whose notification reaches the phone
    /// through [`Agent::car_focus`]. In Mirror or paused the phone's screen is not on the car
    /// and the agent answers with the focus it gave the phone.
    fn phone_focus_request(&mut self, projected: bool, out: &mut Vec<Action>) {
        if self.mirror.mode() == Mode::Normal {
            let request = self.car.video_focus_request(projected);
            if !request.is_empty() {
                out.extend(to_car(request));
                return;
            }
        }
        if let Some(phone) = self.phone.as_ref() {
            out.extend(to_phone(phone.answer_focus_request()));
        }
    }

    /// The phone has the focus only in Normal while the car shows the projection.
    /// The phone's Android Auto has the video focus only while the car shows it: it pauses its
    /// video under the mirror and the home screen, and sends a full frame when it gets the
    /// focus back (without one the car could not show its picture again).
    fn sync_phone_focus(&mut self, out: &mut Vec<Action>) {
        let mode = self.mirror.mode();
        let kept = self.keep_phone_drawing && mode == Mode::Mirror;
        let want = (mode == Mode::Normal || kept) && self.projected && self.home.is_none();
        if let Some(phone) = self.phone.as_mut()
            && self.phone_focus != want
        {
            self.phone_focus = want;
            out.extend(to_phone(phone.video_focus(want)));
        }
        self.sync_ui_config(out);
    }

    /// Android Auto drawing behind the mirror with its map in a window of the companion's: the
    /// part of its picture the window does not show counts as covered (content insets), so Maps
    /// keeps its cards and buttons where they can be seen. Otherwise the car's own setting.
    fn sync_ui_config(&mut self, out: &mut Vec<Action>) {
        let Some(video) = self.car.video() else {
            return;
        };
        let base = self.car.phone_ui_config();
        let behind = self.mirror.mode() == Mode::Mirror && self.phone_focus;
        let want = match (behind, self.android_auto_view) {
            (true, Some([left, top, right, bottom])) => {
                let (w, h) = (video.width, video.height);
                covered_by(
                    &base,
                    &aap::Insets {
                        left: Some(u32::from(left).min(w)),
                        top: Some(u32::from(top).min(h)),
                        right: Some(w.saturating_sub(u32::from(right))),
                        bottom: Some(h.saturating_sub(u32::from(bottom))),
                    },
                )
            }
            _ => base,
        };
        if self.ui_sent.as_ref().unwrap_or(&base) == &want {
            return;
        }
        let Some(phone) = self.phone.as_ref() else {
            return;
        };
        let messages = phone.ui_config(want);
        if messages.is_empty() {
            return;
        }
        tracing::info!(insets = ?want.content_insets, "Android Auto's covered part");
        out.extend(to_phone(messages));
        self.ui_sent = Some(want);
    }

    fn drop_phone(&mut self, now: Duration, out: &mut Vec<Action>) {
        if self.phone.take().is_none() {
            return;
        }
        self.home = None;
        self.home_offered = false;
        self.phone_ping = None;
        self.phone_config = None;
        for channel in std::mem::take(&mut self.phone_audio) {
            if !self.side_owns(channel) {
                out.extend(to_car(self.car.stop_audio(channel)));
            }
        }
        out.push(Action::Event(AgentEvent::PhoneDisconnected));
        self.sync_gestures();
        self.update_source(now, out);
    }

    // The side channel.

    fn side_message(&mut self, msg: SideMsg, now: Duration, out: &mut Vec<Action>) {
        match msg {
            SideMsg::Video {
                timestamp_us,
                keyframe,
                codec_config,
                data,
            } => {
                if log_due(&mut self.media_logs.side_video, now) {
                    tracing::debug!(timestamp_us, now_us = now.as_micros(), "companion video");
                }
                if codec_config && let Some(side) = self.side.as_mut() {
                    side.config = Some(data.clone());
                }
                let unit = Unit {
                    data,
                    keyframe,
                    codec_config,
                };
                self.sync.video(unit, timestamp_us, now);
                if !self.media_logs.clocks_reported
                    && let Some(shared) = self.sync.clocks()
                {
                    self.media_logs.clocks_reported = true;
                    if shared {
                        tracing::info!(
                            "picture and sound share the phone's clock: the picture follows the sound"
                        );
                    } else {
                        tracing::info!(
                            delay_ms = self.config.av_sync.fallback_delay_ms,
                            "picture and sound are on different clocks: the picture waits a fixed delay while sound plays"
                        );
                    }
                }
                self.release_synced(now, out);
            }
            SideMsg::Audio { pcm } => self.side_pcm(pcm, out),
            SideMsg::Control(ControlCode::StartMirror) => {
                self.mirror_input(MirrorInput::Start, now, out);
            }
            SideMsg::Control(ControlCode::StopMirror) => {
                self.mirror_input(MirrorInput::Stop, now, out);
            }
            SideMsg::Control(ControlCode::KeepAndroidAuto) => {
                self.keep_phone_drawing = true;
                self.sync_phone_focus(out);
            }
            SideMsg::Control(ControlCode::ReleaseAndroidAuto) => {
                self.keep_phone_drawing = false;
                self.sync_phone_focus(out);
            }
            SideMsg::Speed { mm_per_s } => self.policy.on_phone_speed(mm_per_s, now),
            SideMsg::AndroidAutoView {
                left,
                top,
                right,
                bottom,
            } => {
                self.android_auto_view = Some([left, top, right, bottom]);
                self.sync_ui_config(out);
            }
            SideMsg::Touch {
                timestamp_us,
                kind,
                action_index,
                pointers,
            } => self.android_auto_touch(timestamp_us, kind, action_index, &pointers, out),
            SideMsg::Key {
                keycode,
                down,
                longpress,
            } => {
                let report = aap::InputReport {
                    timestamp: u64::try_from(now.as_micros()).unwrap_or(u64::MAX),
                    key_event: Some(aap::KeyEvent {
                        keys: vec![aap::key_event::Key {
                            keycode,
                            down,
                            metastate: 0,
                            longpress: Some(longpress),
                        }],
                    }),
                    ..Default::default()
                };
                self.input_for_android_auto(report, out);
            }
            // Answered for any authenticated side that is not rejected, Welcome or not.
            SideMsg::Ping(value) => out.push(Action::ToSide(SideMsg::Pong(value))),
            SideMsg::Bye => self.drop_side(now, out),
            SideMsg::AreaRequest => {
                let welcomed = self.side.as_mut().is_some_and(|side| {
                    side.wants_area = true;
                    side.link == SideLink::Welcomed
                });
                // Otherwise right after the welcome.
                if welcomed {
                    self.send_area(out);
                }
            }
            _ => tracing::debug!("unexpected side-channel message ignored"),
        }
    }

    /// A touch the companion took on Android Auto's map in its launcher, in the video's pixels:
    /// to the phone as the car's own would go, while Android Auto draws behind the mirror (kept
    /// drawing, with its focus). Otherwise Android Auto is either on show, taking the car's own
    /// touches, or resting with nothing on show to touch.
    fn android_auto_touch(
        &mut self,
        timestamp_us: u64,
        kind: TouchKind,
        action_index: u8,
        pointers: &[Pointer],
        out: &mut Vec<Action>,
    ) {
        let Some(video) = self.car.video() else {
            return;
        };
        let report = aap::InputReport {
            timestamp: timestamp_us,
            touch_event: Some(aap::TouchEvent {
                pointer_data: pointers
                    .iter()
                    .map(|p| aap::touch_event::Pointer {
                        x: p.x.min(video.width.saturating_sub(1)),
                        y: p.y.min(video.height.saturating_sub(1)),
                        pointer_id: p.id,
                    })
                    .collect(),
                action_index: Some(u32::from(action_index)),
                action: Some(pointer_action(kind) as i32),
            }),
            ..Default::default()
        };
        self.input_for_android_auto(report, out);
    }

    /// Input from the companion for Android Auto, to the phone as the car's own would go, while
    /// Android Auto draws behind the mirror (kept drawing, with its focus). Otherwise Android Auto
    /// is either on show, taking the car's own input, or resting with nothing on show.
    fn input_for_android_auto(&mut self, report: aap::InputReport, out: &mut Vec<Action>) {
        let behind = self.mirror.mode() == Mode::Mirror && self.phone_focus;
        let (true, Some(_), Some(channel)) =
            (behind, &self.phone, self.channel(ChannelRole::Input))
        else {
            tracing::debug!("companion input with Android Auto not drawing behind the mirror");
            return;
        };
        out.push(Action::ToPhone(Message::proto(
            channel,
            INPUT_REPORT,
            &report,
        )));
    }

    /// Side audio goes to the car's media channel, only in Mirror.
    fn side_pcm(&mut self, pcm: Vec<u8>, out: &mut Vec<Action>) {
        let Some(channel) = self
            .channel(MEDIA_AUDIO)
            .filter(|_| self.mirror.mode() == Mode::Mirror)
        else {
            return;
        };
        if !self.side_audio {
            self.side_audio = true;
            // Nothing to do if the phone already started the stream.
            out.extend(to_car(self.car.start_audio(channel)));
        }
        let unit = Unit {
            data: pcm,
            keyframe: false,
            codec_config: false,
        };
        self.car.push_media(channel, unit);
    }

    fn side_owns(&self, channel: u8) -> bool {
        self.side_audio && self.channel(MEDIA_AUDIO) == Some(channel)
    }

    /// The media channel goes back to the phone, or stops if the phone is not playing.
    fn release_side_audio(&mut self, out: &mut Vec<Action>) {
        if !std::mem::take(&mut self.side_audio) {
            return;
        }
        if let Some(channel) = self.channel(MEDIA_AUDIO)
            && !self.phone_audio.contains(&channel)
        {
            out.extend(to_car(self.car.stop_audio(channel)));
        }
    }

    /// `Welcome` (or `Reject` for a car the mirror cannot serve) once the car's video is
    /// known; then the side counts as ready for mirroring.
    fn welcome(&mut self, now: Duration, out: &mut Vec<Action>) {
        let offer = self.offer();
        let h264 = self.h264;
        let Some(side) = self.side.as_mut().filter(|s| s.link == SideLink::Waiting) else {
            return;
        };
        if !h264 {
            side.link = SideLink::Rejected;
            let reason = "the car's video codec cannot be mirrored".to_owned();
            out.push(Action::ToSide(SideMsg::Reject { reason }));
            return;
        }
        let Some(offer) = offer else {
            return;
        };
        side.link = SideLink::Welcomed;
        let wants_area = side.wants_area;
        out.push(Action::ToSide(SideMsg::Welcome { offer }));
        if wants_area {
            self.send_area(out);
        }
        self.sync_gestures();
        self.mirror_input(MirrorInput::SideReady(true), now, out);
        if !self.home_offered {
            self.open_home(now, out);
        }
    }

    /// The companion is welcomed (whether or not video is allowed now).
    fn phone_apps_ready(&self) -> bool {
        self.side
            .as_ref()
            .is_some_and(|s| s.link == SideLink::Welcomed)
    }

    fn send_side(&mut self, msg: SideMsg, out: &mut Vec<Action>) {
        if self
            .side
            .as_ref()
            .is_some_and(|s| s.link == SideLink::Welcomed)
        {
            out.push(Action::ToSide(msg));
        }
    }

    /// `Status` whenever the mode, the policy's decision, driving or night changes.
    fn send_status(&mut self, now: Duration, out: &mut Vec<Action>) {
        let status = SideMsg::Status {
            mode: self.mirror.mode(),
            mirror_allowed: self.policy.mirror_allowed(now),
            driving: self.policy.driving(),
            night: self.night,
        };
        if let Some(side) = self.side.as_mut()
            && side.link == SideLink::Welcomed
            && side.status.as_ref() != Some(&status)
        {
            side.status = Some(status.clone());
            out.push(Action::ToSide(status));
        }
    }

    fn drop_side(&mut self, now: Duration, out: &mut Vec<Action>) {
        if self.side.take().is_none() {
            return;
        }
        self.sync.clear();
        self.media_logs.clocks_reported = false;
        self.media_logs.sound_reported = false;
        self.keep_phone_drawing = false;
        self.android_auto_view = None;
        self.sync_gestures();
        self.release_side_audio(out);
        self.mirror_input(MirrorInput::SideReady(false), now, out);
        self.update_source(now, out);
    }

    // Mode and video source.

    /// The reserved gestures only where they can mean something: Home while the car is not
    /// on plain Android Auto, the corner also when a companion could start the mirror. In
    /// plain Android Auto use both reach the phone untouched.
    fn sync_gestures(&mut self) {
        let normal = self.mirror.mode() == Mode::Normal;
        let welcomed = self
            .side
            .as_ref()
            .is_some_and(|s| s.link == SideLink::Welcomed);
        self.gestures.set_home_reserved(!normal);
        self.gestures
            .set_corner_reserved(!normal || (welcomed && self.own_screens()));
    }

    /// The key's own screens may go to the car: always, unless a phone is connected and the
    /// car is to see only its stream ([`AgentConfig::phone_stream_only`]).
    fn own_screens(&self) -> bool {
        !(self.config.phone_stream_only && self.phone.is_some())
    }

    fn mirror_input(&mut self, input: MirrorInput, now: Duration, out: &mut Vec<Action>) {
        let before = self.mirror.mode();
        let outs = self.mirror.on(input);
        let mode = self.mirror.mode();
        if mode != before {
            out.push(Action::Event(AgentEvent::Mode(mode)));
            if mode == Mode::Mirror && before != Mode::PausedDriving {
                self.watch_video(now);
            }
            self.sync_gestures();
            if mode != Mode::Mirror {
                self.release_side_audio(out);
                // Android Auto keeps the layout it has when its picture restarts below: the car's
                // own goes first (and once more a moment later, in case the restart lost it).
                let base = self.car.phone_ui_config();
                let narrowed = self.ui_sent.as_ref().is_some_and(|sent| *sent != base);
                self.sync_ui_config(out);
                if narrowed {
                    self.ui_resend_at = Some(now + UI_RESEND_AFTER);
                }
            }
            // Android Auto kept drawing through the mirror: its picture must restart from a
            // keyframe on the car, which a fresh focus makes the phone send.
            if before == Mode::Mirror
                && mode == Mode::Normal
                && self.keep_phone_drawing
                && self.phone_focus
                && let Some(phone) = self.phone.as_mut()
            {
                out.extend(to_phone(phone.video_focus(false)));
                out.extend(to_phone(phone.video_focus(true)));
            }
            self.sync_phone_focus(out);
        }
        for o in outs {
            match o {
                // The companion's stream must restart from a keyframe; the starting screen shows
                // until it does.
                MirrorOut::EnterMirror | MirrorOut::Resume => {
                    self.side_live = false;
                    self.mirror_waits_since = Some(now);
                    self.send_side(SideMsg::Control(ControlCode::RequestKeyframe), out);
                }
                MirrorOut::LeaveMirror | MirrorOut::Pause => {
                    self.side_live = false;
                    self.mirror_waits_since = None;
                }
            }
        }
        self.update_source(now, out);
    }

    /// What the car should show now. A source needs its codec configuration.
    fn desired_source(&self) -> Source {
        if self.car.video().is_none() || !self.projected {
            return Source::None;
        }
        if self.home.is_some() && self.h264 {
            return Source::Screen(self.home_kind());
        }
        let side_config = self.side.as_ref().is_some_and(|s| s.config.is_some());
        let own = self.own_screens();
        match self.mirror.mode() {
            Mode::Normal if self.phone_config.is_some() => Source::Phone,
            Mode::Normal if self.h264 && own => Source::Screen(ScreenKind::Waiting),
            Mode::Mirror if self.h264 && side_config && self.side_live => Source::Side,
            // Without the starting screen the car keeps Android Auto's last picture.
            Mode::Mirror if self.h264 && own => Source::Screen(ScreenKind::Starting),
            Mode::PausedDriving if self.h264 => Source::Screen(ScreenKind::Paused),
            _ => Source::None,
        }
    }

    fn update_source(&mut self, now: Duration, out: &mut Vec<Action>) {
        let want = self.desired_source();
        if want == self.source {
            return;
        }
        let own = self.own_screens();
        if want == Source::Screen(ScreenKind::Paused)
            && !(own && self.has_screen(ScreenKind::Paused))
        {
            // The mirror's last frame must not stay on the car while driving: leave mirror
            // for Normal, where the phone's Android Auto applies its own restrictions. The
            // switch happens in the nested call.
            if own {
                self.report_missing(ScreenKind::Paused, out);
            }
            self.mirror_input(MirrorInput::Stop, now, out);
            return;
        }
        // Every switch drops what is queued and sends the new source's configuration
        // before its first keyframe.
        self.source = want;
        self.player = None;
        self.pending_config = None;
        self.car.reset_video();
        let config = match want {
            Source::None => None,
            Source::Phone => self.phone_config.clone(),
            Source::Side => self.side.as_ref().and_then(|s| s.config.clone()),
            Source::Screen(kind) => {
                self.start_screen(kind, now, out);
                None
            }
        };
        if let Some(config) = config {
            self.push_video(config_unit(config));
        }
    }

    /// Companion frames whose sound has caught up (or that need not wait) go on.
    fn release_synced(&mut self, now: Duration, out: &mut Vec<Action>) {
        for unit in self.sync.ready(now) {
            self.source_unit(Source::Side, unit, now, out);
        }
    }

    /// A video unit from the phone or the side: queued for the car only while that source
    /// is shown. A switch it causes has already sent its codec configuration.
    fn source_unit(&mut self, from: Source, unit: Unit, now: Duration, out: &mut Vec<Action>) {
        if from == Source::Side
            && unit.keyframe
            && !self.side_live
            && self.mirror.mode() == Mode::Mirror
            && self.side.as_ref().is_some_and(|s| s.config.is_some())
        {
            tracing::info!("the companion's picture is on the car");
            self.side_live = true;
            self.mirror_waits_since = None;
        }
        let before = self.source;
        self.update_source(now, out);
        let sent_by_switch = before != from && unit.codec_config;
        if self.source == from && !sent_by_switch {
            self.push_video(unit);
        }
    }

    /// A codec configuration waits for the keyframe it belongs to, and frames before that
    /// keyframe are dropped (a decoder cannot use them): the car never gets two configurations
    /// in a row (the vendor's firmware never sends that, and some radios drop the key after
    /// it), nor one for a source left before its first frame.
    fn push_video(&mut self, unit: Unit) {
        if unit.codec_config {
            self.pending_config = Some(unit);
            return;
        }
        if self.pending_config.is_some() && !unit.keyframe {
            return;
        }
        let Some(channel) = self.channel(ChannelRole::Video) else {
            return;
        };
        if let Some(config) = self.pending_config.take() {
            self.car.push_media(channel, config);
        }
        let size = unit.data.len();
        if size > LARGE_FRAME {
            self.large_frame = Some(self.large_frame.unwrap_or(0).max(size as u32));
        }
        let outcome = self.car.push_media(channel, unit);
        self.video_seen.count(outcome, size);
    }

    /// Reports the car's video every second for [`VIDEO_REPORTS_FOR`] from `now`: a change
    /// during the reports extends them.
    fn watch_video(&mut self, now: Duration) {
        let until = now + VIDEO_REPORTS_FOR;
        match self.video_reports.as_mut() {
            Some((reports_until, _)) => *reports_until = until,
            None => {
                self.video_seen = VideoSeen::default();
                self.video_reports = Some((until, now + Duration::from_secs(1)));
            }
        }
    }

    /// A screen of this kind exists for the car's video size.
    fn has_screen(&self, kind: ScreenKind) -> bool {
        self.car.video().is_some_and(|v| {
            self.screens
                .get(kind, v.width, v.height, self.night)
                .is_some()
        })
    }

    /// Reports a missing screen once per kind and size.
    fn report_missing(&mut self, kind: ScreenKind, out: &mut Vec<Action>) {
        let Some(video) = self.car.video() else {
            return;
        };
        let (width, height) = (video.width, video.height);
        if self.missing.insert((kind, width, height)) {
            let channel = self.channel(ChannelRole::Video).unwrap_or(CONTROL_CHANNEL);
            let reason = format!("no {} screen for {width}x{height}", kind.name());
            out.push(error(Peer::Car, channel, MEDIA_CONFIG, reason));
        }
    }

    fn start_screen(&mut self, kind: ScreenKind, now: Duration, out: &mut Vec<Action>) {
        let Some(video) = self.car.video() else {
            return;
        };
        let Some(screen) = self
            .screens
            .get(kind, video.width, video.height, self.night)
        else {
            self.report_missing(kind, out);
            return;
        };
        let keyframes: Vec<bool> = screen.frames.iter().map(|f| has_idr(f)).collect();
        let config = config_unit(screen.codec_config.clone());
        let first = screen.frames.first().map(|f| frame_unit(f, keyframes[0]));
        let player = Player {
            kind,
            night: self.night,
            keyframes,
            next: 1 % screen.frames.len().max(1),
            due: now + period(screen),
        };
        self.push_video(config);
        if let Some(first) = first {
            self.push_video(first);
            self.player = Some(player);
        }
    }

    /// The next screen frame when it is due: an animation at its frame rate (looping), a
    /// still once per second.
    fn tick_screen(&mut self, now: Duration) {
        let (Some(channel), Some(video)) = (self.channel(ChannelRole::Video), self.car.video())
        else {
            return;
        };
        let Some(player) = self.player.as_mut().filter(|p| now >= p.due) else {
            return;
        };
        let Some(screen) = self
            .screens
            .get(player.kind, video.width, video.height, player.night)
        else {
            return;
        };
        let Some(frame) = screen.frames.get(player.next) else {
            return;
        };
        let keyframe = player.keyframes.get(player.next).copied().unwrap_or(false);
        let outcome = self.car.push_media(channel, frame_unit(frame, keyframe));
        self.video_seen.count(outcome, frame.len());
        player.next = (player.next + 1) % screen.frames.len();
        player.due += period(screen);
        if player.due <= now {
            player.due = now + period(screen);
        }
    }
}
