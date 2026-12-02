use std::time::{Duration, Instant};

use car_emulator::video_worker::{VideoJob, VideoWorker};
use cardroid_fakephone::synthetic_clip;

fn wait_for_frame(w: &VideoWorker, size: (u32, u32)) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if let Some(f) = w.take_latest()
            && (f.width, f.height) == size
        {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

#[test]
fn worker_decodes_off_thread_and_keeps_latest() {
    let w = VideoWorker::spawn(4);
    let tx = w.sender();
    for unit in synthetic_clip(1280, 720, 5) {
        tx.send(VideoJob::Frame(unit)).unwrap();
    }
    assert!(wait_for_frame(&w, (1280, 720)));
    assert!(w.stats(Instant::now()).frames_total >= 1);
}

#[test]
fn worker_reset_starts_a_new_stream() {
    let w = VideoWorker::spawn(4);
    let tx = w.sender();
    for unit in synthetic_clip(1280, 720, 3) {
        tx.send(VideoJob::Frame(unit)).unwrap();
    }
    assert!(wait_for_frame(&w, (1280, 720)));
    tx.send(VideoJob::Reset).unwrap();
    for unit in synthetic_clip(800, 480, 3) {
        tx.send(VideoJob::Frame(unit)).unwrap();
    }
    assert!(
        wait_for_frame(&w, (800, 480)),
        "new stream decoded after reset"
    );
}

#[test]
fn worker_queue_is_bounded() {
    let w = VideoWorker::spawn(2);
    let tx = w.sender();
    let big = synthetic_clip(1920, 1080, 30);
    let mut refused = false;
    for unit in big.iter().cycle().take(400) {
        if tx.try_send(VideoJob::Frame(unit.clone())).is_err() {
            refused = true;
            break;
        }
    }
    assert!(refused, "a full queue must push back instead of growing");
}
