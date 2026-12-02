use cardroid_headunit::channels::{
    AudioStream, ChannelKind, ch, kind_of, service_discovery_response,
};
use cardroid_headunit::profile::{CarProfile, DriverSide, Resolution};
use cardroid_protocol::aap;

fn generic() -> CarProfile {
    CarProfile::builtin(CarProfile::DEFAULT).unwrap()
}

#[test]
fn builtins_parse() {
    for name in [
        "generic-1280x720",
        "compact-800x480",
        "fhd-1920x1080",
        "aftermarket-800x480",
    ] {
        let p = CarProfile::builtin(name).unwrap_or_else(|| panic!("{name}"));
        assert_eq!(p.name, name);
    }
    assert!(CarProfile::builtin("no-such-car").is_none());
    let c = CarProfile::builtin("compact-800x480").unwrap();
    assert_eq!(
        (c.display.resolution, c.display.fps, c.display.density),
        (Resolution::R800x480, 30, 120)
    );
    let f = CarProfile::builtin("fhd-1920x1080").unwrap();
    assert_eq!(
        (f.display.resolution, f.display.fps, f.display.density),
        (Resolution::R1920x1080, 60, 240)
    );
}

#[test]
fn generic_profile_values() {
    let p = generic();
    assert_eq!(p.display.resolution.size(), (1280, 720));
    assert_eq!(
        (
            p.display.fps,
            p.display.density,
            p.display.width_margin,
            p.display.height_margin
        ),
        (60, 160, 0, 0)
    );
    assert_eq!(p.input.keycodes, [3, 4, 19, 20, 21, 22, 23, 84, 85, 87, 88]);
    assert!(
        p.input.touchscreen
            && p.audio.media
            && p.audio.guidance
            && p.audio.system
            && p.audio.microphone
    );
    assert_eq!(
        (p.flow.video_max_unacked, p.flow.audio_max_unacked),
        (4, 10)
    );
    assert_eq!(p.sensors.driving_restricted_status, 27);
    assert_eq!(p.driver_position, DriverSide::Left);
    assert_eq!(p.identity.make, "cardroid");
    assert_eq!(p.identity.model, "Car Emulator");
    assert_eq!(p.identity.year, "2026");
    assert_eq!(p.identity.display_name, "cardroid");
}

fn service(sdr: &aap::ServiceDiscoveryResponse, id: u8) -> &aap::Service {
    sdr.services
        .iter()
        .find(|s| s.id == i32::from(id))
        .unwrap_or_else(|| panic!("service {id}"))
}

fn audio_cfg(s: &aap::Service) -> (i32, u32, u32, u32) {
    let m = s.media_sink_service.as_ref().unwrap();
    let c = &m.audio_configs[0];
    (
        m.audio_type.unwrap(),
        c.sampling_rate,
        c.number_of_bits,
        c.number_of_channels,
    )
}

