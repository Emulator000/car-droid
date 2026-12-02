//! A scripted Android Auto phone for tests.
//!
//! It answers the head unit's version request, runs the TLS server side, asks for service
//! discovery, opens every advertised channel, streams a synthetic H.264 clip (and PCM
//! silence) respecting the head unit's flow control, answers pings, records the input reports
//! and sensor batches it receives, then says bye-bye.

mod certs;
mod h264;

use std::collections::{HashMap, VecDeque};
use std::time::Duration;

use cardroid_protocol::aap;
use cardroid_protocol::ids::*;
use cardroid_protocol::link::{Link, LinkError, LinkEvent};
use cardroid_protocol::message::{MediaPayload, Message};
use cardroid_protocol::tls::{Role, TlsMaterial, TlsSession};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub use certs::test_tls_pair;
pub use h264::synthetic_clip;

/// What the fake phone does.
#[derive(Debug, Clone)]
pub struct Script {
    /// Number of video access units to stream after the codec configuration.
    pub video_frames: usize,
    /// Open the media audio channel and stream 10 packets of silence.
    pub open_audio: bool,
    /// How long to keep listening after streaming before saying bye-bye.
    pub linger: Duration,
    /// Never answer the head unit's bye-bye (to test its timeout).
    pub ignore_byebye: bool,
}

impl Default for Script {
    fn default() -> Self {
        Script {
            video_frames: 10,
            open_audio: true,
            linger: Duration::from_millis(500),
            ignore_byebye: false,
        }
    }
}

/// What the fake phone saw.
#[derive(Debug, Clone, Default)]
pub struct FakeReport {
    /// The head unit's service discovery response.
    pub sdr: aap::ServiceDiscoveryResponse,
    /// Input reports received.
    pub inputs: Vec<aap::InputReport>,
    /// Sensor batches received.
    pub sensor_batches: Vec<aap::SensorBatch>,
    /// Media acknowledgements received.
    pub acks: usize,
}

/// Why the fake phone stopped early.
#[derive(Debug, thiserror::Error)]
pub enum FakePhoneError {
    /// Protocol failure.
    #[error(transparent)]
    Link(#[from] LinkError),
    /// I/O failure.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// The head unit closed the connection before bye-bye.
    #[error("head unit closed the connection")]
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Video,
    MediaAudio,
    Sensor,
    Input,
    Other,
}

/// A media stream the phone sends with flow control.
#[derive(Debug, Default)]
struct Outbound {
    queue: VecDeque<Message>,
    in_flight: u32,
    max_unacked: u32,
    started: bool,
}

impl Outbound {
    fn pump(&mut self, pending: &mut Vec<Message>) {
        while self.in_flight < self.max_unacked.max(1) {
            let Some(m) = self.queue.pop_front() else {
                break;
            };
            self.in_flight += 1;
            pending.push(m);
        }
    }

    fn finished(&self) -> bool {
        self.started && self.queue.is_empty() && self.in_flight == 0
    }
}

struct State {
    script: Script,
    report: FakeReport,
    kinds: HashMap<u8, Kind>,
    video: Outbound,
    audio: Outbound,
    audio_opened: bool,
    pending: Vec<Message>,
    byebye_sent: bool,
    done: bool,
    /// The head unit took the video focus away (its own screen, or the key's mirror): when it
    /// comes back the phone sends a configuration and a keyframe again, as Android Auto does.
    focus_lost: bool,
}

impl State {
    fn streaming_finished(&self) -> bool {
        self.video.finished() && (!self.audio_opened || self.audio.finished())
    }

    fn on_event(&mut self, ev: LinkEvent) -> Result<(), FakePhoneError> {
        match ev {
            LinkEvent::Authenticated => {
                let req = aap::ServiceDiscoveryRequest {
                    device_name: Some("FakePhone".into()),
                    label_text: Some("FakePhone".into()),
                    ..Default::default()
                };
                self.pending
                    .push(Message::proto(0, SERVICE_DISCOVERY_REQUEST, &req));
            }
            LinkEvent::VersionAgreed { .. } => {}
            LinkEvent::Message(m) => self.on_message(&m)?,
        }
        Ok(())
    }

