use std::time::Duration;

use cardroid_keyagent::DrivingPolicy;
use cardroid_protocol::aap;

fn secs(s: f64) -> Duration {
    Duration::from_secs_f64(s)
}

fn status(s: i32) -> aap::SensorBatch {
    let mut b = aap::SensorBatch::default();
    b.driving_status_data
        .push(aap::DrivingStatusData { status: s });
    b
}

fn brake(on: bool) -> aap::SensorBatch {
    let mut b = aap::SensorBatch::default();
    b.parking_brake_data
        .push(aap::ParkingBrakeData { parking_brake: on });
    b
}

fn speed(mm_s: i32) -> aap::SensorBatch {
    let mut b = aap::SensorBatch::default();
    b.speed_data.push(aap::SpeedData {
        speed_e3: mm_s,
        ..Default::default()
    });
    b
}

#[test]
fn passenger_mode_always_allows() {
    let mut p = DrivingPolicy::new(true);
    p.on_car_sensors(&status(1), secs(0.0));
    p.on_car_sensors(&speed(30000), secs(0.0));
    assert!(p.mirror_allowed(secs(0.1)));
}

#[test]
fn follows_car_status_once_parked_seen() {
    let mut p = DrivingPolicy::new(false);
    p.on_car_sensors(&status(0), secs(0.0));
    assert!(p.mirror_allowed(secs(0.0)));
    p.on_car_sensors(&status(1), secs(1.0));
    assert!(!p.mirror_allowed(secs(1.0)));
    assert!(p.driving());
}

#[test]
fn parking_brake_latches_without_status() {
    let mut p = DrivingPolicy::new(false);
    assert!(!p.mirror_allowed(secs(0.0)));
    p.on_car_sensors(&brake(true), secs(1.0));
    assert!(p.mirror_allowed(secs(1.0)));
    p.on_car_sensors(&brake(false), secs(2.0));
    assert!(!p.mirror_allowed(secs(2.0)));
}

#[test]
fn gear_park_latches() {
    let mut p = DrivingPolicy::new(false);
    let mut b = aap::SensorBatch::default();
    b.gear_data.push(aap::GearData {
        gear: aap::Gear::Park as i32,
    });
    p.on_car_sensors(&b, secs(0.0));
    assert!(p.mirror_allowed(secs(0.0)));
}

#[test]
fn speed_fallback_needs_three_seconds_stopped() {
    let mut p = DrivingPolicy::new(false);
    p.on_car_sensors(&speed(0), secs(0.0));
    assert!(!p.mirror_allowed(secs(0.0)));
    p.on_car_sensors(&speed(0), secs(2.0));
    assert!(!p.mirror_allowed(secs(2.0)));
    assert!(p.mirror_allowed(secs(3.1)));
}

#[test]
fn speed_fallback_stops_at_once_when_moving() {
    let mut p = DrivingPolicy::new(false);
    p.on_car_sensors(&speed(0), secs(0.0));
    p.on_car_sensors(&speed(0), secs(3.5));
    assert!(p.mirror_allowed(secs(3.5)));
    p.on_car_sensors(&speed(1500), secs(4.0));
    assert!(!p.mirror_allowed(secs(4.0)));
}

#[test]
fn between_thresholds_keeps_previous_decision() {
    let mut p = DrivingPolicy::new(false);
    p.on_car_sensors(&speed(0), secs(0.0));
    p.on_car_sensors(&speed(0), secs(3.5));
    assert!(p.mirror_allowed(secs(3.5)));
    p.on_car_sensors(&speed(900), secs(4.0));
    assert!(p.mirror_allowed(secs(4.0)));
}

#[test]
fn stale_speed_is_ignored() {
    let mut p = DrivingPolicy::new(false);
    p.on_car_sensors(&speed(0), secs(0.0));
    p.on_car_sensors(&speed(0), secs(3.5));
    assert!(p.mirror_allowed(secs(4.0)));
    assert!(!p.mirror_allowed(secs(9.6)));
}

#[test]
fn phone_speed_used_without_car_speed() {
    let mut p = DrivingPolicy::new(false);
    p.on_phone_speed(0, secs(0.0));
    assert!(!p.mirror_allowed(secs(1.0)));
    assert!(p.mirror_allowed(secs(3.1)));
    p.on_phone_speed(5000, secs(3.2));
    assert!(!p.mirror_allowed(secs(3.2)));
}

#[test]
fn weird_values_do_not_panic() {
    let mut p = DrivingPolicy::new(false);
    p.on_car_sensors(&speed(i32::MIN), secs(0.0));
    p.on_car_sensors(&speed(i32::MAX), secs(0.0));
    p.on_phone_speed(u32::MAX, secs(0.0));
    let _ = p.mirror_allowed(Duration::MAX);
}

#[test]
fn gap_in_readings_restarts_the_stop_timer() {
    let mut p = DrivingPolicy::new(false);
    p.on_car_sensors(&speed(0), secs(0.0));
    p.on_car_sensors(&speed(0), secs(10.0));
    assert!(!p.mirror_allowed(secs(10.0)));
    p.on_car_sensors(&speed(0), secs(13.0));
    assert!(p.mirror_allowed(secs(13.0)));
}

#[test]
fn switching_speed_source_restarts_the_stop_timer() {
    let mut p = DrivingPolicy::new(false);
    p.on_car_sensors(&speed(0), secs(0.0));
    p.on_car_sensors(&speed(0), secs(2.0));
    p.on_phone_speed(0, secs(7.5));
    assert!(!p.mirror_allowed(secs(7.5)));
    p.on_phone_speed(0, secs(10.0));
    assert!(!p.mirror_allowed(secs(10.0)));
    p.on_phone_speed(0, secs(10.6));
    assert!(p.mirror_allowed(secs(10.6)));
}
