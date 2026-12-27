// SPDX-License-Identifier: GPL-3.0-or-later
//! The relay: the car talks to the phone's own session. Every message the phone sends goes to
//! the car as it came, in its order, and every message from the car goes back the same way; the
//! key says nothing of its own to the car. A session of the agent's own with the car (its
//! discovery, opens, pings, timestamps and pacing) differs from a phone's in ways a strict radio
//! may object to; the closer the car's link is to a phone's, the less it can.
//!
//! The relay reads along only what it needs: the car's discovery (its channels), the phone's
//! discovery request (its name), the video setup and start (codec, size), the car's video
//! configuration (its window), focus and sensors (driving, night), acknowledgements and the
//! phone's frame timestamps. Forwarded messages are moved, never decoded and encoded again.
//!
//! Full screen replaces only the pictures: the companion's frames go into the phone's stream on
//! the car's video channel ([`VideoSplice`]); the phone loses its focus on its own link, the car
//! sees no setup, focus request or ping. The car's stream stays started meanwhile (the phone's
//! stop and start, answers to the focus it lost and got back, stay on the key): when the car
//! shows a screen of its own (a reverse camera) the key stops and starts it as a phone does, and
//! back to Android Auto the car hears it stopped before the phone's start. Pure state machine:
//! no I/O.

use std::collections::BTreeMap;
use std::time::Duration;

use cardroid_protocol::aap;
use cardroid_protocol::ids::*;
use cardroid_protocol::message::{MediaPayload, Message};
use prost::Message as _;

use crate::agent::{
    Action, AgentEvent, MEDIA_AUDIO, MIRROR_PICTURE_LIMIT, PROFILE_BASELINE, VIDEO_REPORTS_FOR,
    VideoSeen, covered_by, level_idc, media_sink, pointer_action, side_input,
};
use crate::car::{
    ChannelRole, VideoParams, classify, resolution, touch_size_of, touch_to_area, touch_to_video,
    ui_config_of, video_params_of, visible_area,
};
use crate::config::AgentConfig;
use crate::gesture::{Gesture, GestureDetector};
use crate::mirror::{MirrorController, MirrorInput, MirrorOut};
use crate::mode::Mode;
use crate::phone::focus_notification;
use crate::pipe::{MediaPipe, PushOutcome, StreamKind, Unit};
use crate::policy::DrivingPolicy;
use crate::side::{ControlCode, Pointer, SideMsg, StreamOffer, TouchKind};
use crate::splice::VideoSplice;
use crate::sync::AvSync;

/// The companion's frames waiting for the car's window (as the agent's own video queue).
const VIDEO_QUEUE: usize = 8;

/// After full screen, Android Auto's own layout goes once more this much later, in case the
/// restart of its picture lost the first.
const UI_RESEND_AFTER: Duration = Duration::from_secs(1);

/// Full screen that driving ended comes back when the car is parked again within this: a
/// manoeuvre (a reverse into a space) restores it, the end of a drive does not.
const RESUME_WITHIN: Duration = Duration::from_secs(180);

/// The steering wheel's voice and phone buttons (call, end call, search, assist, voice assist
/// and the phone key): Android Auto keeps them during full screen, everything else goes to the
/// companion.
const ANDROID_AUTO_KEYS: [u32; 6] = [5, 6, 84, 219, 231, 65540];

/// The companion's side of the key.
#[derive(Debug, Default)]
struct Side {
    welcomed: bool,
    rejected: bool,
    /// It asked which part of the video the car shows (`AreaRequest`).
    wants_area: bool,
    /// The companion's latest codec configuration.
    config: Option<Vec<u8>>,
    /// The status it got last.
    status: Option<SideMsg>,
}

/// The relay between the phone's session and the car.
#[derive(Debug)]
pub struct Relay {
    config: AgentConfig,
    /// The car link is authenticated: phone messages go straight through.
    car_open: bool,
    /// Phone messages that came before the car link was ready, in their order.
    held: Vec<Message>,
    phone: bool,
    sdr: Option<aap::ServiceDiscoveryResponse>,
    roles: BTreeMap<u8, ChannelRole>,
    video: Option<VideoParams>,
    /// The car's video configurations the phone sees, by the phone's index: the car's index
    /// of each. `None` while the phone sees the car's own list.
    video_map: Option<Vec<u32>>,
    /// The phone's video is H.264 (its setup): only then can the companion's join it.
    h264: bool,
    /// The phone's video session, for the acknowledgements the relay gives it.
    phone_session: Option<i32>,
    /// The car's window on its video channel (`max_unacked`).
    video_window: u32,
    /// The car shows the projection (its latest video focus).
    projected: bool,
    /// The car shows a screen of its own, such as a reverse camera (its latest video focus,
    /// once it sent one): it gets no pictures until it gives the screen back, as from a phone.
    car_screen: bool,
    /// The last start of the video stream the car got (its configuration index), and whether
    /// its stream is started now. A car coming back from its own screen to a stopped stream may
    /// show a notice of its own instead of the picture.
    car_start: Option<aap::Start>,
    car_stream: bool,
    policy: DrivingPolicy,
    allowed: Option<bool>,
    night: bool,
    mirror: MirrorController,
    gestures: GestureDetector,
    side: Option<Side>,
    /// The companion's keyframe reached the car since full screen started.
    side_live: bool,
    /// When full screen started, until the companion's picture.
    mirror_since: Option<Duration>,
    /// When driving ended full screen: it comes back when parked again (see [`RESUME_WITHIN`]).
    driving_ended: Option<Duration>,
    /// The video focus the phone has, last given by the car (relayed) or the relay.
    phone_focus: bool,
    /// The companion wants Android Auto drawing behind full screen (`KeepAndroidAuto`).
    keep_phone: bool,
    /// The part of Android Auto's picture the companion's window shows.
    android_auto_view: Option<[u16; 4]>,
    /// The layout the relay gave the phone last (`None`: the car's own).
    ui_sent: Option<aap::UiConfig>,
    /// Answers the phone owes to the relay's own layout requests: they stay on the key.
    own_ui_requests: u32,
    ui_resend_at: Option<Duration>,
    splice: VideoSplice,
    pipe: MediaPipe,
    sync: AvSync,
    video_seen: VideoSeen,
    /// Until when the car's video is reported each second, and the next report.
    video_reports: Option<(Duration, Duration)>,
    ended: bool,
    phone_gone: bool,
}