    fn on_message(&mut self, m: &Message) -> Result<(), FakePhoneError> {
        let kind = self.kinds.get(&m.channel).copied().unwrap_or(Kind::Other);
        match (m.channel, m.id) {
            (0, SERVICE_DISCOVERY_RESPONSE) => {
                let sdr: aap::ServiceDiscoveryResponse = m.decode().map_err(LinkError::from)?;
                for s in &sdr.services {
                    let channel = s.id as u8;
                    let kind = match (
                        &s.media_sink_service,
                        &s.sensor_source_service,
                        &s.input_source_service,
                    ) {
                        (Some(ms), _, _) if !ms.video_configs.is_empty() => Kind::Video,
                        (Some(ms), _, _)
                            if ms.audio_type
                                == Some(aap::AudioStreamType::AudioStreamMedia as i32) =>
                        {
                            Kind::MediaAudio
                        }
                        (_, Some(_), _) => Kind::Sensor,
                        (_, _, Some(_)) => Kind::Input,
                        _ => Kind::Other,
                    };
                    self.kinds.insert(channel, kind);
                    let req = aap::ChannelOpenRequest {
                        priority: 0,
                        service_id: s.id,
                    };
                    self.pending
                        .push(Message::proto(channel, CHANNEL_OPEN_REQUEST, &req).control());
                }
                self.report.sdr = sdr;
            }
            (c, CHANNEL_OPEN_RESPONSE) if c != 0 => match kind {
                Kind::Video => self.push_setup(c, aap::MediaCodecType::MediaCodecVideoH264Bp),
                Kind::MediaAudio if self.script.open_audio => {
                    self.audio_opened = true;
                    self.push_setup(c, aap::MediaCodecType::MediaCodecAudioPcm);
                }
                Kind::Sensor => {
                    for t in [
                        aap::SensorType::SensorDrivingStatusData,
                        aap::SensorType::SensorNightMode,
                    ] {
                        let req = aap::SensorRequest {
                            r#type: t as i32,
                            min_update_period: 0,
                        };
                        self.pending.push(Message::proto(c, SENSOR_REQUEST, &req));
                    }
                }
                Kind::Input => {
                    let req = aap::KeyBindingRequest {
                        keycodes: vec![3, 4],
                    };
                    self.pending
                        .push(Message::proto(c, KEY_BINDING_REQUEST, &req));
                }
                _ => {}
            },
            (c, MEDIA_CONFIG) if kind == Kind::Video || kind == Kind::MediaAudio => {
                let cfg: aap::Config = m.decode().map_err(LinkError::from)?;
                let session_id = if kind == Kind::Video { 1 } else { 2 };
                let start = aap::Start {
                    session_id,
                    configuration_index: 0,
                };
                self.pending.push(Message::proto(c, MEDIA_START, &start));
                let out = if kind == Kind::Video {
                    &mut self.video
                } else {
                    &mut self.audio
                };
                out.max_unacked = cfg.max_unacked.unwrap_or(1);
                out.started = true;
                if kind == Kind::Video {
                    let clip = synthetic_clip(1280, 720, self.script.video_frames);
                    out.queue
                        .push_back(Message::raw(c, MEDIA_CODEC_CONFIG, clip[0].clone()));
                    for (i, au) in clip[1..].iter().enumerate() {
                        let ts = i as u64 * 33_333;
                        out.queue.push_back(Message::raw(
                            c,
                            MEDIA_DATA,
                            MediaPayload::encode_data(ts, au),
                        ));
                    }
                } else {
                    for i in 0..10u64 {
                        out.queue.push_back(Message::raw(
                            c,
                            MEDIA_DATA,
                            MediaPayload::encode_data(i * 21_333, &[0u8; 4096]),
                        ));
                    }
                }
                out.pump(&mut self.pending);
            }
            (_, MEDIA_ACK) if kind == Kind::Video || kind == Kind::MediaAudio => {
                let ack: aap::Ack = m.decode().map_err(LinkError::from)?;
                self.report.acks += 1;
                let out = if kind == Kind::Video {
                    &mut self.video
                } else {
                    &mut self.audio
                };
                out.in_flight = out.in_flight.saturating_sub(ack.ack.unwrap_or(1));
                out.pump(&mut self.pending);
            }
            (c, VIDEO_FOCUS_NOTIFICATION) if kind == Kind::Video => {
                let n: aap::VideoFocusNotification = m.decode().map_err(LinkError::from)?;
                let projected = n.focus == Some(aap::VideoFocusMode::VideoFocusProjected as i32);
                if !projected {
                    self.focus_lost = true;
                } else if self.focus_lost && self.video.started {
                    self.focus_lost = false;
                    let clip = synthetic_clip(1280, 720, 1);
                    self.video.queue.push_back(Message::raw(
                        c,
                        MEDIA_CODEC_CONFIG,
                        clip[0].clone(),
                    ));
                    self.video.queue.push_back(Message::raw(
                        c,
                        MEDIA_DATA,
                        MediaPayload::encode_data(0, &clip[1]),
                    ));
                    self.video.pump(&mut self.pending);
                }
            }
            (_, INPUT_REPORT) if kind == Kind::Input => {
                self.report
                    .inputs
                    .push(m.decode().map_err(LinkError::from)?);
            }
            (_, SENSOR_BATCH) if kind == Kind::Sensor => {
                self.report
                    .sensor_batches
                    .push(m.decode().map_err(LinkError::from)?);
            }
            // A head unit (or a key) pings to see the phone is still there: answer, as a
            // real phone does.
            (0, PING_REQUEST) => {
                let req: aap::PingRequest = m.decode().map_err(LinkError::from)?;
                let resp = aap::PingResponse {
                    timestamp: req.timestamp,
                    data: None,
                };
                self.pending.push(Message::proto(0, PING_RESPONSE, &resp));
            }
            (0, BYEBYE_RESPONSE) => self.done = true,
            (0, BYEBYE_REQUEST) if self.script.ignore_byebye => {}
            (0, BYEBYE_REQUEST) => {
                self.pending.push(Message::proto(
                    0,
                    BYEBYE_RESPONSE,
                    &aap::ByeByeResponse::default(),
                ));
                self.done = true;
            }
            _ => {}
        }
        Ok(())
    }

