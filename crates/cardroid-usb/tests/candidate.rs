use cardroid_usb::aoa::{AoaIdentity, encode_aoa_string};
use cardroid_usb::candidate::{DeviceSummary, is_accessory, is_candidate};
use cardroid_usb::selector::DeviceSelector;

fn summary(
    bus: u8,
    ports: &[u8],
    vid: u16,
    pid: u16,
    product: &str,
    serial: &str,
    interfaces: &[(u8, u8, u8)],
) -> DeviceSummary {
    DeviceSummary {
        bus,
        ports: ports.to_vec(),
        vid,
        pid,
        manufacturer: Some("Android".into()),
        product: Some(product.into()),
        serial: Some(serial.into()),
        interfaces: interfaces.to_vec(),
    }
}

fn smartbox() -> DeviceSummary {
    summary(
        3,
        &[5],
        0x2717,
        0xff40,
        "smartBox",
        "SB0000000001",
        &[(6, 1, 1)],
    )
}

fn phone() -> DeviceSummary {
    summary(
        2,
        &[1, 4],
        0x04e8,
        0x6860,
        "SAMSUNG_Android",
        "PH0000001",
        &[(6, 1, 1), (0xff, 0x42, 0x01)],
    )
}

#[test]
fn smartbox_is_candidate() {
    assert!(is_candidate(&smartbox()));
}

#[test]
fn phone_is_candidate() {
    assert!(is_candidate(&phone()));
}

#[test]
fn keyboard_is_not_candidate() {
    assert!(!is_candidate(&summary(
        3,
        &[2],
        0x3434,
        0x0280,
        "K8",
        "",
        &[(3, 1, 1)]
    )));
}

#[test]
fn uvc_camera_is_not_candidate() {
    let cam = summary(
        3,
        &[3, 1],
        0x0458,
        0x6006,
        "Camera",
        "",
        &[(0x0e, 1, 0), (0x0e, 2, 0), (1, 1, 0), (1, 2, 0)],
    );
    assert!(!is_candidate(&cam));
}

#[test]
fn accessory_ids() {
    assert!(is_accessory(0x18d1, 0x2d00));
    assert!(is_accessory(0x18d1, 0x2d05));
    assert!(!is_accessory(0x18d1, 0x4ee7));
    assert!(is_candidate(&summary(
        3,
        &[5],
        0x18d1,
        0x2d00,
        "smartBox",
        "SB0000000001",
        &[(0xff, 0xff, 0)]
    )));
}

#[test]
fn aoa_string_is_nul_terminated() {
    assert_eq!(encode_aoa_string("Android"), b"Android\0");
    let id = AoaIdentity::default();
    assert_eq!(
        (
            id.manufacturer.as_str(),
            id.model.as_str(),
            id.description.as_str(),
            id.version.as_str(),
            id.serial.as_str()
        ),
        (
            "Android",
            "Android Auto",
            "Android Auto",
            "2.0.1",
            "HU-AAAAAA001"
        )
    );
    assert_eq!(id.uri, "https://github.com/Emulator000/car-droid");
}

#[test]
fn selector_parsing() {
    assert_eq!(
        DeviceSelector::parse("3-5").unwrap(),
        DeviceSelector::Path("3-5".into())
    );
    assert_eq!(
        DeviceSelector::parse("2-1.4").unwrap(),
        DeviceSelector::Path("2-1.4".into())
    );
    assert_eq!(
        DeviceSelector::parse("serial:SB0000000001").unwrap(),
        DeviceSelector::Serial("SB0000000001".into())
    );
    assert_eq!(
        DeviceSelector::parse("04e8:6860").unwrap(),
        DeviceSelector::VidPid(0x04e8, 0x6860)
    );
    assert!(DeviceSelector::parse("zz").is_err());
    assert!(DeviceSelector::parse("").is_err());
}

#[test]
fn selector_matching() {
    let (sb, ph) = (smartbox(), phone());
    let by_path = DeviceSelector::parse("2-1.4").unwrap();
    assert!(by_path.matches(&ph) && !by_path.matches(&sb));
    let by_serial = DeviceSelector::parse("serial:SB0000000001").unwrap();
    assert!(by_serial.matches(&sb) && !by_serial.matches(&ph));
    let by_id = DeviceSelector::parse("04e8:6860").unwrap();
    assert!(by_id.matches(&ph) && !by_id.matches(&sb));
}

#[test]
fn identity_key_format() {
    assert_eq!(smartbox().identity_key(), "Android|smartBox|SB0000000001");
    assert_eq!(phone().path(), "2-1.4");
    let mut anon = smartbox();
    anon.serial = None;
    assert_eq!(anon.identity_key(), "Android|smartBox|");
}
