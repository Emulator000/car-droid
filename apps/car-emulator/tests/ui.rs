use car_emulator::ui::icons::Icon;
use car_emulator::ui::idle::{IdleModel, IdlePhase, draw, layout};
use car_emulator::ui::painter::Painter;
use car_emulator::ui::text::{Fonts, Weight};
use car_emulator::ui::theme::{Rgba, Theme, TypeRole};
use cardroid_usb::candidate::DeviceSummary;

fn near(a: Rgba, b: Rgba) -> bool {
    a.r.abs_diff(b.r) <= 12 && a.g.abs_diff(b.g) <= 12 && a.b.abs_diff(b.b) <= 12
}

#[test]
fn theme_uses_material3_dark_tokens() {
    let t = Theme::dark();
    assert_eq!(t.primary, Rgba::hex(0xA8C7FA));
    assert_eq!(t.surface, Rgba::hex(0x131314));
    assert_eq!(t.on_surface, Rgba::hex(0xE3E3E3));
    assert_eq!(TypeRole::TitleMedium.spec(), (Weight::Medium, 16.0, 24.0));
    assert_eq!(TypeRole::BodyMedium.spec(), (Weight::Text, 14.0, 20.0));
}

#[test]
fn text_measure_and_draw() {
    let fonts = Fonts::load();
    let short = fonts.measure(Weight::Regular, 16.0, "And");
    let long = fonts.measure(Weight::Regular, 16.0, "Android Auto");
    assert!(short > 0.0 && long > short * 2.0, "{short} {long}");
    assert!(
        fonts.measure(Weight::Regular, 32.0, "Auto")
            > fonts.measure(Weight::Regular, 16.0, "Auto") * 1.8
    );
    let mut p = Painter::new(200, 60).unwrap();
    p.clear(Rgba::hex(0x000000));
    let w = p.text(
        &fonts,
        Weight::Medium,
        24.0,
        10.0,
        40.0,
        Rgba::hex(0xFFFFFF),
        "Hello",
    );
    assert!(w > 40.0);
    let lit = (0..200)
        .flat_map(|x| (0..60).map(move |y| (x, y)))
        .filter(|&(x, y)| p.pixel(x, y).r > 200)
        .count();
    assert!(lit > 50, "only {lit} bright pixels");
}

#[test]
fn every_icon_renders_inside_its_box() {
    let accent = Rgba::hex(0xA8C7FA);
    for icon in Icon::ALL {
        let mut p = Painter::new(64, 64).unwrap();
        p.clear(Rgba::hex(0x000000));
        p.icon(icon, 16.0, 16.0, 32.0, accent);
        let touched = (16..48)
            .flat_map(|x| (16..48).map(move |y| (x, y)))
            .filter(|&(x, y)| p.pixel(x, y).b > 40)
            .count();
        let solid = (16..48)
            .flat_map(|x| (16..48).map(move |y| (x, y)))
            .filter(|&(x, y)| near(p.pixel(x, y), accent))
            .count();
        assert!(
            touched > 20 && solid > 0,
            "{icon:?} touched {touched} pixels, {solid} solid"
        );
        for (x, y) in [(2, 2), (61, 2), (2, 61), (61, 61)] {
            assert_eq!(
                p.pixel(x, y),
                Rgba::hex(0x000000),
                "{icon:?} leaked at {x},{y}"
            );
        }
    }
}

#[test]
fn rounded_rect_fills_and_rounds() {
    let mut p = Painter::new(100, 100).unwrap();
    p.clear(Rgba::hex(0x000000));
    p.fill_rounded_rect(10.0, 10.0, 80.0, 80.0, 28.0, Rgba::hex(0x00FF00));
    assert_eq!(p.pixel(50, 50), Rgba::hex(0x00FF00));
    assert_eq!(
        p.pixel(11, 11),
        Rgba::hex(0x000000),
        "corner must be rounded"
    );
}

fn device(product: &str) -> DeviceSummary {
    DeviceSummary {
        bus: 3,
        ports: vec![5],
        vid: 0x2717,
        pid: 0xff40,
        manufacturer: Some("Android".into()),
        product: Some(product.into()),
        serial: Some("SB0000000001".into()),
        interfaces: vec![(6, 1, 1)],
    }
}