impl Relay {
    pub fn new(config: AgentConfig) -> Relay {
        let policy = DrivingPolicy::new(config.video_while_driving);
        let gestures = GestureDetector::new(config.gesture);
        let sync = AvSync::new(config.av_sync);
        Relay {
            config,
            car_open: false,
            held: Vec::new(),
            phone: false,
            sdr: None,
            roles: BTreeMap::new(),
            video: None,
            video_map: None,
            h264: false,
            phone_session: None,
            video_window: 0,
            projected: false,
            car_screen: false,
            car_start: None,
            car_stream: false,
            policy,
            allowed: None,
            night: false,
            mirror: MirrorController::new(),
            gestures,
            side: None,
            side_live: false,
            mirror_since: None,
            driving_ended: None,
            phone_focus: false,
            keep_phone: false,
            android_auto_view: None,
            ui_sent: None,
            own_ui_requests: 0,
            ui_resend_at: None,
            splice: VideoSplice::new(),
            pipe: MediaPipe::new(StreamKind::Video, VIDEO_QUEUE),
            sync,
            video_seen: VideoSeen::default(),
            video_reports: None,
            ended: false,
            phone_gone: false,
        }
    }

    pub fn mode(&self) -> Mode {
        self.mirror.mode()
    }

    /// The video the car shows: its configuration the phone started.
    pub fn video(&self) -> Option<VideoParams> {
        self.video
    }

    /// The role of a channel the car offered.
    pub fn channel_role(&self, channel: u8) -> Option<ChannelRole> {
        self.roles.get(&channel).copied()
    }

    /// A bye-bye crossed and was answered: the driver ends the session.
    pub fn car_ended(&self) -> bool {
        self.ended
    }

    /// The phone's session is gone: the car's, which was the phone's, ends with it.
    pub fn phone_gone(&self) -> bool {
        self.phone_gone
    }

    /// The car link is up: what the phone said meanwhile goes now, in its order.
    pub fn on_car_authenticated(&mut self, _now: Duration) -> Vec<Action> {
        self.car_open = true;
        std::mem::take(&mut self.held)
            .into_iter()
            .map(Action::ToCar)
            .collect()
    }

    pub fn on_car_message(&mut self, msg: Message, now: Duration) -> Vec<Action> {
        let mut out = Vec::new();
        if let Some(msg) = self.read_car(msg, now, &mut out) {
            out.push(Action::ToPhone(msg));
        }
        self.finish(now, &mut out);
        out
    }

    /// A phone's session starts. A second one cannot join the car's session, which was the
    /// first phone's: the session ends.
    pub fn on_phone_authenticated(&mut self, _now: Duration) -> Vec<Action> {
        if std::mem::replace(&mut self.phone, true) {
            self.phone_gone = true;
        }
        Vec::new()
    }

    pub fn on_phone_message(&mut self, msg: Message, now: Duration) -> Vec<Action> {
        let mut out = Vec::new();
        if let Some(msg) = self.read_phone(msg, now, &mut out) {
            if self.car_open {
                out.push(Action::ToCar(msg));
            } else {
                self.held.push(msg);
            }
        }
        self.finish(now, &mut out);
        out
    }

    pub fn on_phone_disconnected(&mut self, _now: Duration) -> Vec<Action> {
        if std::mem::take(&mut self.phone) {
            self.phone_gone = true;
            vec![Action::Event(AgentEvent::PhoneDisconnected)]
        } else {
            Vec::new()
        }
    }

    pub fn on_side_connected(&mut self, now: Duration) -> Vec<Action> {
        let mut out = Vec::new();
        self.drop_side(now, &mut out);
        self.side = Some(Side::default());
        self.welcome(now, &mut out);
        self.finish(now, &mut out);
        out
    }

