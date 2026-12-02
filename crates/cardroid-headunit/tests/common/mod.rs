#![allow(dead_code)]
use cardroid_headunit::events::{HuEvent, Output};
use cardroid_headunit::headunit::HeadUnit;
use cardroid_headunit::profile::CarProfile;
use cardroid_protocol::message::Message;

pub fn headunit() -> HeadUnit {
    HeadUnit::new(CarProfile::builtin(CarProfile::DEFAULT).unwrap())
}

pub fn sends(out: &[Output]) -> Vec<Message> {
    out.iter()
        .filter_map(|o| match o {
            Output::Send(m) => Some(m.clone()),
            Output::Event(_) => None,
        })
        .collect()
}

pub fn events(out: &[Output]) -> Vec<HuEvent> {
    out.iter()
        .filter_map(|o| match o {
            Output::Event(e) => Some(e.clone()),
            Output::Send(_) => None,
        })
        .collect()
}

/// An encrypted message from the phone carrying protobuf `m`.
pub fn from_phone<M: prost::Message>(channel: u8, id: u16, m: &M) -> Message {
    Message::proto(channel, id, m)
}