#[test]
fn idle_layout_rows_are_hittable() {
    let l = layout((1280, 720), 3);
    assert_eq!(l.rows.len(), 3);
    for (i, r) in l.rows.iter().enumerate() {
        let (cx, cy) = (r.x() + r.width() / 2.0, r.y() + r.height() / 2.0);
        assert_eq!(l.hit(cx, cy), Some(i));
    }
    assert_eq!(l.hit(1.0, 1.0), None);
    let last = l.rows[2];
    assert_eq!(l.hit(last.x() + 10.0, last.bottom() + 40.0), None);
}

#[test]
fn idle_screen_renders() {
    let fonts = Fonts::load();
    let theme = Theme::dark();
    let candidates = [device("smartBox"), device("SAMSUNG_Android")];
    let l = layout((1280, 720), candidates.len());
    let mut p = Painter::new(1280, 720).unwrap();
    let model = IdleModel {
        car: "generic-1280x720",
        size: (1280, 720),
        phase: IdlePhase::Waiting,
        candidates: &candidates,
        last: Some("Android smartBox: disconnected"),
        hover: Some(1),
        time: 0.5,
    };
    draw(&mut p, &fonts, &theme, &model, &l);
    assert_eq!(p.pixel(2, 2), theme.surface);
    let primary = (0..1280)
        .step_by(2)
        .flat_map(|x| (0..720).step_by(2).map(move |y| (x, y)))
        .filter(|&(x, y)| near(p.pixel(x, y), theme.primary))
        .count();
    assert!(primary > 100, "primary accent barely used: {primary}");
}

#[test]
fn idle_screen_over_tcp_renders_without_device_list() {
    let fonts = Fonts::load();
    let theme = Theme::dark();
    let l = layout((1280, 720), 0);
    let mut p = Painter::new(1280, 720).unwrap();
    let model = IdleModel {
        car: "generic-1280x720",
        size: (1280, 720),
        phase: IdlePhase::WaitingFor("127.0.0.1:5277".into()),
        candidates: &[],
        last: Some("127.0.0.1:5277: cannot connect"),
        hover: None,
        time: 0.0,
    };
    draw(&mut p, &fonts, &theme, &model, &l);
    assert_eq!(p.pixel(2, 2), theme.surface);
    // Where the "no device" card sits on the USB screen, the surface shows through.
    assert_eq!(p.pixel(640, 300), theme.surface);
}

#[test]
fn overlay_renders_card_with_state() {
    use car_emulator::stats::StatsSnapshot;
    use car_emulator::ui::overlay::{OverlayModel, draw as draw_overlay, layout as overlay_layout};
    let fonts = Fonts::load();
    let theme = Theme::dark();
    let screens = car_emulator::runtime::screens();
    let model = OverlayModel {
        video: (1280, 720),
        fps_target: 60,
        stats: StatsSnapshot {
            fps: 59.0,
            kbps: 4200.0,
            avg_decode_ms: 3.2,
            frames_total: 1234,
        },
        driving: true,
        night: false,
        device: "Android smartBox (2717:ff40 at 3-5)",
        car: "generic-1280x720",
        screens: &screens,
    };
    let layout = overlay_layout(&fonts, &model, 1.0);
    let (w, h) = layout.size;
    assert!(w >= 300 && h >= 200, "{w}x{h}");
    let mut p = Painter::new(w, h).unwrap();
    draw_overlay(&mut p, &fonts, &theme, &model, &layout, 1.0);
    let center = p.pixel(w / 2, h / 2);
    assert!(
        center.a > 200,
        "card must be nearly opaque, alpha {}",
        center.a
    );
    assert_eq!(
        p.pixel(0, 0).a,
        0,
        "outside the rounded corner stays transparent"
    );
    let primary = (0..w)
        .flat_map(|x| (0..h).map(move |y| (x, y)))
        .filter(|&(x, y)| near(p.pixel(x, y), theme.primary))
        .count();
    assert!(primary > 20, "accent missing: {primary}");
}

#[test]
fn idle_layout_survives_tiny_windows() {
    for size in [(0, 0), (1, 1), (10, 10), (38, 400), (400, 38)] {
        let l = layout(size, 3);
        assert!(l.rows.len() <= 3);
        let fonts = Fonts::load();
        if let Some(mut p) = Painter::new(size.0.max(1), size.1.max(1)) {
            let model = IdleModel {
                car: "generic-1280x720",
                size: (1280, 720),
                phase: IdlePhase::Waiting,
                candidates: &[],
                last: Some("x"),
                hover: None,
                time: 0.0,
            };
            draw(&mut p, &fonts, &Theme::dark(), &model, &l);
        }
    }
}