    pub fn on_side_message(&mut self, msg: SideMsg, now: Duration) -> Vec<Action> {
        let mut out = Vec::new();
        if self.side.as_ref().is_some_and(|s| !s.rejected) {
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

    /// Time passing: gestures held long enough, the companion's picture overdue, the car's
    /// window, the video reports. Nothing for the car of the relay's own.
    pub fn on_tick(&mut self, now: Duration) -> Vec<Action> {
        let mut out = Vec::new();
        if let Some(gesture) = self.gestures.on_tick(now) {
            self.mirror_on(MirrorInput::Gesture(gesture), now, &mut out);
        }
        if self.mode() == Mode::Mirror
            && !self.side_live
            && self
                .mirror_since
                .is_some_and(|since| now.saturating_sub(since) >= MIRROR_PICTURE_LIMIT)
        {
            tracing::warn!(
                limit_s = MIRROR_PICTURE_LIMIT.as_secs(),
                "the companion sent no picture: back to Android Auto"
            );
            self.mirror_on(MirrorInput::Stop, now, &mut out);
        }
        if self.ui_resend_at.is_some_and(|at| now >= at) {
            self.ui_resend_at = None;
            if self.mode() != Mode::Mirror
                && let Some(base) = self.base_ui()
            {
                tracing::info!("Android Auto's own layout once more, after a narrowed full screen");
                self.ui_request(base, &mut out);
            }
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
        self.finish(now, &mut out);
        out
    }

    fn channel(&self, role: ChannelRole) -> Option<u8> {
        self.roles
            .iter()
            .find_map(|(&c, &r)| (r == role).then_some(c))
    }

    /// The car's message, read along; `None` when it stays on the key (an acknowledgement of
    /// the companion's frames, focus and touches during full screen).
    fn read_car(
        &mut self,
        mut msg: Message,
        now: Duration,
        out: &mut Vec<Action>,
    ) -> Option<Message> {
        if msg.control && msg.channel != CONTROL_CHANNEL {
            return Some(msg);
        }
        let full_screen = self.mode() == Mode::Mirror;
        match (msg.channel, msg.id) {
            (CONTROL_CHANNEL, SERVICE_DISCOVERY_RESPONSE) => {
                if let Ok(sdr) = aap::ServiceDiscoveryResponse::decode(&msg.body[..]) {
                    self.roles = classify(&sdr);
                    if let Some((w, h)) = touch_size_of(&sdr) {
                        self.gestures.set_touch_size(w, h);
                    }
                    if let Some(capped) = self.cap_video(&sdr) {
                        msg.body = capped.encode_to_vec();
                    }
                    self.sdr = Some(sdr);
                }
            }
            (CONTROL_CHANNEL, BYEBYE_RESPONSE) => self.ended = true,
            (c, id) => match self.roles.get(&c) {
                Some(ChannelRole::Video) => match id {
                    MEDIA_CONFIG => self.car_video_config(&mut msg),
                    VIDEO_FOCUS_NOTIFICATION => {
                        if let Ok(n) = aap::VideoFocusNotification::decode(&msg.body[..]) {
                            use aap::VideoFocusMode as F;
                            self.projected = matches!(
                                n.focus.and_then(|f| F::try_from(f).ok()),
                                Some(F::VideoFocusProjected | F::VideoFocusProjectedNoInputFocus)
                            );
                            self.car_screen = !self.projected;
                        }
                        self.watch_video(now);
                        if !full_screen {
                            self.phone_focus = self.projected;
                        } else {
                            // The phone's focus is the relay's to give while full screen.
                            if self.projected {
                                self.start_car_stream(out);
                                self.restart_side_video(out);
                            } else {
                                tracing::info!(
                                    "the car shows its own screen: no pictures meanwhile"
                                );
                                self.pipe.reset();
                                self.stop_car_stream(out);
                            }
                            return None;
                        }
                    }
                    MEDIA_ACK => return self.car_ack(msg),
                    _ => {}
                },
                Some(ChannelRole::Input) if id == INPUT_REPORT && full_screen => {
                    if let Ok(report) = aap::InputReport::decode(&msg.body[..]) {
                        self.full_screen_input(report, now, out);
                    }
                    return None;
                }
                Some(ChannelRole::Input) if id == INPUT_REPORT && self.video_map.is_some() => {
                    self.capped_touch(&mut msg);
                }
                Some(ChannelRole::Sensor) if id == SENSOR_BATCH => {
                    if let Ok(batch) = aap::SensorBatch::decode(&msg.body[..]) {
                        self.policy.on_car_sensors(&batch, now);
                        if let Some(night) = batch.night_mode_data.last().and_then(|n| n.night_mode)
                        {
                            self.night = night;
                        }
                    }
                }
                _ => {}
            },
        }
        Some(msg)
    }

    /// A car touch while the phone draws a smaller video than the car's touchscreen (the cap
    /// left it fewer sizes): moved into the video's pixels, which Android Auto takes touches in.
    /// The only change the relay makes to the car's input, and only with a capped video.
    fn capped_touch(&self, msg: &mut Message) {
        let (Some(touch), Some(video)) = (self.sdr.as_ref().and_then(touch_size_of), self.video)
        else {
            return;
        };
        if touch == (video.width, video.height) {
            return;
        }
        if let Ok(report) = aap::InputReport::decode(&msg.body[..]) {
            msg.body = touch_to_video(report, touch, (video.width, video.height)).encode_to_vec();
        }
    }

    /// The car's video configuration: its window, and its accepted indices in the phone's list.
    fn car_video_config(&mut self, msg: &mut Message) {
        let Ok(mut cfg) = aap::Config::decode(&msg.body[..]) else {
            return;
        };
        self.video_window = cfg.max_unacked.unwrap_or(0);
        if let Some(map) = &self.video_map {
            cfg.configuration_indices = cfg
                .configuration_indices
                .iter()
                .filter_map(|car| map.iter().position(|c| c == car))
                .filter_map(|i| u32::try_from(i).ok())
                .collect();
            msg.body = cfg.encode_to_vec();
        }
    }

    /// The car acknowledged video: the phone gets its share (the car's own message when it is
    /// all the phone's), the companion's frames free the window.
    fn car_ack(&mut self, mut msg: Message) -> Option<Message> {
        let Ok(mut ack) = aap::Ack::decode(&msg.body[..]) else {
            return Some(msg);
        };
        let count = ack.ack.unwrap_or(1);
        let agent_before = self.splice.agent_in_flight();
        let phone = self.splice.on_car_ack(count);
        self.pipe
            .on_ack(agent_before.saturating_sub(self.splice.agent_in_flight()));
        if phone == count {
            return Some(msg);
        }
        if phone == 0 {
            return None;
        }
        ack.ack = Some(phone);
        msg.body = ack.encode_to_vec();
        Some(msg)
    }

    /// A car touch or key while full screen: the voice and phone buttons to Android Auto
    /// ([`ANDROID_AUTO_KEYS`]), gestures next, the rest to the companion in the video's pixels.
    fn full_screen_input(
        &mut self,
        mut report: aap::InputReport,
        now: Duration,
        out: &mut Vec<Action>,
    ) {
        if let Some(event) = report.key_event.as_mut() {
            let (android_auto, rest): (Vec<_>, Vec<_>) = event
                .keys
                .drain(..)
                .partition(|k| ANDROID_AUTO_KEYS.contains(&k.keycode));
            event.keys = rest;
            if event.keys.is_empty() {
                report.key_event = None;
            }
            if !android_auto.is_empty() {
                self.keys_for_android_auto(report.timestamp, android_auto, out);
            }
            let nothing_else = aap::InputReport {
                timestamp: report.timestamp,
                ..Default::default()
            };
            if report == nothing_else {
                return;
            }
        }
        let (reports, gesture) = self.gestures.on_input(report, now);
        let touch = self.sdr.as_ref().and_then(touch_size_of);
        for report in reports {
            let report = match (touch, self.video, self.area()) {
                (Some(t), Some(v), Some(area)) => {
                    touch_to_area(report, t, (v.width, v.height), area)
                }
                _ => report,
            };
            for msg in side_input(&report) {
                self.send_side(msg, out);
            }
        }
        if let Some(gesture) = gesture {
            self.gesture(gesture, now, out);
        }
    }

    /// Car keys Android Auto keeps during full screen, as the car's own: it starts the
    /// assistant and answers or ends calls as without full screen.
    fn keys_for_android_auto(
        &mut self,
        timestamp: u64,
        keys: Vec<aap::key_event::Key>,
        out: &mut Vec<Action>,
    ) {
        let (true, Some(channel)) = (self.phone, self.channel(ChannelRole::Input)) else {
            return;
        };
        let report = aap::InputReport {
            timestamp,
            key_event: Some(aap::KeyEvent { keys }),
            ..Default::default()
        };
        out.push(Action::ToPhone(Message::proto(
            channel,
            INPUT_REPORT,
            &report,
        )));
    }

    fn gesture(&mut self, gesture: Gesture, now: Duration, out: &mut Vec<Action>) {
        tracing::info!(?gesture, "reserved gesture");
        self.mirror_on(MirrorInput::Gesture(gesture), now, out);
    }

    /// The car's discovery as the phone should see it when the car offers several video sizes:
    /// only those within [`AgentConfig::max_video_lines`] (none within: the smallest), in the
    /// car's order. `None` when nothing is left out: the car's own bytes then go to the phone.
    fn cap_video(
        &mut self,
        sdr: &aap::ServiceDiscoveryResponse,
    ) -> Option<aap::ServiceDiscoveryResponse> {
        self.video_map = None;
        let video = self.channel(ChannelRole::Video)?;
        let configs = &sdr
            .services
            .iter()
            .find(|s| s.id == i32::from(video))?
            .media_sink_service
            .as_ref()?
            .video_configs;
        let lines: Vec<(u32, u32)> = (0u32..)
            .zip(configs)
            .filter_map(|(i, c)| {
                let (w, h) = resolution(c.codec_resolution?)?;
                Some((i, w.min(h)))
            })
            .collect();
        let mut keep: Vec<u32> = lines
            .iter()
            .filter(|&&(_, l)| l <= self.config.max_video_lines)
            .map(|&(i, _)| i)
            .collect();
        if keep.is_empty() {
            keep.extend(lines.iter().min_by_key(|&&(_, l)| l).map(|&(i, _)| i));
        }
        if keep.is_empty() || keep.len() == configs.len() {
            return None;
        }
        let mut capped = sdr.clone();
        let sink = capped
            .services
            .iter_mut()
            .find(|s| s.id == i32::from(video))?
            .media_sink_service
            .as_mut()?;
        sink.video_configs = keep
            .iter()
            .filter_map(|&i| configs.get(i as usize).cloned())
            .collect();
        // Android Auto takes a touch as a pixel of the picture it draws: the phone hears of a
        // touchscreen of the first size left, and the car's touches are moved into the video's
        // pixels (capped_touch).
        let first = sink
            .video_configs
            .first()
            .and_then(|c| resolution(c.codec_resolution?));
        if let Some((w, h)) = first {
            for screen in capped
                .services
                .iter_mut()
                .filter_map(|s| s.input_source_service.as_mut())
                .flat_map(|i| i.touchscreen.iter_mut())
            {
                screen.width = i32::try_from(w).unwrap_or(screen.width);
                screen.height = i32::try_from(h).unwrap_or(screen.height);
            }
        }
        self.video_map = Some(keep);
        Some(capped)
    }

    /// The phone's message, read along; `None` when it stays on the key (its video while the
    /// car shows the companion's).
    fn read_phone(
        &mut self,
        mut msg: Message,
        now: Duration,
        out: &mut Vec<Action>,
    ) -> Option<Message> {
        if msg.control && msg.channel != CONTROL_CHANNEL {
            return Some(msg);
        }
        let full_screen = self.mode() == Mode::Mirror;
        match (msg.channel, msg.id) {
            (CONTROL_CHANNEL, SERVICE_DISCOVERY_REQUEST) => {
                let device_name = aap::ServiceDiscoveryRequest::decode(&msg.body[..])
                    .ok()
                    .and_then(|r| r.device_name)
                    .unwrap_or_default();
                out.push(Action::Event(AgentEvent::PhoneConnected { device_name }));
            }
            (CONTROL_CHANNEL, BYEBYE_RESPONSE) => self.ended = true,
            (c, id) => match self.roles.get(&c) {
                Some(ChannelRole::Video) => match id {
                    MEDIA_SETUP => {
                        self.h264 = aap::Setup::decode(&msg.body[..]).is_ok_and(|s| {
                            s.r#type == aap::MediaCodecType::MediaCodecVideoH264Bp as i32
                        });
                    }
                    MEDIA_START => {
                        self.phone_video_start(&mut msg, now, out);
                        if full_screen {
                            // The car's stream carries the companion's pictures.
                            return None;
                        }
                        // A stream that went on through full screen stops first, as a phone's
                        // does before it starts again.
                        self.stop_car_stream(out);
                        self.car_start = aap::Start::decode(&msg.body[..]).ok();
                        self.car_stream = self.car_start.is_some();
                    }
                    MEDIA_STOP => {
                        if full_screen {
                            // The phone lost its focus to full screen: the car's stream goes on.
                            return None;
                        }
                        self.car_stream = false;
                    }
                    MEDIA_DATA => {
                        let ts = msg.body.first_chunk::<8>().map(|b| u64::from_be_bytes(*b));
                        if full_screen {
                            if let Some(ts) = ts {
                                self.splice.phone_clock(ts, now);
                            }
                            self.ack_phone(c, out);
                            return None;
                        }
                        if let Some(ts) = ts {
                            self.splice.phone_frame(ts, now);
                        }
                        let size = msg.body.len().saturating_sub(8);
                        self.video_seen.count(PushOutcome::Queued, size);
                    }
                    MEDIA_CODEC_CONFIG => {
                        if full_screen {
                            self.ack_phone(c, out);
                            return None;
                        }
                        self.splice.phone_config(&msg.body);
                    }
                    UPDATE_UI_CONFIG_REPLY if self.own_ui_requests > 0 => {
                        // The answer to the relay's own layout: the car never asked.
                        self.own_ui_requests -= 1;
                        return None;
                    }
                    _ => {}
                },
                Some(ChannelRole::Audio(kind))
                    if id == MEDIA_DATA && ChannelRole::Audio(*kind) == MEDIA_AUDIO =>
                {
                    let ts = msg.body.first_chunk::<8>().map(|b| u64::from_be_bytes(*b));
                    self.sync.audio(ts, now);
                }
                _ => {}
            },
        }
        Some(msg)
    }

    /// The phone starts its video: the size the car shows, its index in the car's list.
    fn phone_video_start(&mut self, msg: &mut Message, now: Duration, out: &mut Vec<Action>) {
        let (Ok(mut start), Some(sdr)) = (aap::Start::decode(&msg.body[..]), self.sdr.as_ref())
        else {
            return;
        };
        self.phone_session = Some(start.session_id);
        if let Some(&car) = self
            .video_map
            .as_ref()
            .and_then(|map| map.get(start.configuration_index as usize))
        {
            start.configuration_index = car;
            msg.body = start.encode_to_vec();
        }
        if let Ok(video) = video_params_of(sdr, msg.channel, start.configuration_index)
            && self.video != Some(video)
        {
            self.video = Some(video);
            out.push(Action::Event(AgentEvent::CarReady {
                width: video.width,
                height: video.height,
                fps: video.fps,
            }));
            self.watch_video(now);
            self.welcome(now, out);
        }
    }

    /// The relay acknowledges a phone frame the car will not get (full screen).
    fn ack_phone(&self, channel: u8, out: &mut Vec<Action>) {
        let ack = aap::Ack {
            session_id: self.phone_session.unwrap_or(0),
            ack: Some(1),
            receive_timestamp_ns: Vec::new(),
        };
        out.push(Action::ToPhone(Message::proto(channel, MEDIA_ACK, &ack)));
    }

    fn side_message(&mut self, msg: SideMsg, now: Duration, out: &mut Vec<Action>) {
        match msg {
            SideMsg::Video {
                timestamp_us,
                keyframe,
                codec_config,
                data,
            } => {
                if codec_config && let Some(side) = self.side.as_mut() {
                    side.config = Some(data.clone());
                }
                if self.mode() == Mode::Mirror {
                    let unit = Unit {
                        data,
                        keyframe,
                        codec_config,
                    };
                    self.sync.video(unit, timestamp_us, now);
                }
            }
            SideMsg::Control(ControlCode::StartMirror) => {
                self.mirror_on(MirrorInput::Start, now, out);
            }
            SideMsg::Control(ControlCode::StopMirror) => {
                self.mirror_on(MirrorInput::Stop, now, out);
            }
            SideMsg::Control(ControlCode::KeepAndroidAuto) => {
                self.keep_phone = true;
                if self.mode() == Mode::Mirror && !self.phone_focus && self.projected {
                    self.phone_focus(true, out);
                }
                self.sync_ui_config(out);
            }
            SideMsg::Control(ControlCode::ReleaseAndroidAuto) => {
                self.keep_phone = false;
                if self.mode() == Mode::Mirror && self.phone_focus {
                    self.phone_focus(false, out);
                }
                self.sync_ui_config(out);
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
            // Answered for any companion that is not rejected, welcomed or not.
            SideMsg::Ping(value) => out.push(Action::ToSide(SideMsg::Pong(value))),
            SideMsg::Bye => self.drop_side(now, out),
            SideMsg::AreaRequest => {
                let welcomed = self.side.as_mut().is_some_and(|side| {
                    side.wants_area = true;
                    side.welcomed
                });
                // Otherwise right after the welcome.
                if welcomed {
                    self.send_area(out);
                }
            }
            SideMsg::Audio { .. } => {
                tracing::debug!("companion sound ignored: Android Auto plays the phone's");
            }
            _ => tracing::debug!("unexpected side-channel message ignored"),
        }
    }

    /// A companion tap for Android Auto drawing behind full screen, in the video's pixels.
    fn android_auto_touch(
        &mut self,
        timestamp_us: u64,
        kind: TouchKind,
        action_index: u8,
        pointers: &[Pointer],
        out: &mut Vec<Action>,
    ) {
        let Some(video) = self.video else {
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

    /// Input from the companion for Android Auto, on the phone's link as the car's own would
    /// go, while Android Auto draws behind full screen; otherwise it is dropped.
    fn input_for_android_auto(&mut self, report: aap::InputReport, out: &mut Vec<Action>) {
        let behind = self.mode() == Mode::Mirror && self.phone_focus;
        let (true, true, Some(channel)) = (behind, self.phone, self.channel(ChannelRole::Input))
        else {
            tracing::debug!("companion input with Android Auto not drawing behind full screen");
            return;
        };
        out.push(Action::ToPhone(Message::proto(
            channel,
            INPUT_REPORT,
            &report,
        )));
    }

    /// The car's own layout for the video the phone started.
    fn base_ui(&self) -> Option<aap::UiConfig> {
        let (sdr, video, channel) = (
            self.sdr.as_ref()?,
            self.video?,
            self.channel(ChannelRole::Video)?,
        );
        Some(ui_config_of(sdr, channel, video.config_index))
    }

    /// The layout Android Auto should have: the car's own, or with the part the companion's
    /// window does not show counted as covered while it draws behind full screen.
    fn sync_ui_config(&mut self, out: &mut Vec<Action>) {
        let (Some(base), Some(video)) = (self.base_ui(), self.video) else {
            return;
        };
        let behind = self.mode() == Mode::Mirror && self.phone_focus;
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
        self.ui_request(want, out);
    }

    /// An `UPDATE_UI_CONFIG_REQUEST` of the relay's own to the phone; its answer stays on the
    /// key.
    fn ui_request(&mut self, ui: aap::UiConfig, out: &mut Vec<Action>) {
        let Some(channel) = self.channel(ChannelRole::Video) else {
            return;
        };
        let request = aap::UpdateUiConfigRequest {
            ui_config: Some(ui),
        };
        out.push(Action::ToPhone(Message::proto(
            channel,
            UPDATE_UI_CONFIG_REQUEST,
            &request,
        )));
        self.own_ui_requests += 1;
        self.ui_sent = Some(ui);
    }

    /// `Welcome` once the car's video is known (a `Reject` when it is not H.264).
    fn welcome(&mut self, now: Duration, out: &mut Vec<Action>) {
        let offer = self.offer();
        let h264 = self.h264;
        let Some(side) = self.side.as_mut().filter(|s| !s.welcomed && !s.rejected) else {
            return;
        };
        let Some(offer) = offer else {
            return;
        };
        if !h264 {
            side.rejected = true;
            let reason = "the car's video codec cannot be mirrored".to_owned();
            out.push(Action::ToSide(SideMsg::Reject { reason }));
            return;
        }
        side.welcomed = true;
        let wants_area = side.wants_area;
        out.push(Action::ToSide(SideMsg::Welcome { offer }));
        if wants_area {
            self.send_area(out);
        }
        self.mirror_on(MirrorInput::SideReady(true), now, out);
    }

    /// The part of the started video the car shows ([`visible_area`]).
    fn area(&self) -> Option<[u32; 4]> {
        let (sdr, video, channel) = (
            self.sdr.as_ref()?,
            self.video?,
            self.channel(ChannelRole::Video)?,
        );
        Some(visible_area(sdr, channel, &video))
    }

    /// `VideoArea` to the companion, which asked for it.
    fn send_area(&mut self, out: &mut Vec<Action>) {
        let Some([left, top, right, bottom]) = self.area() else {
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

    fn offer(&self) -> Option<StreamOffer> {
        let video = self.video?;
        let audio = self
            .channel(MEDIA_AUDIO)
            .zip(self.sdr.as_ref())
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

    fn drop_side(&mut self, now: Duration, out: &mut Vec<Action>) {
        if self.side.take().is_none() {
            return;
        }
        self.sync.clear();
        self.keep_phone = false;
        self.android_auto_view = None;
        self.mirror_on(MirrorInput::SideReady(false), now, out);
    }

    fn send_side(&mut self, msg: SideMsg, out: &mut Vec<Action>) {
        if self.side.as_ref().is_some_and(|s| s.welcomed) {
            out.push(Action::ToSide(msg));
        }
    }

    fn mirror_on(&mut self, input: MirrorInput, now: Duration, out: &mut Vec<Action>) {
        let before = self.mode();
        // Leaving full screen on purpose (or losing the companion) keeps it closed.
        if matches!(
            input,
            MirrorInput::Start
                | MirrorInput::Stop
                | MirrorInput::Gesture(_)
                | MirrorInput::SideReady(false)
        ) {
            self.driving_ended = None;
        }
        for step in self.mirror.on(input) {
            match step {
                MirrorOut::EnterMirror => self.enter_full_screen(now, out),
                MirrorOut::LeaveMirror => self.leave_full_screen(now, out),
                // The key shows none of its own screens: driving ends full screen (no mirror
                // video while driving), and parking again soon brings it back.
                MirrorOut::Pause => {
                    self.mirror_on(MirrorInput::Stop, now, out);
                    self.driving_ended = Some(now);
                }
                MirrorOut::Resume => {}
            }
        }
        if input == MirrorInput::Allowed(true)
            && self.mode() == Mode::Normal
            && let Some(at) = self.driving_ended.take()
            && now.saturating_sub(at) <= RESUME_WITHIN
        {
            tracing::info!("parked again: full screen comes back");
            self.mirror_on(MirrorInput::Start, now, out);
        }
        let after = self.mode();
        if after != before {
            out.push(Action::Event(AgentEvent::Mode(after)));
            self.watch_video(now);
        }
    }

    fn enter_full_screen(&mut self, now: Duration, out: &mut Vec<Action>) {
        self.side_live = false;
        self.mirror_since = Some(now);
        self.pipe.reset();
        self.sync.clear();
        self.gestures.set_home_reserved(true);
        self.gestures.set_corner_reserved(true);
        if !self.keep_phone {
            self.phone_focus(false, out);
        }
        // The pictures go into a started stream, wherever the phone's stood.
        if self.projected {
            self.start_car_stream(out);
        }
        self.sync_ui_config(out);
        self.send_side(SideMsg::Control(ControlCode::RequestKeyframe), out);
    }

    fn leave_full_screen(&mut self, now: Duration, out: &mut Vec<Action>) {
        self.side_live = false;
        self.mirror_since = None;
        self.pipe.reset();
        self.sync.clear();
        self.gestures.set_home_reserved(false);
        self.gestures.set_corner_reserved(false);
        // Android Auto keeps the layout it has when its picture restarts: the car's own goes
        // first (and once more a moment later, in case the restart lost it).
        let narrowed = self.ui_sent.is_some() && self.ui_sent != self.base_ui();
        self.sync_ui_config(out);
        if narrowed {
            self.ui_resend_at = Some(now + UI_RESEND_AFTER);
        }
        if self.projected {
            if self.phone_focus {
                // Android Auto drew behind full screen, its frames kept off the car: a fresh
                // focus makes it start again from a keyframe.
                self.phone_focus(false, out);
            }
            self.phone_focus(true, out);
        }
    }

    /// The car gives the screen back during full screen: as a phone's would, the companion's
    /// stream starts again from its configuration and a keyframe.
    fn restart_side_video(&mut self, out: &mut Vec<Action>) {
        self.pipe.wait_keyframe();
        if let Some(config) = self.side.as_ref().and_then(|s| s.config.clone()) {
            self.splice.agent_config(&config);
            self.pipe.push(Unit {
                data: config,
                keyframe: false,
                codec_config: true,
            });
        }
        self.send_side(SideMsg::Control(ControlCode::RequestKeyframe), out);
    }

    /// The car's video stream stops, as a phone's does when the car takes the screen.
    fn stop_car_stream(&mut self, out: &mut Vec<Action>) {
        if let Some(video) = self.channel(ChannelRole::Video)
            && self.car_stream
        {
            self.car_stream = false;
            out.push(Action::ToCar(Message::raw(video, MEDIA_STOP, Vec::new())));
        }
    }

    /// The car's video stream starts again in its last configuration, a session after the last
    /// one, as a phone's does when it gets the screen back (the pictures follow).
    fn start_car_stream(&mut self, out: &mut Vec<Action>) {
        if self.car_stream {
            return;
        }
        let (Some(video), Some(last)) = (self.channel(ChannelRole::Video), self.car_start) else {
            return;
        };
        let start = aap::Start {
            session_id: last.session_id.saturating_add(1),
            configuration_index: last.configuration_index,
        };
        self.car_start = Some(start);
        self.car_stream = true;
        out.push(Action::ToCar(Message::proto(video, MEDIA_START, &start)));
    }

    /// The phone's video focus, on the phone's link only.
    fn phone_focus(&mut self, projected: bool, out: &mut Vec<Action>) {
        if let Some(video) = self.channel(ChannelRole::Video) {
            self.phone_focus = projected;
            out.push(Action::ToPhone(focus_notification(video, projected, true)));
        }
    }

    /// Reports the car's video every second for [`VIDEO_REPORTS_FOR`] from `now`.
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

    /// What every entry point ends with: the driving policy, the companion's frames the car's
    /// window takes, the companion's status.
    fn finish(&mut self, now: Duration, out: &mut Vec<Action>) {
        let allowed = self.policy.mirror_allowed(now);
        if self.allowed != Some(allowed) {
            self.allowed = Some(allowed);
            self.mirror_on(MirrorInput::Allowed(allowed), now, out);
        }
        if self.mode() == Mode::Mirror {
            self.splice_side_frames(now, out);
        }
        self.send_status(now, out);
    }

    /// The companion's frames, once in sync with the phone's sound, into the car's video
    /// stream as far as its window allows.
    fn splice_side_frames(&mut self, now: Duration, out: &mut Vec<Action>) {
        let Some(video) = self.channel(ChannelRole::Video) else {
            return;
        };
        for unit in self.sync.ready(now) {
            if unit.codec_config {
                if !self.car_screen && self.splice.config_needed(&unit.data) {
                    self.pipe.push(unit);
                }
                continue;
            }
            if self.car_screen {
                // The companion still draws: full screen goes on once the car is back.
                self.side_live |= unit.keyframe;
                continue;
            }
            let (keyframe, size) = (unit.keyframe, unit.data.len());
            let outcome = self.pipe.push(unit);
            if outcome == PushOutcome::Queued {
                self.side_live |= keyframe;
            } else {
                self.video_seen.count(outcome, size);
                self.send_side(SideMsg::Control(ControlCode::RequestKeyframe), out);
            }
        }
        self.pipe.set_window(
            self.video_window
                .saturating_sub(self.splice.phone_in_flight())
                .max(1),
        );
        while let Some(unit) = self.pipe.pop_ready(now) {
            if unit.codec_config {
                out.push(Action::ToCar(Message::raw(
                    video,
                    MEDIA_CODEC_CONFIG,
                    unit.data,
                )));
                continue;
            }
            let ts = self.splice.agent_frame(now);
            self.video_seen.count(PushOutcome::Queued, unit.data.len());
            out.push(Action::ToCar(Message::raw(
                video,
                MEDIA_DATA,
                MediaPayload::encode_data(ts, &unit.data),
            )));
        }
    }

    fn send_status(&mut self, now: Duration, out: &mut Vec<Action>) {
        let status = SideMsg::Status {
            mode: self.mode(),
            mirror_allowed: self.policy.mirror_allowed(now),
            driving: self.policy.driving(),
            night: self.night,
        };
        if let Some(side) = self.side.as_mut()
            && side.welcomed
            && side.status.as_ref() != Some(&status)
        {
            side.status = Some(status.clone());
            out.push(Action::ToSide(status));
        }
    }
}
