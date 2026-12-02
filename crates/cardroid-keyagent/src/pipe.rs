//! Per-channel queue between a media source and the car, with flow control.
//!
//! The car grants a window (`max_unacked`) and acknowledges media messages. Most cars
//! acknowledge every one, codec configurations included; some aftermarket radios acknowledge
//! only the frames. A message unacknowledged for [`ACK_PATIENCE`] therefore stops counting
//! against the window: a car that acknowledges keeps an exact window, and one that never will
//! gets its slot back instead of losing it for good with every configuration. When the source
//! outpaces the link the queue drops data in a way the decoder survives: video drops until
//! the next keyframe, audio drops the oldest packet. Pure data structure: no I/O, no encoding.

use std::collections::VecDeque;
use std::time::Duration;

/// How long a message sent to the car counts against its window without an acknowledgement.
/// Cars acknowledge within milliseconds; one that has not after this never will.
pub const ACK_PATIENCE: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamKind {
    Video,
    Audio,
}

/// One media message worth of data (an H.264 access unit or a PCM packet).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unit {
    pub data: Vec<u8>,
    /// Video only: the unit is a keyframe (audio ignores this flag).
    pub keyframe: bool,
    /// Codec configuration: never dropped.
    pub codec_config: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushOutcome {
    Queued,
    Dropped,
    DroppedNeedKeyframe,
}

#[derive(Debug)]
pub struct MediaPipe {
    kind: StreamKind,
    capacity: usize,
    queue: VecDeque<Unit>,
    window: u32,
    /// When each message the car has not acknowledged yet was sent, oldest first.
    in_flight: VecDeque<Duration>,
    waiting_keyframe: bool,
}

impl MediaPipe {
    pub fn new(kind: StreamKind, capacity: usize) -> Self {
        Self {
            kind,
            capacity: capacity.max(1),
            queue: VecDeque::new(),
            window: 0,
            in_flight: VecDeque::new(),
            waiting_keyframe: false,
        }
    }

    pub fn set_window(&mut self, max_unacked: u32) {
        self.window = max_unacked;
    }

    pub fn push(&mut self, unit: Unit) -> PushOutcome {
        if unit.codec_config {
            match self.kind {
                StreamKind::Video => {
                    // Everything queued belongs to the previous stream state:
                    // restart from the new configuration and wait for a keyframe.
                    self.queue.clear();
                    self.waiting_keyframe = true;
                    self.queue.push_back(unit);
                }
                StreamKind::Audio => {
                    // Overwrite a queued config in place (same position, no length
                    // change); otherwise make room and append.
                    if let Some(slot) = self.queue.iter_mut().find(|u| u.codec_config) {
                        *slot = unit;
                    } else {
                        if self.queue.len() >= self.capacity {
                            self.evict_oldest_non_config();
                        }
                        self.queue.push_back(unit);
                    }
                }
            }
            return PushOutcome::Queued;
        }
        match self.kind {
            StreamKind::Audio => {
                if self.queue.len() >= self.capacity {
                    self.evict_oldest_non_config();
                }
                self.queue.push_back(unit);
                PushOutcome::Queued
            }
            StreamKind::Video => self.push_video(unit),
        }
    }

    fn push_video(&mut self, unit: Unit) -> PushOutcome {
        if unit.keyframe {
            self.waiting_keyframe = false;
            if self.queue.len() >= self.capacity {
                self.queue.retain(|u| u.codec_config);
            }
            self.queue.push_back(unit);
            return PushOutcome::Queued;
        }
        if self.waiting_keyframe {
            return PushOutcome::DroppedNeedKeyframe;
        }
        if self.queue.len() >= self.capacity {
            self.waiting_keyframe = true;
            return PushOutcome::DroppedNeedKeyframe;
        }
        self.queue.push_back(unit);
        PushOutcome::Queued
    }

    fn evict_oldest_non_config(&mut self) {
        if let Some(i) = self.queue.iter().position(|u| !u.codec_config) {
            self.queue.remove(i);
        }
    }

    /// The car acknowledged `count` messages: the oldest ones in flight.
    pub fn on_ack(&mut self, count: u32) {
        for _ in 0..count {
            if self.in_flight.pop_front().is_none() {
                break;
            }
        }
    }

    /// The next unit, if the car's window has room at `now`.
    pub fn pop_ready(&mut self, now: Duration) -> Option<Unit> {
        while self
            .in_flight
            .front()
            .is_some_and(|sent| now.saturating_sub(*sent) >= ACK_PATIENCE)
        {
            self.in_flight.pop_front();
        }
        if self.in_flight.len() >= self.window as usize {
            return None;
        }
        let unit = self.queue.pop_front()?;
        self.in_flight.push_back(now);
        Some(unit)
    }

    /// Clears the queue and drops every frame until the next keyframe (a configuration pushed
    /// after this goes first).
    pub fn wait_keyframe(&mut self) {
        self.queue.clear();
        self.waiting_keyframe = true;
    }

    /// Clears the queue and any keyframe wait. `in_flight` stays: acknowledgements
    /// for units already sent will still arrive.
    pub fn reset(&mut self) {
        self.queue.clear();
        self.waiting_keyframe = false;
    }

    pub fn in_flight(&self) -> u32 {
        u32::try_from(self.in_flight.len()).unwrap_or(u32::MAX)
    }

    pub fn queued(&self) -> usize {
        self.queue.len()
    }
}