#[test]
fn generic_sdr_contents() {
    let p = generic();
    let sdr = service_discovery_response(&p);
    let mut ids: Vec<i32> = sdr.services.iter().map(|s| s.id).collect();
    ids.sort_unstable();
    assert_eq!(ids, (1..=9).collect::<Vec<_>>());

    let video = service(&sdr, ch::VIDEO)
        .media_sink_service
        .as_ref()
        .unwrap();
    assert_eq!(
        video.available_type,
        Some(aap::MediaCodecType::MediaCodecVideoH264Bp as i32)
    );
    assert_eq!(video.video_configs.len(), 1);
    let vc = &video.video_configs[0];
    assert_eq!(
        vc.codec_resolution,
        Some(aap::VideoCodecResolutionType::Video1280x720 as i32)
    );
    assert_eq!(
        vc.frame_rate,
        Some(aap::VideoFrameRateType::VideoFps60 as i32)
    );
    assert_eq!(vc.density, Some(160));
    assert_eq!((vc.width_margin, vc.height_margin), (Some(0), Some(0)));

    use aap::AudioStreamType as A;
    assert_eq!(
        audio_cfg(service(&sdr, ch::AUDIO_MEDIA)),
        (A::AudioStreamMedia as i32, 48000, 16, 2)
    );
    assert_eq!(
        audio_cfg(service(&sdr, ch::AUDIO_GUIDANCE)),
        (A::AudioStreamGuidance as i32, 16000, 16, 1)
    );
    assert_eq!(
        audio_cfg(service(&sdr, ch::AUDIO_SYSTEM)),
        (A::AudioStreamSystemAudio as i32, 16000, 16, 1)
    );

    let mic = service(&sdr, ch::MIC)
        .media_source_service
        .as_ref()
        .unwrap();
    let mc = mic.audio_config.as_ref().unwrap();
    assert_eq!(
        (mc.sampling_rate, mc.number_of_bits, mc.number_of_channels),
        (16000, 16, 1)
    );

    let input = service(&sdr, ch::INPUT)
        .input_source_service
        .as_ref()
        .unwrap();
    assert_eq!(
        input.keycodes_supported,
        [3, 4, 19, 20, 21, 22, 23, 84, 85, 87, 88]
    );
    let ts = &input.touchscreen[0];
    assert_eq!((ts.width, ts.height), (1280, 720));
    assert_eq!(ts.r#type, Some(aap::TouchScreenType::Capacitive as i32));

    let sensors = service(&sdr, ch::SENSOR)
        .sensor_source_service
        .as_ref()
        .unwrap();
    let types: Vec<i32> = sensors.sensors.iter().map(|s| s.sensor_type).collect();
    assert_eq!(
        types,
        [
            aap::SensorType::SensorDrivingStatusData as i32,
            aap::SensorType::SensorNightMode as i32
        ]
    );

    assert!(
        service(&sdr, ch::NAV_STATUS)
            .navigation_status_service
            .is_some()
    );
    assert!(
        service(&sdr, ch::MEDIA_STATUS)
            .media_playback_service
            .is_some()
    );

    assert_eq!(sdr.driver_position, Some(aap::DriverPosition::Left as i32));
    assert_eq!(sdr.display_name.as_deref(), Some("cardroid"));
    let hu = sdr.headunit_info.as_ref().unwrap();
    assert_eq!(hu.make.as_deref(), Some("cardroid"));
    assert_eq!(hu.model.as_deref(), Some("Car Emulator"));
    assert_eq!(hu.year.as_deref(), Some("2026"));

    assert_eq!(kind_of(&p, ch::VIDEO), Some(ChannelKind::Video));
    assert_eq!(
        kind_of(&p, ch::AUDIO_GUIDANCE),
        Some(ChannelKind::Audio(AudioStream::Guidance))
    );
    assert_eq!(kind_of(&p, 0), Some(ChannelKind::Control));
    assert_eq!(kind_of(&p, 42), None);
}

#[test]
fn disabled_mic_is_not_advertised() {
    let mut p = generic();
    p.audio.microphone = false;
    let sdr = service_discovery_response(&p);
    assert!(sdr.services.iter().all(|s| s.id != i32::from(ch::MIC)));
    assert_eq!(kind_of(&p, ch::MIC), None);
}

#[test]
fn bad_toml_reports_field() {
    let src = include_str!("../../../profiles/cars/generic-1280x720.toml")
        .replace("resolution = \"1280x720\"", "resolution = \"1000x1000\"");
    let err = CarProfile::from_toml_str(&src).unwrap_err().to_string();
    assert!(err.contains("resolution"), "{err}");
}

fn video_configs(p: &CarProfile) -> Vec<aap::VideoConfiguration> {
    let sdr = service_discovery_response(p);
    let sdr_video = sdr
        .services
        .iter()
        .find(|s| s.id == i32::from(ch::VIDEO))
        .unwrap();
    sdr_video
        .media_sink_service
        .as_ref()
        .unwrap()
        .video_configs
        .clone()
}

#[test]
fn the_fhd_car_also_offers_720p_like_real_cars() {
    let f = CarProfile::builtin("fhd-1920x1080").unwrap();
    assert_eq!(f.display.extra_resolutions, [Resolution::R1280x720]);
    let configs = video_configs(&f);
    use aap::VideoCodecResolutionType as R;
    let offered: Vec<_> = configs
        .iter()
        .map(|c| (c.codec_resolution, c.frame_rate, c.density))
        .collect();
    let fps60 = Some(aap::VideoFrameRateType::VideoFps60 as i32);
    assert_eq!(
        offered,
        [
            (Some(R::Video1920x1080 as i32), fps60, Some(240)),
            // The density follows the lines, so the phone lays out the same UI.
            (Some(R::Video1280x720 as i32), fps60, Some(160)),
        ]
    );
    // Every built-in other than the FHD car offers just its resolution.
    for name in ["generic-1280x720", "compact-800x480"] {
        let p = CarProfile::builtin(name).unwrap();
        assert!(p.display.extra_resolutions.is_empty(), "{name}");
        assert_eq!(video_configs(&p).len(), 1, "{name}");
    }
}

#[test]
fn the_aftermarket_radio_acknowledges_frames_only() {
    // Plays an aftermarket radio that acknowledges a stream's frames but not its codec
    // configurations (a sender that counts them against its window stalls): 800x480 at 170 dpi.
    let c = CarProfile::builtin("aftermarket-800x480").unwrap();
    assert!(!c.flow.ack_codec_config);
    assert_eq!(c.display.density, 170);
    assert!(
        CarProfile::builtin("compact-800x480")
            .unwrap()
            .flow
            .ack_codec_config
    );
}
