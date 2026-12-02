//! The window and main loop.

use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use cardroid_headunit::events::{HuCommand, HuEvent};
use cardroid_headunit::profile::CarProfile;
use cardroid_usb::candidate::DeviceSummary;
use sdl3::event::Event;
use sdl3::keyboard::Keycode;
use sdl3::mouse::MouseButton;
use sdl3::pixels::{Color, PixelFormat};
use sdl3::render::{BlendMode, FRect, Texture, TextureCreator};
use sdl3::video::WindowContext;

use crate::audio::{AudioOut, MicIn};
use crate::geometry::{Letterbox, window_for};
use crate::input::{KeyAction, TouchTracker, host_key, map_key};
use crate::runtime::{Backend, BackendCmd, CarSwitch, UiMsg, screens};
use crate::ui::idle::{self, IdleLayout, IdleModel, IdlePhase};
use crate::ui::overlay::{self, OverlayModel, PanelAction, PanelLayout};
use crate::ui::painter::Painter;
use crate::ui::text::Fonts;
use crate::ui::theme::Theme;
use crate::video::YuvFrame;
use crate::video_worker::VideoWorker;

/// UI state driven by backend messages and user input.
#[derive(Debug)]
struct UiState {
    phase: IdlePhase,
    /// What the idle screen shows between sessions.
    idle: IdlePhase,
    candidates: Vec<DeviceSummary>,
    last: Option<String>,
    video: Option<(u32, u32)>,
    driving: bool,
    night: bool,
    overlay: bool,
    hover: Option<usize>,
}

impl UiState {
    fn new(idle: IdlePhase) -> Self {
        UiState {
            phase: idle.clone(),
            idle,
            candidates: Vec::new(),
            last: None,
            video: None,
            driving: false,
            night: false,
            overlay: false,
            hover: None,
        }
    }

    fn apply(&mut self, msg: &UiMsg) {
        match msg {
            UiMsg::Candidates(c) => self.candidates = c.clone(),
            UiMsg::Connecting(d) => self.phase = IdlePhase::Connecting(d.clone()),
            UiMsg::Connected(d) => self.phase = IdlePhase::Connected(d.clone()),
            UiMsg::Event(HuEvent::VideoStarted { width, height, .. }) => {
                self.video = Some((*width, *height))
            }
            UiMsg::Event(HuEvent::VideoStopped) => self.video = None,
            UiMsg::Event(_) => {}
            UiMsg::Ended { device, reason } => {
                // Parked or driving, day or night: the car's, kept for its next session.
                self.phase = self.idle.clone();
                self.video = None;
                self.last = Some(format!("{device}: {reason}"));
            }
            UiMsg::Car(_) => {}
        }
    }

    /// A session is showing video.
    fn projecting(&self) -> Option<(u32, u32)> {
        match self.phase {
            IdlePhase::Connected(_) => self.video,
            _ => None,
        }
    }
}

