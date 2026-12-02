use car_emulator::video::{OpenH264Decoder, VideoDecoder};
use cardroid_fakephone::synthetic_clip;

fn decode_clip(dec: &mut OpenH264Decoder, clip: &[Vec<u8>]) -> usize {
    let mut frames = 0;
    for unit in clip {
        if let Some(f) = dec.decode(unit).unwrap() {
            assert_eq!((f.width, f.height), (1280, 720));
            assert!(f.y.len() >= 1280 * 720, "y plane {} bytes", f.y.len());
            assert!(f.strides.0 >= 1280 && f.strides.1 >= 640 && f.strides.2 >= 640);
            assert!(f.u.len() >= f.strides.1 * 360 - (f.strides.1 - 640));
            frames += 1;
        }
    }
    frames
}

#[test]
fn decodes_synthetic_clip() {
    let clip = synthetic_clip(1280, 720, 5);
    let mut dec = OpenH264Decoder::new().unwrap();
    assert!(decode_clip(&mut dec, &clip) >= 1);
}

#[test]
fn reset_then_decode_again() {
    let clip = synthetic_clip(1280, 720, 3);
    let mut dec = OpenH264Decoder::new().unwrap();
    assert!(decode_clip(&mut dec, &clip) >= 1);
    dec.reset();
    assert!(decode_clip(&mut dec, &clip) >= 1);
}

#[test]
fn garbage_is_error_not_panic() {
    let mut dec = OpenH264Decoder::new().unwrap();
    let r = dec.decode(&[0, 0, 0, 1, 0xff, 0xff]);
    assert!(matches!(r, Err(_) | Ok(None)));
}
