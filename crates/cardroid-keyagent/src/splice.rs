// SPDX-License-Identifier: GPL-3.0-or-later
//! Full screen in the relay: the companion's frames go into the phone's own video stream. The
//! car must see one stream: timestamps that go on rising on the phone's clock,
//! acknowledgements that reach the phone only for its own frames, and a codec configuration
//! only when it changes. Pure data structure: no I/O.

use std::collections::VecDeque;
use std::time::Duration;

/// How far behind the phone's clock the agent's frames are stamped: the phone's next frame,
/// back from full screen, must come after the agent's last one even with the Wi-Fi's jitter.
pub const CLOCK_MARGIN_US: u64 = 100_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Owner {
    Phone,
    Agent,
}

/// The car's video stream as the phone and the agent share it.
#[derive(Debug, Default)]
pub struct VideoSplice {
    /// Every frame sent on the car's video channel and not yet acknowledged, oldest first.
    in_flight: VecDeque<Owner>,
    /// The phone's latest timestamp and when the agent saw it.
    phone_clock: Option<(u64, Duration)>,
    /// The highest timestamp the car got.
    last_ts: Option<u64>,
    /// The codec configuration the car got last.
    last_config: Option<Vec<u8>>,
}

impl VideoSplice {
    pub fn new() -> VideoSplice {
        VideoSplice::default()
    }

    /// A phone frame went to the car.
    pub fn phone_frame(&mut self, timestamp_us: u64, now: Duration) {
        self.in_flight.push_back(Owner::Phone);
        self.phone_clock(timestamp_us, now);
        self.last_ts = Some(self.last_ts.map_or(timestamp_us, |t| t.max(timestamp_us)));
    }

    /// A phone frame the car will not get (full screen): only its clock counts.
    pub fn phone_clock(&mut self, timestamp_us: u64, now: Duration) {
        self.phone_clock = Some((timestamp_us, now));
    }

    /// An agent frame goes to the car: its timestamp, on the phone's clock (the agent's own,
    /// in microseconds, before any phone frame), above every earlier one.
    pub fn agent_frame(&mut self, now: Duration) -> u64 {
        let now_us = u64::try_from(now.as_micros()).unwrap_or(u64::MAX);
        let on_clock = match self.phone_clock {
            Some((ts, seen)) => {
                let since = u64::try_from(now.saturating_sub(seen).as_micros()).unwrap_or(0);
                (ts + since).saturating_sub(CLOCK_MARGIN_US)
            }
            None => now_us,
        };
        let ts = match self.last_ts {
            Some(last) if on_clock <= last => last + 1,
            _ => on_clock,
        };
        self.last_ts = Some(ts);
        self.in_flight.push_back(Owner::Agent);
        ts
    }

    /// The car acknowledged `count` frames, the oldest in flight: the phone's share of them.
    /// Beyond what is known in flight (a car that also counts configurations) the rest is the
    /// phone's, whose stream it is.
    pub fn on_car_ack(&mut self, count: u32) -> u32 {
        let mut phone = 0;
        for _ in 0..count {
            match self.in_flight.pop_front() {
                Some(Owner::Agent) => {}
                Some(Owner::Phone) | None => phone += 1,
            }
        }
        phone
    }

    /// Frames of the agent's in flight (they count against the car's window).
    pub fn agent_in_flight(&self) -> u32 {
        let n = self
            .in_flight
            .iter()
            .filter(|o| **o == Owner::Agent)
            .count();
        u32::try_from(n).unwrap_or(u32::MAX)
    }

    /// Frames of the phone's in flight.
    pub fn phone_in_flight(&self) -> u32 {
        let n = self
            .in_flight
            .iter()
            .filter(|o| **o == Owner::Phone)
            .count();
        u32::try_from(n).unwrap_or(u32::MAX)
    }

    /// The agent has `config` to send: true when it differs from the car's last one (and it is
    /// then recorded as sent).
    pub fn config_needed(&mut self, config: &[u8]) -> bool {
        if self.last_config.as_deref() == Some(config) {
            return false;
        }
        self.last_config = Some(config.to_vec());
        true
    }

    /// The agent's configuration goes to the car regardless (its stream starts again).
    pub fn agent_config(&mut self, config: &[u8]) {
        self.last_config = Some(config.to_vec());
    }

    /// The phone's configuration went to the car.
    pub fn phone_config(&mut self, config: &[u8]) {
        self.last_config = Some(config.to_vec());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(secs: f64) -> Duration {
        Duration::from_secs_f64(secs)
    }

    #[test]
    fn timestamps_continue_the_phones_clock() {
        let mut v = VideoSplice::new();
        v.phone_frame(7_589_695_527, s(10.0));
        assert_eq!(
            v.agent_frame(s(10.5)),
            7_589_695_527 + 500_000 - CLOCK_MARGIN_US
        );
        // The margin never takes a timestamp back: two frames at once still rise.
        let a = v.agent_frame(s(10.5));
        let b = v.agent_frame(s(10.5));
        assert!(b > a && a > 7_589_695_527 + 400_000);
        // Far into full screen, the phone's clock still leads.
        let late = v.agent_frame(s(70.0));
        assert_eq!(late, 7_589_695_527 + 60_000_000 - CLOCK_MARGIN_US);
    }

    #[test]
    fn a_fresh_phone_timestamp_moves_the_clock_even_unsent() {
        let mut v = VideoSplice::new();
        v.phone_frame(1_000_000, s(1.0));
        v.phone_clock(9_000_000, s(2.0));
        assert_eq!(v.agent_frame(s(2.0)), 9_000_000 - CLOCK_MARGIN_US);
    }

    #[test]
    fn without_a_phone_frame_the_agent_uses_its_own_clock() {
        let mut v = VideoSplice::new();
        assert_eq!(v.agent_frame(s(3.0)), 3_000_000);
    }

    #[test]
    fn an_ack_across_a_switch_pays_the_phone_its_share() {
        let mut v = VideoSplice::new();
        for n in 0..3 {
            v.phone_frame(1_000 + n, s(1.0));
        }
        v.agent_frame(s(1.1));
        v.agent_frame(s(1.2));
        assert_eq!((v.phone_in_flight(), v.agent_in_flight()), (3, 2));
        assert_eq!(v.on_car_ack(4), 3);
        assert_eq!(v.on_car_ack(1), 0);
        assert_eq!((v.phone_in_flight(), v.agent_in_flight()), (0, 0));
    }

    #[test]
    fn a_batch_ack_of_128_drains_in_order() {
        let mut v = VideoSplice::new();
        for n in 0..100 {
            v.phone_frame(n, s(1.0));
        }
        for n in 0..28 {
            v.agent_frame(s(2.0 + f64::from(n) / 30.0));
        }
        for n in 0..10 {
            v.phone_frame(5_000_000 + n, s(3.0));
        }
        assert_eq!(v.on_car_ack(128), 100);
        // Beyond what is in flight (a car counting configurations too) the acknowledgement is
        // the phone's, as the car sent it.
        assert_eq!(v.on_car_ack(128), 128);
    }

    #[test]
    fn the_same_configuration_is_not_sent_twice() {
        let mut v = VideoSplice::new();
        v.phone_config(b"sps pps X");
        assert!(!v.config_needed(b"sps pps X"));
        assert!(v.config_needed(b"sps pps Y"));
        assert!(!v.config_needed(b"sps pps Y"));
    }
}
