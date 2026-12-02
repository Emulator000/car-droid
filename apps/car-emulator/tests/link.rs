// SPDX-License-Identifier: GPL-3.0-or-later
//! The car's link to the key at a car's speed: a PC drains a key far faster than a car radio's
//! USB port does.

use std::time::Duration;

use car_emulator::link::Throttled;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::Instant;

#[tokio::test]
async fn reads_come_no_faster_than_the_cars_link() {
    let (mut key, car) = tokio::io::duplex(1 << 20);
    // 1 Mbit/s: 125 000 bytes take about a second.
    let mut car = Throttled::new(car, Some(1000));
    key.write_all(&vec![7u8; 125_000]).await.unwrap();
    let started = Instant::now();
    let mut got = 0;
    let mut buf = vec![0u8; 16 * 1024];
    while got < 125_000 {
        got += car.read(&mut buf).await.unwrap();
    }
    let took = started.elapsed();
    assert!(
        took >= Duration::from_millis(850) && took < Duration::from_millis(1500),
        "125 kB at 1 Mbit/s took {took:?}"
    );
}

#[tokio::test]
async fn without_a_limit_the_link_is_untouched() {
    let (mut key, car) = tokio::io::duplex(1 << 20);
    let mut car = Throttled::new(car, None);
    key.write_all(&vec![7u8; 125_000]).await.unwrap();
    let started = Instant::now();
    let mut got = 0;
    let mut buf = vec![0u8; 16 * 1024];
    while got < 125_000 {
        got += car.read(&mut buf).await.unwrap();
    }
    assert!(started.elapsed() < Duration::from_millis(200));
}
