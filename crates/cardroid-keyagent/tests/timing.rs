use std::time::Duration;

use cardroid_keyagent::Timing;

#[test]
fn behind_the_vendor_service_the_phone_link_may_stay_silent_longer() {
    let vendor = Timing::behind_vendor();
    assert_eq!(vendor.phone_silence, Duration::from_secs(30));
    // Everything else stays the protocol's.
    let rest = Timing {
        phone_silence: Timing::default().phone_silence,
        ..vendor
    };
    assert_eq!(rest, Timing::default());
}
