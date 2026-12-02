//! Holding the companion's video to the phone's sound.
//!
//! In mirror mode the picture comes from the companion over the side channel while the sound
//! of the same apps reaches the car through the phone's Android Auto media channel, which is
//! slower. While that sound plays, the agent holds each companion frame until the sound has
//! reached the frame's moment, so both leave for the car together; without sound, frames
//! leave at once and touches stay quick.
//!
//! Android Auto stamps its sound with the phone's boot-time clock in microseconds, and the
//! companion stamps its video in the same clock ([`SyncClock::Shared`]). For a companion on
//! another clock, [`SyncClock::Separate`] holds frames by a fixed delay instead. When the
//! sound reaches the agent restamped or without timestamps (a key's vendor service between the
//! phone and the agent may do either), a shared clock falls back to the fixed
//! `fallback_delay_ms` while sound plays; [`AvSync::clocks`] tells which case applies.

use std::collections::VecDeque;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::pipe::Unit;

/// No sound unit for this long: the sound has stopped and frames leave at once.
pub const SOUND_GAP: Duration = Duration::from_millis(250);
/// No frame waits longer than this, whatever the sound does.
pub const MAX_HOLD: Duration = Duration::from_secs(1);
/// Timestamps further apart than this (µs) are on different clocks and not compared.
pub const COMPARABLE_US: u64 = 5_000_000;

/// How the companion's video timestamps relate to the phone's sound timestamps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncClock {
    /// Both use the phone's boot-time clock: a frame waits for the sound to reach its
    /// timestamp.
    #[default]
    Shared,
    /// Different clocks: a frame waits a fixed delay while sound plays.
    Separate,
}

/// Picture and sound settings (`[av_sync]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AvSyncConfig {
    /// See [`SyncClock`].
    pub clock: SyncClock,
    /// Extra delay of the picture while sound plays, in milliseconds: on top of the
    /// timestamps with [`SyncClock::Shared`], the whole delay with [`SyncClock::Separate`].
    /// For a car whose sound comes out later than its picture.
    pub extra_delay_ms: u32,
    /// With [`SyncClock::Shared`], the picture's delay while sound plays when the two
    /// timestamps turn out to be on different clocks (sound restamped on the way).
    pub fallback_delay_ms: u32,
}

impl Default for AvSyncConfig {
    fn default() -> Self {
        AvSyncConfig {
            clock: SyncClock::Shared,
            extra_delay_ms: 0,
            fallback_delay_ms: 300,
        }
    }
}

#[derive(Debug)]
struct Held {
    unit: Unit,
    timestamp_us: u64,
    arrived: Duration,
}

/// Companion frames waiting for the phone's sound.
#[derive(Debug)]
pub struct AvSync {
    config: AvSyncConfig,
    held: VecDeque<Held>,
    /// The newest sound timestamp, when the phone sent one.
    sound_us: Option<u64>,
    /// When the last sound unit arrived.
    sound_at: Option<Duration>,
    /// Whether picture and sound timestamps share a clock, once both were seen.
    clocks: Option<bool>,
}

impl AvSync {
    pub fn new(config: AvSyncConfig) -> AvSync {
        AvSync {
            config,
            held: VecDeque::new(),
            sound_us: None,
            sound_at: None,
            clocks: None,
        }
    }

    /// A unit of the phone's media sound arrived.
    pub fn audio(&mut self, timestamp_us: Option<u64>, now: Duration) {
        self.sound_at = Some(now);
        if timestamp_us.is_some() {
            self.sound_us = timestamp_us;
        }
    }

    /// Whether the picture's and the sound's timestamps share a clock (`None` until a frame
    /// arrived while the sound had a timestamp).
    pub fn clocks(&self) -> Option<bool> {
        self.clocks
    }

    /// A companion frame arrived; [`AvSync::ready`] hands it on.
    pub fn video(&mut self, unit: Unit, timestamp_us: u64, now: Duration) {
        if !unit.codec_config
            && let Some(sound) = self.sound_us
        {
            self.clocks = Some(sound.abs_diff(timestamp_us) <= COMPARABLE_US);
        }
        self.held.push_back(Held {
            unit,
            timestamp_us,
            arrived: now,
        });
    }

    /// The frames that may leave now, in arrival order; codec configuration first, since
    /// it never waits.
    pub fn ready(&mut self, now: Duration) -> Vec<Unit> {
        let (configs, rest): (VecDeque<Held>, VecDeque<Held>) = std::mem::take(&mut self.held)
            .into_iter()
            .partition(|h| h.unit.codec_config);
        self.held = rest;
        let mut out: Vec<Unit> = configs.into_iter().map(|h| h.unit).collect();
        let playing = self
            .sound_at
            .is_some_and(|t| now.saturating_sub(t) < SOUND_GAP);
        while let Some(front) = self.held.front() {
            if playing && !self.may_leave(front, now) {
                break;
            }
            if let Some(h) = self.held.pop_front() {
                out.push(h.unit);
            }
        }
        out
    }

    /// Drops the frames that wait (the mirror ended or the companion left).
    pub fn clear(&mut self) {
        self.held.clear();
    }

    fn may_leave(&self, h: &Held, now: Duration) -> bool {
        let waited = now.saturating_sub(h.arrived);
        if waited >= MAX_HOLD {
            return true;
        }
        let extra = u64::from(self.config.extra_delay_ms);
        match self.config.clock {
            // Sound without timestamps, or on another clock: the fixed fallback delay.
            SyncClock::Shared => match self.sound_us {
                None => waited >= Duration::from_millis(u64::from(self.config.fallback_delay_ms)),
                Some(sound) if sound.abs_diff(h.timestamp_us) > COMPARABLE_US => {
                    waited >= Duration::from_millis(u64::from(self.config.fallback_delay_ms))
                }
                Some(sound) => sound >= h.timestamp_us.saturating_add(extra * 1000),
            },
            SyncClock::Separate => waited >= Duration::from_millis(extra),
        }
    }
}
