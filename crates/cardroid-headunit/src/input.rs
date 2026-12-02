//! Input channel: key bindings, touch and key reports.

use cardroid_protocol::aap;
use cardroid_protocol::ids::*;
use cardroid_protocol::message::Message;

use crate::channels::ch;
use crate::events::{HuEvent, Output, TouchAction};
use crate::headunit::{HeadUnit, decode_error, event, now_us, send};

impl HeadUnit {
    pub(crate) fn input(&mut self, msg: &Message) -> Vec<Output> {
        match msg.id {
            KEY_BINDING_REQUEST => match msg.decode::<aap::KeyBindingRequest>() {
                Err(e) => vec![decode_error(msg, e)],
                Ok(_) => vec![send(Message::proto(
                    ch::INPUT,
                    KEY_BINDING_RESPONSE,
                    &aap::KeyBindingResponse { status: 0 },
                ))],
            },
            id => vec![event(HuEvent::Unhandled {
                channel: msg.channel,
                id,
            })],
        }
    }

    pub(crate) fn touch(action: TouchAction, x: u32, y: u32) -> Output {
        let action = match action {
            TouchAction::Down => aap::PointerAction::ActionDown,
            TouchAction::Move => aap::PointerAction::ActionMoved,
            TouchAction::Up => aap::PointerAction::ActionUp,
        };
        let report = aap::InputReport {
            timestamp: now_us(),
            touch_event: Some(aap::TouchEvent {
                pointer_data: vec![aap::touch_event::Pointer {
                    x,
                    y,
                    pointer_id: 0,
                }],
                action_index: Some(0),
                action: Some(action as i32),
            }),
            ..Default::default()
        };
        send(Message::proto(ch::INPUT, INPUT_REPORT, &report))
    }

    pub(crate) fn key(keycode: u32, down: bool) -> Output {
        let report = aap::InputReport {
            timestamp: now_us(),
            key_event: Some(aap::KeyEvent {
                keys: vec![aap::key_event::Key {
                    keycode,
                    down,
                    metastate: 0,
                    longpress: None,
                }],
            }),
            ..Default::default()
        };
        send(Message::proto(ch::INPUT, INPUT_REPORT, &report))
    }
}