/// The CPU-rendered UI layer and its texture.
struct UiLayer<'a> {
    fonts: Fonts,
    theme: Theme,
    texture: Option<(Texture<'a>, (u32, u32))>,
    drawn: Option<String>,
    overlay: Option<(Texture<'a>, (u32, u32))>,
    overlay_at: Option<Instant>,
    /// The panel's layout as last drawn, and where it sits in the window (for clicks).
    panel: Option<(f32, f32, PanelLayout)>,
}

impl<'a> UiLayer<'a> {
    fn draw_idle(
        &mut self,
        creator: &'a TextureCreator<WindowContext>,
        window: (u32, u32),
        model: &IdleModel<'_>,
        layout: &IdleLayout,
        animated: bool,
    ) {
        let key = format!(
            "{window:?}|{:?}|{:?}|{:?}|{:?}",
            model.phase, model.candidates, model.last, model.hover
        );
        if !animated && self.drawn.as_deref() == Some(key.as_str()) {
            return;
        }
        let Some(mut painter) = Painter::new(window.0, window.1) else {
            return;
        };
        idle::draw(&mut painter, &self.fonts, &self.theme, model, layout);
        if self.texture.as_ref().is_none_or(|(_, s)| *s != window) {
            match creator.create_texture_streaming(PixelFormat::ABGR8888, window.0, window.1) {
                Ok(t) => self.texture = Some((t, window)),
                Err(e) => {
                    tracing::warn!(error = %e, "cannot create UI texture");
                    return;
                }
            }
        }
        if let Some((t, _)) = self.texture.as_mut()
            && let Err(e) = t.update(None, &painter.straight_rgba(), window.0 as usize * 4)
        {
            tracing::warn!(error = %e, "cannot upload UI");
        }
        self.drawn = Some(key);
    }

    /// Redraws the panel at most 4 times per second (at once after a click on it).
    fn draw_overlay(
        &mut self,
        creator: &'a TextureCreator<WindowContext>,
        model: &OverlayModel<'_>,
        s: f32,
    ) {
        if self
            .overlay_at
            .is_some_and(|t| t.elapsed() < Duration::from_millis(250))
        {
            return;
        }
        let layout = overlay::layout(&self.fonts, model, s);
        let size = layout.size;
        let Some(mut painter) = Painter::new(size.0, size.1) else {
            return;
        };
        overlay::draw(&mut painter, &self.fonts, &self.theme, model, &layout, s);
        self.panel = Some((0.0, 0.0, layout));
        if self.overlay.as_ref().is_none_or(|(_, sz)| *sz != size) {
            match creator.create_texture_streaming(PixelFormat::ABGR8888, size.0, size.1) {
                Ok(mut t) => {
                    t.set_blend_mode(BlendMode::Blend);
                    self.overlay = Some((t, size));
                }
                Err(e) => {
                    tracing::warn!(error = %e, "cannot create overlay texture");
                    return;
                }
            }
        }
        if let Some((t, _)) = self.overlay.as_mut()
            && let Err(e) = t.update(None, &painter.straight_rgba(), size.0 as usize * 4)
        {
            tracing::warn!(error = %e, "cannot upload overlay");
        }
        self.overlay_at = Some(Instant::now());
    }
}

/// Runs the window until it is closed.
///
/// # Errors
/// SDL initialisation failures.
pub fn run(
    car: &CarProfile,
    backend: &Backend,
    video_worker: &VideoWorker,
    tcp: Option<&str>,
) -> Result<()> {
    let mut car = car.clone();
    let screens = screens();
    let sdl = sdl3::init().context("SDL init")?;
    let video = sdl.video().context("SDL video")?;
    let (w, h) = car.display.resolution.size();
    let window = video
        .window(&format!("cardroid-car — {}", car.name), w, h)
        .resizable()
        .position_centered()
        .build()
        .context("create window")?;
    let mut window = window;
    if let Err(e) = window.set_minimum_size(480, 270) {
        tracing::warn!(error = %e, "cannot set minimum window size");
    }
    let mut canvas = window.into_canvas();
    let mut pump = sdl.event_pump().context("SDL events")?;
    let creator = canvas.texture_creator();
    let mut video_tex: Option<(Texture<'_>, (u32, u32))> = None;
    let mut ui = UiLayer {
        fonts: Fonts::load(),
        theme: Theme::dark(),
        texture: None,
        drawn: None,
        overlay: None,
        overlay_at: None,
        panel: None,
    };
    // A click that began on the panel: the car never sees it.
    let mut panel_press = false;

    let audio = sdl.audio().context("SDL audio")?;
    let mut audio_out = AudioOut::new(audio.clone());
    let mut mic: Option<MicIn> = None;
    let mut state = UiState::new(match tcp {
        Some(addr) => IdlePhase::WaitingFor(addr.to_string()),
        None => IdlePhase::Waiting,
    });
    let mut touch = TouchTracker::default();
    let mut left_down = false;
    let started = Instant::now();

    'main: loop {
        let window_size = canvas.window().size();
        let layout = idle::layout(window_size, state.candidates.len());
        for event in pump.poll_iter() {
            if let Event::Quit { .. } = event {
                break 'main;
            }
            if let Some(size) = state.projecting() {
                if state.overlay
                    && let Some(action) = panel_input(&event, ui.panel.as_ref(), &mut panel_press)
                {
                    match action {
                        PanelAction::ToggleDriving => toggle_driving(&mut state, backend),
                        PanelAction::ToggleNight => toggle_night(&mut state, backend),
                        PanelAction::Screen(name) if name != car.name => {
                            backend.send(BackendCmd::SwitchCar(CarSwitch::Screen(name)));
                        }
                        PanelAction::Fps(fps) if fps != car.display.fps => {
                            backend.send(BackendCmd::SwitchCar(CarSwitch::Fps(fps)));
                        }
                        PanelAction::Screen(_) | PanelAction::Fps(_) => {}
                    }
                    ui.overlay_at = None;
                    continue;
                }
                if panel_press {
                    continue;
                }
                session_input(
                    &event,
                    Letterbox::fit(size, window_size),
                    car.display.resolution.size(),
                    &mut state,
                    &mut touch,
                    &mut left_down,
                    backend,
                );
            } else {
                idle_input(&event, &layout, &mut state, backend);
            }
        }

        while let Some(msg) = backend.try_recv() {
            match &msg {
                UiMsg::Car(next) => {
                    // Another car: the window takes its screen's shape (within the desktop).
                    car = (**next).clone();
                    let screen = car.display.resolution.size();
                    let usable = canvas
                        .window()
                        .get_display()
                        .and_then(|d| d.get_usable_bounds())
                        .map(|r| (r.width(), r.height()))
                        .unwrap_or((0, 0));
                    let (ww, wh) = window_for(screen, usable);
                    let window = canvas.window_mut();
                    if let Err(e) = window.set_size(ww, wh) {
                        tracing::warn!(error = %e, "cannot resize the window");
                    }
                    let _ = window.set_title(&format!("cardroid-car — {}", car.name));
                    video_tex = None;
                    ui.overlay_at = None;
                }
                UiMsg::Connected(_) => {
                    // The car's state carries into its new session (a switch, a replug).
                    if state.driving {
                        backend.send(BackendCmd::Hu(HuCommand::SetDriving(true)));
                    }
                    if state.night {
                        backend.send(BackendCmd::Hu(HuCommand::SetNight(true)));
                    }
                }
                UiMsg::Event(HuEvent::VideoStarted { .. }) => video_tex = None,
                UiMsg::Ended { .. } => {
                    video_tex = None;
                    audio_out.stop_all();
                    mic = None;
                }
                UiMsg::Event(HuEvent::AudioStarted {
                    stream,
                    sample_rate,
                    channels,
                }) => audio_out.start(*stream, *sample_rate, *channels),
                UiMsg::Event(HuEvent::AudioData { stream, pcm }) => audio_out.push(*stream, pcm),
                UiMsg::Event(HuEvent::AudioStopped { stream }) => audio_out.stop(*stream),
                UiMsg::Event(HuEvent::MicOpened) => match MicIn::open(&audio) {
                    Ok(m) => mic = Some(m),
                    Err(e) => tracing::warn!(error = %e, "cannot open microphone"),
                },
                UiMsg::Event(HuEvent::MicClosed) => mic = None,
                _ => {}
            }
            state.apply(&msg);
        }
        if let Some(f) = video_worker.take_latest() {
            upload_video(&creator, &mut video_tex, &f);
        }
        if let Some(m) = mic.as_mut() {
            for packet in m.packets() {
                backend.send(BackendCmd::Hu(HuCommand::MicPcm(packet)));
            }
        }

        canvas.set_draw_color(Color::RGB(0, 0, 0));
        canvas.clear();
        if let (Some(size), Some((tex, _))) = (state.projecting(), video_tex.as_ref()) {
            let l = Letterbox::fit(size, window_size);
            let _ = canvas.copy(tex, None, FRect::new(l.x, l.y, l.w, l.h));
            if state.overlay {
                let s = (window_size.0 as f32 / 1280.0)
                    .min(window_size.1 as f32 / 720.0)
                    .clamp(0.6, 2.0);
                let device = match &state.phase {
                    IdlePhase::Connected(d) => d.as_str(),
                    _ => "",
                };
                let model = OverlayModel {
                    video: size,
                    fps_target: car.display.fps,
                    stats: video_worker.stats(Instant::now()),
                    driving: state.driving,
                    night: state.night,
                    device,
                    car: &car.name,
                    screens: &screens,
                };
                ui.draw_overlay(&creator, &model, s);
                if let Some((t, (ow, oh))) = ui.overlay.as_ref() {
                    let margin = 24.0 * s;
                    let (px, py) = (window_size.0 as f32 - *ow as f32 - margin, margin);
                    let _ = canvas.copy(t, None, FRect::new(px, py, *ow as f32, *oh as f32));
                    if let Some(panel) = ui.panel.as_mut() {
                        panel.0 = px;
                        panel.1 = py;
                    }
                }
            }
        } else {
            let layout = idle::layout(window_size, state.candidates.len());
            let model = IdleModel {
                car: &car.name,
                size: car.display.resolution.size(),
                phase: state.phase.clone(),
                candidates: &state.candidates,
                last: state.last.as_deref(),
                hover: state.hover,
                time: started.elapsed().as_secs_f32(),
            };
            let animated = matches!(state.phase, IdlePhase::Connecting(_));
            ui.draw_idle(&creator, window_size, &model, &layout, animated);
            if let Some((t, _)) = ui.texture.as_ref() {
                let _ = canvas.copy(t, None, None);
            }
        }
        canvas.present();
        std::thread::sleep(Duration::from_millis(8));
    }
    Ok(())
}

fn idle_input(event: &Event, layout: &IdleLayout, state: &mut UiState, backend: &Backend) {
    if !matches!(state.phase, IdlePhase::Waiting) {
        // Connecting, or connected but no video yet: Esc still ends the session.
        if let Event::KeyDown {
            keycode: Some(Keycode::Escape),
            repeat: false,
            ..
        } = event
        {
            backend.send(BackendCmd::Hu(HuCommand::Quit));
        }
        return;
    }
    let connect = |i: usize| {
        if let Some(d) = state.candidates.get(i) {
            backend.send(BackendCmd::Connect(d.clone()));
        }
    };
    match event {
        Event::MouseMotion { x, y, .. } => state.hover = layout.hit(*x, *y),
        Event::MouseButtonDown {
            mouse_btn: MouseButton::Left,
            x,
            y,
            ..
        } => {
            if let Some(i) = layout.hit(*x, *y) {
                connect(i);
            }
        }
        Event::KeyDown {
            keycode: Some(k),
            repeat: false,
            ..
        } => {
            if let Some(i) = digit(*k) {
                connect(i);
            }
        }
        _ => {}
    }
}

/// `picture` is where the video sits in the window, `screen` the touchscreen's size (the
/// profile's resolution): the phone may pick a smaller video, but touches are reported in the
/// touchscreen's pixels.
fn session_input(
    event: &Event,
    picture: Letterbox,
    screen: (u32, u32),
    state: &mut UiState,
    touch: &mut TouchTracker,
    left_down: &mut bool,
    backend: &Backend,
) {
    let mut mouse = |down: bool, x: f32, y: f32| {
        if let Some(cmd) = touch.on_mouse(down, picture.to_video(x, y, screen)) {
            backend.send(BackendCmd::Hu(cmd));
        }
    };
    match event {
        Event::MouseButtonDown {
            mouse_btn: MouseButton::Left,
            x,
            y,
            ..
        } => {
            *left_down = true;
            mouse(true, *x, *y);
        }
        Event::MouseButtonUp {
            mouse_btn: MouseButton::Left,
            x,
            y,
            ..
        } => {
            *left_down = false;
            mouse(false, *x, *y);
        }
        Event::MouseMotion { x, y, .. } if *left_down => mouse(true, *x, *y),
        Event::KeyDown {
            keycode: Some(k),
            repeat: false,
            ..
        } => match map_key(host_key(*k)) {
            Some(KeyAction::Car(code)) => backend.send(BackendCmd::Hu(HuCommand::Key {
                keycode: code,
                down: true,
            })),
            Some(KeyAction::ToggleDriving) => toggle_driving(state, backend),
            Some(KeyAction::ToggleNight) => toggle_night(state, backend),
            Some(KeyAction::ToggleOverlay) => state.overlay = !state.overlay,
            Some(KeyAction::Quit) => backend.send(BackendCmd::Hu(HuCommand::Quit)),
            None => {}
        },
        Event::KeyUp {
            keycode: Some(k), ..
        } => {
            if let Some(KeyAction::Car(code)) = map_key(host_key(*k)) {
                backend.send(BackendCmd::Hu(HuCommand::Key {
                    keycode: code,
                    down: false,
                }));
            }
        }
        _ => {}
    }
}

fn toggle_driving(state: &mut UiState, backend: &Backend) {
    state.driving = !state.driving;
    backend.send(BackendCmd::Hu(HuCommand::SetDriving(state.driving)));
}

fn toggle_night(state: &mut UiState, backend: &Backend) {
    state.night = !state.night;
    backend.send(BackendCmd::Hu(HuCommand::SetNight(state.night)));
}

/// A mouse event on the F1 panel (`panel`: its layout and place in the window): the control
/// clicked, if any. A press that begins on the panel is the panel's until its release
/// (`press`), so the car never gets half of it.
fn panel_input(
    event: &Event,
    panel: Option<&(f32, f32, PanelLayout)>,
    press: &mut bool,
) -> Option<PanelAction> {
    let (px, py, layout) = panel?;
    let inside = |x: f32, y: f32| {
        let (w, h) = (layout.size.0 as f32, layout.size.1 as f32);
        x >= *px && x < px + w && y >= *py && y < py + h
    };
    match event {
        Event::MouseButtonDown {
            mouse_btn: MouseButton::Left,
            x,
            y,
            ..
        } if inside(*x, *y) => {
            *press = true;
            layout.hit(x - px, y - py)
        }
        Event::MouseButtonUp {
            mouse_btn: MouseButton::Left,
            ..
        } if *press => {
            *press = false;
            None
        }
        _ => None,
    }
}

fn digit(k: Keycode) -> Option<usize> {
    let keys = [
        Keycode::_1,
        Keycode::_2,
        Keycode::_3,
        Keycode::_4,
        Keycode::_5,
        Keycode::_6,
        Keycode::_7,
        Keycode::_8,
        Keycode::_9,
    ];
    keys.iter().position(|&x| x == k)
}

/// Uploads a decoded picture into the streaming YUV texture, recreating it on size changes.
fn upload_video<'a>(
    creator: &'a TextureCreator<WindowContext>,
    texture: &mut Option<(Texture<'a>, (u32, u32))>,
    f: &YuvFrame,
) {
    let size = (f.width, f.height);
    if texture.as_ref().is_none_or(|(_, s)| *s != size) {
        match creator.create_texture_streaming(PixelFormat::IYUV, f.width, f.height) {
            Ok(t) => *texture = Some((t, size)),
            Err(e) => {
                tracing::warn!(error = %e, "cannot create video texture");
                return;
            }
        }
    }
    if let Some((t, _)) = texture.as_mut()
        && let Err(e) = t.update_yuv(
            None,
            &f.y,
            f.strides.0,
            &f.u,
            f.strides.1,
            &f.v,
            f.strides.2,
        )
    {
        tracing::warn!(error = %e, "cannot upload video frame");
    }
}
