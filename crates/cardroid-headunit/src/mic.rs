//! Microphone source channel.

use cardroid_protocol::aap;
use cardroid_protocol::ids::*;
use cardroid_protocol::message::{MediaPayload, Message};

use crate::channels::ch;
use crate::events::{HuEvent, Output};
use crate::headunit::{HeadUnit, decode_error, event, now_us, send};

impl HeadUnit {
    pub(crate) fn mic(&mut self, msg: &Message) -> Vec<Output> {
        match msg.id {
            MIC_REQUEST => match msg.decode::<aap::MicrophoneRequest>() {
                Err(e) => vec![decode_error(msg, e)],
                Ok(req) if req.open => {
                    self.mic_session += 1;
                    self.mic_open = true;
                    let resp = aap::MicrophoneResponse {
                        status: 0,
                        session_id: Some(self.mic_session),
                    };
                    vec![
                        send(Message::proto(ch::MIC, MIC_RESPONSE, &resp)),
                        event(HuEvent::MicOpened),
                    ]
                }
                Ok(_) => {
                    self.mic_open = false;
                    let resp = aap::MicrophoneResponse {
                        status: 0,
                        session_id: Some(self.mic_session),
                    };
                    vec![
                        send(Message::proto(ch::MIC, MIC_RESPONSE, &resp)),
                        event(HuEvent::MicClosed),
                    ]
                }
            },
            // The phone acknowledges our microphone packets; nothing to do.
            MEDIA_ACK => Vec::new(),
            id => vec![event(HuEvent::Unhandled {
                channel: msg.channel,
                id,
            })],
        }
    }

    pub(crate) fn mic_pcm(&self, pcm: &[u8]) -> Vec<Output> {
        if !self.mic_open {
            return Vec::new();
        }
        vec![send(Message::raw(
            ch::MIC,
            MEDIA_DATA,
            MediaPayload::encode_data(now_us(), pcm),
        ))]
    }
}
