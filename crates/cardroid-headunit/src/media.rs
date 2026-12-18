//! Media sink channels: video and the three audio streams.

use cardroid_protocol::aap;
use cardroid_protocol::ids::*;
use cardroid_protocol::message::{MediaPayload, Message};

use crate::channels::AudioStream;
use crate::events::{HuEvent, Output};
use crate::headunit::{HeadUnit, decode_error, event, send};

/// Per-channel media session state.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct MediaState {
    session_id: Option<i32>,
}

/// Which sink a channel is.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Sink {
    Video,
    Audio(AudioStream),
}

impl HeadUnit {
    pub(crate) fn media(&mut self, msg: &Message, sink: Sink) -> Vec<Output> {
        let channel = msg.channel;
        match msg.id {
            MEDIA_SETUP => match msg.decode::<aap::Setup>() {
                Err(e) => vec![decode_error(msg, e)],
                Ok(_) => {
                    // The car accepts every configuration it offered.
                    let (max_unacked, offered) = match sink {
                        Sink::Video => (
                            self.profile.flow.video_max_unacked,
                            self.profile.display.video_resolutions().count(),
                        ),
                        Sink::Audio(_) => (self.profile.flow.audio_max_unacked, 1),
                    };
                    let cfg = aap::Config {
                        status: aap::config::Status::Ready as i32,
                        max_unacked: Some(max_unacked),
                        configuration_indices: (0..offered)
                            .filter_map(|i| u32::try_from(i).ok())
                            .collect(),
                    };
                    let mut out = vec![send(Message::proto(channel, MEDIA_CONFIG, &cfg))];
                    if let Sink::Video = sink {
                        out.push(send(focus_notification(
                            channel,
                            aap::VideoFocusMode::VideoFocusProjected as i32,
                        )));
                    }
                    out
                }
            },
            MEDIA_START => match msg.decode::<aap::Start>() {
                Err(e) => vec![decode_error(msg, e)],
                Ok(start) => {
                    let video = match sink {
                        Sink::Video => {
                            let picked = usize::try_from(start.configuration_index)
                                .ok()
                                .and_then(|i| self.profile.display.video_resolutions().nth(i));
                            let Some(resolution) = picked else {
                                return vec![event(HuEvent::Error {
                                    channel,
                                    id: msg.id,
                                    reason: format!(
                                        "the phone started video configuration {}, not offered",
                                        start.configuration_index
                                    ),
                                })];
                            };
                            Some(resolution.size())
                        }
                        Sink::Audio(_) => None,
                    };
                    if video.is_some() && self.frames_on_stopped_stream > 0 {
                        tracing::warn!(
                            frames = self.frames_on_stopped_stream,
                            "video came on a stopped stream before this start"
                        );
                        self.frames_on_stopped_stream = 0;
                    }
                    self.media.entry(channel).or_default().session_id = Some(start.session_id);
                    let e = match sink {
                        Sink::Video => {
                            let (width, height) = video.unwrap_or_default();
                            HuEvent::VideoStarted {
                                width,
                                height,
                                fps: self.profile.display.fps,
                            }
                        }
                        Sink::Audio(stream) => {
                            let (sample_rate, channels) = stream.format();
                            HuEvent::AudioStarted {
                                stream,
                                sample_rate,
                                channels,
                            }
                        }
                    };
                    vec![event(e)]
                }
            },
            MEDIA_STOP => {
                self.media.remove(&channel);
                vec![event(match sink {
                    Sink::Video => HuEvent::VideoStopped,
                    Sink::Audio(stream) => HuEvent::AudioStopped { stream },
                })]
            }
            MEDIA_DATA | MEDIA_CODEC_CONFIG => {
                let Some(session_id) = self.media.get(&channel).and_then(|s| s.session_id) else {
                    // A radio shows a stopped stream's pictures no longer: some show a screen of
                    // their own when they come back to it (from a reverse camera).
                    if let Sink::Video = sink {
                        if self.frames_on_stopped_stream == 0 {
                            tracing::warn!("video on a stopped stream");
                        }
                        self.frames_on_stopped_stream += 1;
                    }
                    return vec![event(HuEvent::Error {
                        channel,
                        id: msg.id,
                        reason: "media data before START".into(),
                    })];
                };
                let payload = match MediaPayload::parse(msg.id, &msg.body) {
                    Ok(p) => p,
                    Err(e) => return vec![decode_error(msg, e)],
                };
                if let Sink::Video = sink
                    && self.own_screen
                {
                    if self.frames_on_own_screen == 0 {
                        tracing::warn!("video while the car shows its own screen");
                    }
                    self.frames_on_own_screen += 1;
                }
                let e = match sink {
                    Sink::Video => HuEvent::VideoFrame {
                        timestamp_us: payload.timestamp_us,
                        data: payload.data,
                        codec_config: msg.id == MEDIA_CODEC_CONFIG,
                    },
                    Sink::Audio(stream) => HuEvent::AudioData {
                        stream,
                        pcm: payload.data,
                    },
                };
                if msg.id == MEDIA_CODEC_CONFIG && !self.profile.flow.ack_codec_config {
                    return vec![event(e)];
                }
                let ack = aap::Ack {
                    session_id,
                    ack: Some(1),
                    receive_timestamp_ns: Vec::new(),
                };
                vec![event(e), send(Message::proto(channel, MEDIA_ACK, &ack))]
            }
            VIDEO_FOCUS_REQUEST => match msg.decode::<aap::VideoFocusRequestNotification>() {
                Err(e) => vec![decode_error(msg, e)],
                Ok(req) => {
                    let mode = req
                        .mode
                        .unwrap_or(aap::VideoFocusMode::VideoFocusProjected as i32);
                    vec![send(focus_notification(channel, mode))]
                }
            },
            id => vec![event(HuEvent::Unhandled { channel, id })],
        }
    }
}

fn focus_notification(channel: u8, mode: i32) -> Message {
    let n = aap::VideoFocusNotification {
        focus: Some(mode),
        unsolicited: Some(false),
    };
    Message::proto(channel, VIDEO_FOCUS_NOTIFICATION, &n)
}
