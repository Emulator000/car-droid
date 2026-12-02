//! Decides whether mirror video may be shown, from the car's sensors and the phone's speed.

use std::time::Duration;

use cardroid_protocol::aap;

/// A speed reading older than this is ignored.
const STALE: Duration = Duration::from_secs(5);
/// Speed below this counts as stopped (mm/s).
const STOPPED_BELOW: u32 = 500;
/// Stopped for this long allows video.
const STOPPED_FOR: Duration = Duration::from_secs(3);
/// Speed at or above this forbids video at once (mm/s).
const MOVING_FROM: u32 = 1400;
/// Indices into the per-source streak table.
const CAR: usize = 0;
const PHONE: usize = 1;

/// Pure decision function for mirror video. Time is passed in, never read.
///
/// Passenger mode (`video_while_driving`) always allows. Otherwise, once the car has reported
/// "parked" in any form the car's own signals decide; a car that never does is judged by speed.
#[derive(Debug, Clone)]
pub struct DrivingPolicy {
    passenger: bool,
    parked_latch: bool,
    status: Option<i32>,
    parking_brake: Option<bool>,
    gear_park: Option<bool>,
    car_speed: Option<(u32, Duration)>,
    phone_speed: Option<(u32, Duration)>,
    /// Per source (car, phone): start and last reading of the current stopped streak.
    slow: [Option<(Duration, Duration)>; 2],
    speed_allowed: bool,
    last_real: bool,
}

impl DrivingPolicy {
    /// Creates a policy; `video_while_driving` turns on passenger mode.
    pub fn new(video_while_driving: bool) -> Self {
        DrivingPolicy {
            passenger: video_while_driving,
            parked_latch: false,
            status: None,
            parking_brake: None,
            gear_park: None,
            car_speed: None,
            phone_speed: None,
            slow: [None, None],
            speed_allowed: false,
            last_real: false,
        }
    }

    /// Feeds a sensor batch the car sent to the phone.
    pub fn on_car_sensors(&mut self, batch: &aap::SensorBatch, now: Duration) {
        for d in &batch.driving_status_data {
            self.status = Some(d.status);
            if d.status == 0 {
                self.parked_latch = true;
            }
        }
        for d in &batch.parking_brake_data {
            self.parking_brake = Some(d.parking_brake);
            if d.parking_brake {
                self.parked_latch = true;
            }
        }
        for d in &batch.gear_data {
            let park = d.gear == aap::Gear::Park as i32;
            self.gear_park = Some(park);
            if park {
                self.parked_latch = true;
            }
        }
        if let Some(d) = batch.speed_data.last() {
            let v = d.speed_e3.unsigned_abs();
            self.car_speed = Some((v, now));
            self.observe_speed(CAR, v, now);
        }
        self.evaluate(now);
    }

    /// Feeds the phone's own speed in mm/s (used when the car sends none).
    pub fn on_phone_speed(&mut self, mm_per_s: u32, now: Duration) {
        self.phone_speed = Some((mm_per_s, now));
        self.observe_speed(PHONE, mm_per_s, now);
        self.evaluate(now);
    }

    /// Whether mirror video may be shown at `now`.
    pub fn mirror_allowed(&mut self, now: Duration) -> bool {
        let real = self.evaluate(now);
        self.passenger || real
    }

    /// Whether the car counts as driving, ignoring passenger mode (for status reports).
    pub fn driving(&self) -> bool {
        !self.last_real
    }

    fn fresh(&self, reading: Option<(u32, Duration)>, now: Duration) -> Option<u32> {
        reading
            .filter(|&(_, at)| now.saturating_sub(at) <= STALE)
            .map(|(v, _)| v)
    }

    /// Tracks the stopped streak of one source; a source switch or a gap longer than the
    /// staleness window restarts it, so the stop time is always seen through fresh readings.
    fn observe_speed(&mut self, source: usize, v: u32, now: Duration) {
        self.slow[source] = if v < STOPPED_BELOW {
            match self.slow[source] {
                Some((since, last)) if now.saturating_sub(last) <= STALE => Some((since, now)),
                _ => Some((now, now)),
            }
        } else {
            None
        };
    }

    /// Decision from the car's and the phone's signals, passenger mode excluded.
    fn evaluate(&mut self, now: Duration) -> bool {
        let real = if self.parked_latch {
            match self.status {
                Some(s) => s == 0,
                None => self.parking_brake == Some(true) || self.gear_park == Some(true),
            }
        } else {
            let active = match self.fresh(self.car_speed, now) {
                Some(v) => Some((CAR, v)),
                None => self.fresh(self.phone_speed, now).map(|v| (PHONE, v)),
            };
            match active {
                None => self.speed_allowed = false,
                Some((_, v)) if v >= MOVING_FROM => self.speed_allowed = false,
                Some((source, v)) if v < STOPPED_BELOW => {
                    if let Some((since, _)) = self.slow[source]
                        && now.saturating_sub(since) >= STOPPED_FOR
                    {
                        self.speed_allowed = true;
                    }
                }
                Some(_) => {}
            }
            self.speed_allowed
        };
        self.last_real = real;
        real
    }
}
