// Linux only: what runs on a key (vendor mode, the shim, the supervisor).
#![cfg(target_os = "linux")]
//! The accessory-device transport. The "device" is one end of a Unix socket pair turned into a
//! `File`: like the kernel's accessory function it is a blocking byte stream without `poll`
//! support being needed.

use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::{UnixDatagram, UnixStream};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use cardroid_protocol::frame::{FrameFlags, fragment, wire_len};
use key_agent::accessory::{Accessory, spawn};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::runtime::Handle;
use tokio::time::timeout;

const WAIT: Duration = Duration::from_secs(5);

fn device_pair() -> (File, UnixStream) {
    let (device, peer) = UnixStream::pair().unwrap();
    (File::from(OwnedFd::from(device)), peer)
}

async fn finishes_within(held: &JoinHandle<()>, limit: Duration) -> bool {
    let start = Instant::now();
    while !held.is_finished() {
        if start.elapsed() > limit {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    true
}

fn pattern(len: usize, step: usize) -> Vec<u8> {
    (0..len).map(|i| (i * step) as u8).collect()
}

/// Android Auto frames of `payload`, as the agent writes them toward the car.
fn framed(payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for f in fragment(1, FrameFlags::ENCRYPTED, payload) {
        f.encode(&mut out);
    }
    out
}

#[tokio::test(flavor = "multi_thread")]
async fn each_frame_is_one_write_to_the_device() {
    // As a phone writes over a cable (one frame per USB transfer) and a strict radio reads:
    // the kernel's accessory function makes each write one USB transfer, and a datagram
    // socket keeps each write one packet here.
    let (device, peer) = UnixDatagram::pair().unwrap();
    let (mut io, _held) = spawn(File::from(OwnedFd::from(device)), Handle::current()).unwrap();
    // Several frames glued in one write of the agent: two small messages and a split keyframe.
    let glued = [
        framed(&pattern(10, 1)),
        framed(&pattern(40_000, 3)),
        framed(&pattern(5, 7)),
    ]
    .concat();
    io.write_all(&glued).await.unwrap();
    io.flush().await.unwrap();
    peer.set_read_timeout(Some(WAIT)).unwrap();
    let mut packets = Vec::new();
    let mut seen = 0;
    while seen < glued.len() {
        let mut buf = vec![0u8; 64 * 1024];
        let n = peer.recv(&mut buf).unwrap();
        buf.truncate(n);
        assert_eq!(
            wire_len(&buf),
            Some(n),
            "packet {} is not one whole frame",
            packets.len()
        );
        seen += n;
        packets.push(buf);
    }
    // 1 + 3 (16120 + 16120 + 7760) + 1 frames, in order, nothing lost.
    assert_eq!(packets.len(), 5);
    assert_eq!(packets.concat(), glued);
}

#[tokio::test(flavor = "multi_thread")]
async fn bytes_flow_both_ways() {
    let (device, mut peer) = device_pair();
    let (mut io, _held) = spawn(device, Handle::current()).unwrap();
    // The agent writes Android Auto frames toward the car; the car's own bytes are any.
    let to_car = framed(&pattern(40 * 1024, 1));
    let from_car = pattern(40 * 1024, 7);
    let reply = from_car.clone();
    let car_len = to_car.len();
    let car = std::thread::spawn(move || {
        let mut got = vec![0u8; car_len];
        peer.read_exact(&mut got).unwrap();
        peer.write_all(&reply).unwrap();
        (peer, got)
    });
    io.write_all(&to_car).await.unwrap();
    io.flush().await.unwrap();
    let mut got = vec![0u8; 40 * 1024];
    timeout(WAIT, io.read_exact(&mut got))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(got, from_car);
    let (_peer, car_got) = car.join().unwrap();
    assert_eq!(car_got, to_car);
}

#[tokio::test(flavor = "multi_thread")]
async fn peer_close_ends_the_agent_read() {
    let (device, peer) = device_pair();
    let (mut io, held) = spawn(device, Handle::current()).unwrap();
    drop(peer);
    let mut buf = [0u8; 8];
    let n = timeout(Duration::from_secs(1), io.read(&mut buf))
        .await
        .expect("no EOF within 1 s")
        .unwrap();
    assert_eq!(n, 0);
    // The device is released once the agent lets go of its end too.
    drop(io);
    assert!(finishes_within(&held, Duration::from_secs(1)).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn agent_drop_then_device_data_frees_the_reader() {
    let (device, mut peer) = device_pair();
    let (io, held) = spawn(device, Handle::current()).unwrap();
    drop(io);
    // The reader is still blocked in read(); the next thing the device delivers wakes it.
    peer.write_all(b"x").unwrap();
    assert!(finishes_within(&held, Duration::from_secs(1)).await);
    // Every descriptor of the device is closed: the other side sees the end.
    peer.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
    let mut byte = [0u8; 1];
    assert_eq!(peer.read(&mut byte).unwrap(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn open_waits_for_the_previous_reader() {
    let peers: Arc<Mutex<Vec<UnixStream>>> = Arc::default();
    let opened = Arc::clone(&peers);
    let mut accessory = Accessory::with_opener(Box::new(move || {
        let (device, peer) = device_pair();
        opened.lock().unwrap().push(peer);
        Ok(device)
    }));
    let first = accessory.open(WAIT).await.unwrap();
    drop(first);
    // The previous session's reader still blocks on a silent device.
    let err = accessory
        .open(Duration::from_millis(100))
        .await
        .err()
        .expect("a second open while the device is held");
    assert_eq!(err.kind(), ErrorKind::ResourceBusy);
    // The device goes away (the car unplugs): the old reader lets go.
    drop(peers.lock().unwrap().remove(0));
    let second = accessory.open(Duration::from_secs(1)).await;
    assert!(second.is_ok(), "{:?}", second.err());
    assert_eq!(peers.lock().unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn regular_file_opens_by_path() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("usb_accessory");
    std::fs::write(&path, b"abc").unwrap();
    let mut accessory = Accessory::new(path);
    let mut io = accessory.open(WAIT).await.unwrap();
    let mut got = Vec::new();
    timeout(WAIT, io.read_to_end(&mut got))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(got, b"abc");
}