    fn push_setup(&mut self, channel: u8, codec: aap::MediaCodecType) {
        self.pending.push(Message::proto(
            channel,
            MEDIA_SETUP,
            &aap::Setup {
                r#type: codec as i32,
            },
        ));
    }
}

/// The scripted phone.
#[derive(Debug)]
pub struct FakePhone {
    material: TlsMaterial,
    script: Script,
}

impl FakePhone {
    /// A fake phone presenting `material` and following `script`.
    pub fn new(material: TlsMaterial, script: Script) -> FakePhone {
        FakePhone { material, script }
    }

    /// Runs the phone side of a session over `io` until bye-bye.
    ///
    /// # Errors
    /// [`FakePhoneError`] on protocol or I/O failures, or if the head unit disconnects.
    pub async fn run<T: AsyncRead + AsyncWrite + Unpin>(
        self,
        io: T,
    ) -> Result<FakeReport, FakePhoneError> {
        let (mut rd, mut wr) = tokio::io::split(io);
        let tls = TlsSession::new(Role::Phone, self.material).map_err(LinkError::from)?;
        let mut link = Link::phone(tls, (1, 7));
        let linger = self.script.linger;
        let mut st = State {
            script: self.script,
            report: FakeReport::default(),
            kinds: HashMap::new(),
            video: Outbound::default(),
            audio: Outbound::default(),
            audio_opened: false,
            pending: Vec::new(),
            byebye_sent: false,
            done: false,
            focus_lost: false,
        };
        let mut buf = vec![0u8; 64 * 1024];
        let mut linger_until: Option<tokio::time::Instant> = None;
        loop {
            let mut out = link.take_outgoing();
            for m in st.pending.drain(..) {
                out.extend(link.send(&m)?);
            }
            if !out.is_empty() {
                let written = async {
                    wr.write_all(&out).await?;
                    wr.flush().await
                }
                .await;
                match written {
                    // The bye-bye is settled: a head unit that closed right after asking
                    // only misses the answer.
                    Err(_) if st.done => return Ok(st.report),
                    result => result?,
                }
            }
            if st.done {
                return Ok(st.report);
            }
            if linger_until.is_none() && st.streaming_finished() {
                linger_until = Some(tokio::time::Instant::now() + linger);
            }
            let far = tokio::time::Instant::now() + Duration::from_secs(3600);
            tokio::select! {
                r = rd.read(&mut buf) => {
                    let n = r?;
                    if n == 0 {
                        return Err(FakePhoneError::Closed);
                    }
                    for ev in link.receive(&buf[..n])? {
                        st.on_event(ev)?;
                    }
                }
                () = tokio::time::sleep_until(linger_until.unwrap_or(far)), if linger_until.is_some() && !st.byebye_sent => {
                    let req = aap::ByeByeRequest { reason: aap::ByeByeReason::UserSelection as i32 };
                    st.pending.push(Message::proto(0, BYEBYE_REQUEST, &req));
                    st.byebye_sent = true;
                }
            }
        }
    }
}
