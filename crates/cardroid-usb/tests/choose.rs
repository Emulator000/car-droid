use cardroid_usb::candidate::DeviceSummary;
use cardroid_usb::choose::{Choice, choose};
use cardroid_usb::known::KnownDevices;
use cardroid_usb::profile::{Quirks, builtin_device_profiles, profile_for};
use cardroid_usb::selector::DeviceSelector;

fn dev(
    bus: u8,
    port: u8,
    vid: u16,
    pid: u16,
    manufacturer: &str,
    product: &str,
    serial: &str,
) -> DeviceSummary {
    DeviceSummary {
        bus,
        ports: vec![port],
        vid,
        pid,
        manufacturer: Some(manufacturer.into()),
        product: Some(product.into()),
        serial: Some(serial.into()),
        interfaces: vec![(6, 1, 1)],
    }
}

fn smartbox() -> DeviceSummary {
    dev(3, 5, 0x2717, 0xff40, "Android", "smartBox", "SB0000000001")
}

fn phone() -> DeviceSummary {
    dev(
        2,
        4,
        0x04e8,
        0x6860,
        "SAMSUNG",
        "SAMSUNG_Android",
        "PH0000001",
    )
}

#[test]
fn smartbox_profile_matches() {
    let profiles = builtin_device_profiles();
    assert_eq!(profile_for(&smartbox(), &profiles).name, "smartbox");
    assert_eq!(profile_for(&phone(), &profiles).name, "default");
}

#[test]
fn quirk_defaults() {
    let q = Quirks::default();
    assert_eq!(
        (
            q.settle_before_version_ms,
            q.version_timeout_ms,
            q.reprobe_backoff_ms
        ),
        (0, 10_000, 1_000)
    );
}

#[test]
fn known_devices_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sub/known-devices.toml");
    let mut known = KnownDevices::load(&path).unwrap();
    assert!(!known.is_known("Android|smartBox|SB0000000001"));
    known.remember("Android|smartBox|SB0000000001");
    known.save(&path).unwrap();
    let again = KnownDevices::load(&path).unwrap();
    assert!(again.is_known("Android|smartBox|SB0000000001"));
    assert!(!again.is_known("SAMSUNG|SAMSUNG_Android|PH0000001"));
}

#[test]
fn selector_beats_known() {
    let mut known = KnownDevices::default();
    known.remember(&smartbox().identity_key());
    let sel = DeviceSelector::parse("04e8:6860").unwrap();
    assert_eq!(
        choose(&[smartbox(), phone()], Some(&sel), &known),
        Choice::Connect(phone())
    );
}

#[test]
fn known_device_auto_connects() {
    let mut known = KnownDevices::default();
    known.remember(&phone().identity_key());
    assert_eq!(
        choose(&[smartbox(), phone()], None, &known),
        Choice::Connect(phone())
    );
}

#[test]
fn unknown_devices_ask_user() {
    let known = KnownDevices::default();
    assert_eq!(
        choose(&[smartbox(), phone()], None, &known),
        Choice::AskUser(vec![smartbox(), phone()])
    );
    assert_eq!(choose(&[], None, &known), Choice::Nothing);
}

#[test]
fn cycling_key_does_not_steal_phone() {
    let mut known = KnownDevices::default();
    known.remember(&phone().identity_key());
    for _ in 0..3 {
        assert_eq!(
            choose(&[smartbox(), phone()], None, &known),
            Choice::Connect(phone())
        );
    }
}

#[test]
fn quit_device_is_not_reconnected_automatically() {
    use cardroid_usb::choose::choose_excluding;
    let mut known = KnownDevices::default();
    known.remember(&phone().identity_key());
    let excluded = vec![phone().identity_key()];
    assert_eq!(
        choose_excluding(&[phone()], None, &known, &excluded),
        Choice::AskUser(vec![phone()])
    );
    let sel = DeviceSelector::parse("04e8:6860").unwrap();
    assert_eq!(
        choose_excluding(&[phone()], Some(&sel), &known, &excluded),
        Choice::AskUser(vec![phone()]),
        "Esc beats --device too"
    );
    known.remember(&smartbox().identity_key());
    assert_eq!(
        choose_excluding(&[phone(), smartbox()], None, &known, &excluded),
        Choice::Connect(smartbox())
    );
    assert_eq!(
        choose_excluding(&[phone()], None, &known, &[]),
        Choice::Connect(phone())
    );
}
