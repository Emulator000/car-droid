// SPDX-License-Identifier: GPL-3.0-or-later
//! What crosses the car's link, told for the key's black box: when a radio leaves the
//! projection or drops the key, the messages just before say why. Every message gets a line
//! except the steady ones (media data and acknowledgements, pings, sensors, touches, relayed
//! services), which are counted and told every [`WIRE_SUMMARY_EVERY`]. A body is shown only for
//! messages that carry no personal data (focus, stream setup, bye-bye); the others show their
//! length. Pure data structure: no I/O.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::time::Duration;

use cardroid_protocol::ids::*;
use cardroid_protocol::message::Message;

use crate::car::ChannelRole;

/// How often the counted messages are told.
pub const WIRE_SUMMARY_EVERY: Duration = Duration::from_secs(10);

/// The most body bytes a line shows.
const BODY_SHOWN: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Dir {
    ToCar,
    FromCar,
    ToPhone,
    FromPhone,
}

impl Dir {
    fn word(self) -> &'static str {
        match self {
            Dir::ToCar => "to car",
            Dir::FromCar => "from car",
            Dir::ToPhone => "to phone",
            Dir::FromPhone => "from phone",
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
struct Count {
    messages: u64,
    bytes: u64,
    /// The first and last media timestamps (µs), for media data.
    timestamps: Option<(u64, u64)>,
}

/// A link's recorder: the car's, or the phone's (on a key, the vendor service's).
#[derive(Debug)]
pub struct CarWire {
    label: &'static str,
    counts: BTreeMap<(Dir, u8, u16), Count>,
    last_summary: Duration,
}

impl Default for CarWire {
    fn default() -> CarWire {
        CarWire::new()
    }
}

impl CarWire {
    pub fn new() -> CarWire {
        CarWire::labelled("car link")
    }

    /// The phone side's recorder: what the phone (on a key, the vendor service) sends the agent
    /// and gets from it, to set beside what the car gets.
    pub fn phone() -> CarWire {
        CarWire::labelled("phone link")
    }

    fn labelled(label: &'static str) -> CarWire {
        CarWire {
            label,
            counts: BTreeMap::new(),
            last_summary: Duration::ZERO,
        }
    }

    /// A line for `msg`, or `None` for a steady message (counted for the next summary).
    /// `role` is the channel's, when the car offered it.
    pub fn note(&mut self, dir: Dir, msg: &Message, role: Option<ChannelRole>) -> Option<String> {
        if steady(msg, role) {
            let c = self.counts.entry((dir, msg.channel, msg.id)).or_default();
            c.messages += 1;
            c.bytes += msg.body.len() as u64;
            if msg.id == MEDIA_DATA
                && let Some(ts) = msg.body.first_chunk::<8>().map(|b| u64::from_be_bytes(*b))
            {
                c.timestamps = Some(c.timestamps.map_or((ts, ts), |(first, _)| (first, ts)));
            }
            return None;
        }
        let mut line = format!(
            "{}: ch {} id 0x{:04x} len {}",
            dir.word(),
            msg.channel,
            msg.id,
            msg.body.len()
        );
        if shown(msg, role) && !msg.body.is_empty() {
            line.push(':');
            for b in msg.body.iter().take(BODY_SHOWN) {
                let _ = write!(line, " {b:02x}");
            }
            if msg.body.len() > BODY_SHOWN {
                line.push_str(" …");
            }
        }
        Some(line)
    }

    /// The counts since the last summary, once [`WIRE_SUMMARY_EVERY`] has passed since it;
    /// `None` before then or when nothing was counted.
    pub fn summary(&mut self, now: Duration) -> Option<String> {
        if now.saturating_sub(self.last_summary) < WIRE_SUMMARY_EVERY {
            return None;
        }
        let since = std::mem::replace(&mut self.last_summary, now);
        if self.counts.is_empty() {
            return None;
        }
        let secs = now.saturating_sub(since).as_secs();
        let mut line = format!("{}, last {secs} s:", self.label);
        for ((dir, channel, id), c) in std::mem::take(&mut self.counts) {
            let _ = write!(
                line,
                " {} ch {channel} 0x{id:04x} x{} ({} B",
                dir.word(),
                c.messages,
                c.bytes
            );
            if let Some((first, last)) = c.timestamps {
                let _ = write!(line, ", ts {first}..{last}");
            }
            line.push_str(");");
        }
        line.pop();
        Some(line)
    }
}

/// Messages that flow all the time: counted, not told one by one.
fn steady(msg: &Message, role: Option<ChannelRole>) -> bool {
    if msg.channel == CONTROL_CHANNEL {
        return matches!(msg.id, PING_REQUEST | PING_RESPONSE);
    }
    if msg.control {
        return false;
    }
    match role {
        Some(ChannelRole::Video | ChannelRole::Audio(_)) => {
            matches!(msg.id, MEDIA_DATA | MEDIA_ACK)
        }
        Some(ChannelRole::Input) => msg.id == INPUT_REPORT,
        Some(ChannelRole::Sensor | ChannelRole::Mic | ChannelRole::Relay) | None => true,
    }
}

/// Messages whose body carries nothing personal: focus, stream setup, configuration, bye-bye.
fn shown(msg: &Message, role: Option<ChannelRole>) -> bool {
    if msg.channel == CONTROL_CHANNEL {
        return matches!(
            msg.id,
            VERSION_REQUEST
                | VERSION_RESPONSE
                | AUTH_COMPLETE
                | NAV_FOCUS_REQUEST
                | NAV_FOCUS_NOTIFICATION
                | BYEBYE_REQUEST
                | BYEBYE_RESPONSE
                | VOICE_SESSION_NOTIFICATION
                | AUDIO_FOCUS_REQUEST
                | AUDIO_FOCUS_NOTIFICATION
        );
    }
    if msg.control {
        return matches!(msg.id, CHANNEL_OPEN_REQUEST | CHANNEL_OPEN_RESPONSE);
    }
    matches!(
        role,
        Some(ChannelRole::Video | ChannelRole::Audio(_) | ChannelRole::Input)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(channel: u8, id: u16, body: &[u8]) -> Message {
        Message {
            channel,
            control: false,
            encrypted: true,
            id,
            body: body.to_vec(),
        }
    }

    #[test]
    fn a_focus_change_gets_a_line_with_its_body() {
        let mut w = CarWire::new();
        let focus = msg(2, VIDEO_FOCUS_NOTIFICATION, &[0x08, 0x02, 0x10, 0x01]);
        assert_eq!(
            w.note(Dir::FromCar, &focus, Some(ChannelRole::Video))
                .as_deref(),
            Some("from car: ch 2 id 0x8008 len 4: 08 02 10 01")
        );
        let bye = msg(0, BYEBYE_REQUEST, &[0x08, 0x01]);
        assert_eq!(
            w.note(Dir::FromCar, &bye, None).as_deref(),
            Some("from car: ch 0 id 0x000f len 2: 08 01")
        );
    }

    #[test]
    fn the_steady_stream_is_counted_and_told_every_ten_seconds() {
        let mut w = CarWire::new();
        let video = Some(ChannelRole::Video);
        for _ in 0..3 {
            assert!(
                w.note(Dir::ToCar, &msg(2, MEDIA_DATA, &[0; 100]), video)
                    .is_none()
            );
            assert!(
                w.note(Dir::FromCar, &msg(2, MEDIA_ACK, &[0; 4]), video)
                    .is_none()
            );
        }
        assert!(
            w.note(Dir::ToCar, &msg(0, PING_REQUEST, &[0; 9]), None)
                .is_none()
        );
        assert!(
            w.note(
                Dir::FromCar,
                &msg(1, SENSOR_BATCH, &[0; 30]),
                Some(ChannelRole::Sensor)
            )
            .is_none()
        );
        assert!(
            w.note(
                Dir::FromCar,
                &msg(3, INPUT_REPORT, &[0; 12]),
                Some(ChannelRole::Input)
            )
            .is_none()
        );
        assert!(
            w.note(
                Dir::ToCar,
                &msg(8, 0x8003, &[0; 20]),
                Some(ChannelRole::Relay)
            )
            .is_none()
        );
        assert_eq!(w.summary(Duration::from_secs(9)), None);
        assert_eq!(
            w.summary(Duration::from_secs(10)).as_deref(),
            Some(
                "car link, last 10 s: to car ch 0 0x000b x1 (9 B); \
                 to car ch 2 0x0000 x3 (300 B, ts 0..0); to car ch 8 0x8003 x1 (20 B); \
                 from car ch 1 0x8003 x1 (30 B); from car ch 2 0x8004 x3 (12 B); \
                 from car ch 3 0x8001 x1 (12 B)"
            )
        );
        // Counted afresh, and nothing to tell when nothing crossed.
        assert_eq!(w.summary(Duration::from_secs(20)), None);
        assert!(
            w.note(Dir::ToCar, &msg(2, MEDIA_DATA, &[0; 7]), video)
                .is_none()
        );
        assert_eq!(w.summary(Duration::from_secs(25)), None);
        assert_eq!(
            w.summary(Duration::from_secs(30)).as_deref(),
            Some("car link, last 10 s: to car ch 2 0x0000 x1 (7 B)")
        );
    }

    #[test]
    fn personal_bodies_show_only_their_length() {
        let mut w = CarWire::new();
        let sdr = msg(0, SERVICE_DISCOVERY_RESPONSE, &[0x0a; 50]);
        assert_eq!(
            w.note(Dir::ToCar, &sdr, None).as_deref(),
            Some("to car: ch 0 id 0x0006 len 50")
        );
        let unknown = msg(0, 0x0042, &[1, 2, 3]);
        assert_eq!(
            w.note(Dir::FromCar, &unknown, None).as_deref(),
            Some("from car: ch 0 id 0x0042 len 3")
        );
    }

    #[test]
    fn a_channel_open_on_any_channel_gets_a_line() {
        let mut w = CarWire::new();
        let mut open = msg(8, CHANNEL_OPEN_REQUEST, &[0x08, 0x00, 0x10, 0x08]);
        open.control = true;
        assert_eq!(
            w.note(Dir::ToCar, &open, Some(ChannelRole::Relay))
                .as_deref(),
            Some("to car: ch 8 id 0x0007 len 4: 08 00 10 08")
        );
    }

    #[test]
    fn video_timestamps_are_told_with_the_counts() {
        // A radio that accepts the vendor's stream but not the agent's: the two clocks side by
        // side say whether the agent's own timestamps differ.
        let mut w = CarWire::new();
        let video = Some(ChannelRole::Video);
        for ts in [5_000_000u64, 5_033_333, 5_066_666] {
            let mut body = ts.to_be_bytes().to_vec();
            body.extend_from_slice(&[0, 0, 0, 1, 0x41]);
            assert!(
                w.note(Dir::ToCar, &msg(2, MEDIA_DATA, &body), video)
                    .is_none()
            );
        }
        assert_eq!(
            w.summary(Duration::from_secs(10)).as_deref(),
            Some("car link, last 10 s: to car ch 2 0x0000 x3 (39 B, ts 5000000..5066666)")
        );
    }

    #[test]
    fn the_phone_side_has_its_own_recorder() {
        let mut w = CarWire::phone();
        let focus = msg(2, VIDEO_FOCUS_REQUEST, &[0x10, 0x01]);
        assert_eq!(
            w.note(Dir::FromPhone, &focus, Some(ChannelRole::Video))
                .as_deref(),
            Some("from phone: ch 2 id 0x8007 len 2: 10 01")
        );
        let mut body = 7u64.to_be_bytes().to_vec();
        body.push(0x65);
        assert!(
            w.note(
                Dir::FromPhone,
                &msg(2, MEDIA_DATA, &body),
                Some(ChannelRole::Video)
            )
            .is_none()
        );
        assert!(
            w.note(
                Dir::ToPhone,
                &msg(2, MEDIA_ACK, &[8, 1, 16, 1]),
                Some(ChannelRole::Video)
            )
            .is_none()
        );
        assert_eq!(
            w.summary(Duration::from_secs(10)).as_deref(),
            Some(
                "phone link, last 10 s: to phone ch 2 0x8004 x1 (4 B); \
                 from phone ch 2 0x0000 x1 (9 B, ts 7..7)"
            )
        );
    }

    #[test]
    fn a_long_body_is_cut() {
        let mut w = CarWire::new();
        let config = msg(2, MEDIA_CODEC_CONFIG, &[0xab; 40]);
        let line = w
            .note(Dir::ToCar, &config, Some(ChannelRole::Video))
            .unwrap();
        assert!(
            line.starts_with("to car: ch 2 id 0x0001 len 40: ab ab"),
            "{line}"
        );
        assert!(line.ends_with(" …"), "{line}");
        assert_eq!(line.matches(" ab").count(), BODY_SHOWN);
    }
}
