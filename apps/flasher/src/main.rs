// SPDX-License-Identifier: GPL-3.0-or-later
// A window program on Windows: no console window behind it (release builds; debug builds keep
// the console for their messages).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! Car Droid Flasher's window: the steps on the brand's field on the left, the current step on
//! ink on the right, and what is plugged in (with the advice for it) under every step. The work
//! (FEL, backups, builds) runs on a worker thread; the window only shows it.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use cardroid_key::{FelInfo, FlashPlan, XfelBackend, restore};
use eframe::egui::{
    self, Align, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame,
    Layout, Margin, Pos2, RichText, Shape, Stroke, Vec2,
};
use flasher::detect::{
    Advice, Detector, DeviceState, FelDetector, Found, RecoveryUsbDetector, UsbDetector,
};
use flasher::profiles::{KeyProfile, load_profiles};
use flasher::wizard::{Session, backups_for, today};

// ---------------------------------------------------------------------------------------
// The brand

fn c(name: &str) -> Color32 {
    let [r, g, b] = cardroid_brand::rgb(name);
    Color32::from_rgb(r, g, b)
}

fn palette(key: &str) -> Color32 {
    let [r, g, b] = cardroid_brand::active_palette()
        .get(key)
        .unwrap_or([0, 0, 0]);
    Color32::from_rgb(r, g, b)
}

struct Brand {
    field: Color32,
    ink: Color32,
    paper: Color32,
    muted: Color32,
    panel: Color32,
    accent1: Color32,
    accent2: Color32,
    error: Color32,
}

impl Brand {
    fn new() -> Self {
        Self {
            field: c("color.dark.field"),
            ink: palette("ink"),
            paper: palette("paper"),
            muted: c("color.dark.onSurfaceVariant"),
            panel: c("color.dark.surfaceContainerHigh"),
            accent1: palette("accent1"),
            accent2: palette("accent2"),
            error: c("color.dark.error"),
        }
    }
}

fn fonts(ctx: &egui::Context) {
    let mut f = FontDefinitions::default();
    let add = |f: &mut FontDefinitions, name: &str, bytes: &'static [u8]| {
        f.font_data
            .insert(name.into(), Arc::new(FontData::from_static(bytes)));
    };
    add(
        &mut f,
        "unbounded",
        include_bytes!("../../../assets/brand/fonts/Unbounded-Bold.ttf"),
    );
    add(
        &mut f,
        "text",
        include_bytes!("../../../assets/brand/fonts/InstrumentSans-Regular.ttf"),
    );
    add(
        &mut f,
        "text-strong",
        include_bytes!("../../../assets/brand/fonts/InstrumentSans-SemiBold.ttf"),
    );
    f.families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "text".into());
    f.families.insert(
        FontFamily::Name("display".into()),
        vec!["unbounded".into(), "text".into()],
    );
    f.families.insert(
        FontFamily::Name("strong".into()),
        vec!["text-strong".into(), "text".into()],
    );
    ctx.set_fonts(f);
}

fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("display".into()))
}

fn strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("strong".into()))
}

/// The monogram in a `size` square at `at`: the C as a thick open arc, the D as a half-disc
/// (egui fills convex shapes only).
fn monogram(painter: &egui::Painter, at: Pos2, size: f32, brand: &Brand) {
    let s = size / 100.0;
    let p = |x: f32, y: f32| Pos2::new(at.x + x * s, at.y + y * s);
    // The C's centre line: bars at y 24 and 76 from x 48 to 38, the arc of radius 26 around (38, 50).
    let mut c = vec![p(48.0, 24.0), p(38.0, 24.0)];
    for i in 0..=24 {
        let a = -std::f32::consts::FRAC_PI_2 - std::f32::consts::PI * i as f32 / 24.0;
        c.push(p(38.0 + 26.0 * a.cos(), 50.0 + 26.0 * a.sin()));
    }
    c.push(p(48.0, 76.0));
    painter.add(Shape::line(c, Stroke::new(12.0 * s, brand.accent1)));
    let mut d = vec![p(54.0, 18.0), p(62.0, 18.0)];
    for i in 0..=24 {
        let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / 24.0;
        d.push(p(62.0 + 32.0 * a.cos(), 50.0 + 32.0 * a.sin()));
    }
    d.push(p(54.0, 82.0));
    painter.add(Shape::convex_polygon(d, brand.accent2, Stroke::NONE));
}

// ---------------------------------------------------------------------------------------
// The work, on a worker thread

/// What a finished task brings back.
enum Outcome {
    Probed(FelInfo),
    BackedUp(PathBuf),
    UsedBackup,
    /// The image, and what to say about the vendor's package it carries.
    Built(PathBuf, Option<String>),
    Flashed(FlashPlan),
    Restored,
}

enum Msg {
    Scanned(Vec<Found>),
    Done(Box<Session>, Result<Outcome, String>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    Key,
    Recovery,
    Backup,
    Build,
    Review,
    Flash,
    Done,
    Restore,
}

const STEPS: [(Screen, &str); 7] = [
    (Screen::Key, "Your key"),
    (Screen::Recovery, "Recovery mode"),
    (Screen::Backup, "Backup"),
    (Screen::Build, "Build"),
    (Screen::Review, "Review"),
    (Screen::Flash, "Flash"),
    (Screen::Done, "Done"),
];

struct Paths {
    profiles: PathBuf,
    payload: PathBuf,
    backups: PathBuf,
    images: PathBuf,
    firmware: PathBuf,
    keys: PathBuf,
}

/// The repository a development build came from, to find its profiles and payloads there. Only in
/// debug builds: a release finds them beside itself, and carries no path of the machine it was
/// built on.
#[cfg(debug_assertions)]
fn repo_dir() -> Option<PathBuf> {
    Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
}

#[cfg(not(debug_assertions))]
fn repo_dir() -> Option<PathBuf> {
    None
}

/// Where things live: beside the flasher in a release (in a macOS app, in its `Resources`), the
/// repository's folders in a development build (else relative to the working folder); the user's
/// backups and images in ~/CarDroid.
fn paths() -> Paths {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    let beside = |name: &str| {
        exe_dir.as_ref().and_then(|d| {
            [d.join(name), d.join("../Resources").join(name)]
                .into_iter()
                .find(|p| std::fs::read_dir(p).is_ok())
        })
    };
    let repo = repo_dir().unwrap_or_default();
    // ~/CarDroid: the home folder is $HOME, or %USERPROFILE% on Windows.
    let home = cardroid_usb::known::home_dir().unwrap_or_else(|| PathBuf::from("."));
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    Paths {
        profiles: env("CARDROID_PROFILES")
            .or_else(|| beside("profiles"))
            .unwrap_or_else(|| repo.join("profiles/keys")),
        payload: env("CARDROID_PAYLOAD")
            .or_else(|| beside("payload"))
            .unwrap_or_else(|| repo.join("local/key")),
        backups: home.join("CarDroid/backups"),
        images: home.join("CarDroid/images"),
        firmware: home.join("CarDroid/firmware"),
        keys: home.join("CarDroid/keys"),
    }
}

struct App {
    paths: Paths,
    profiles: Vec<KeyProfile>,
    xfel: Option<PathBuf>,
    screen: Screen,
    session: Option<Session>,
    busy: Option<String>,
    message: Option<(bool, String)>,
    found: Vec<Found>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    /// Tells the scanner to leave the FEL device alone while a task uses it.
    working: Arc<AtomicBool>,
    restore_choice: Option<PathBuf>,
    /// Developer aid: `CARDROID_FLASHER_SHOT=<png>` saves the window once drawn, then quits.
    shot: Option<(PathBuf, u32)>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        fonts(&cc.egui_ctx);
        let paths = paths();
        let profiles = load_profiles(&paths.profiles, &paths.payload).unwrap_or_default();
        // xfel beside the flasher (a release bundle), else where the CLI looks for it.
        let beside_xfel = std::env::current_exe()
            .ok()
            .and_then(|p| {
                p.parent()
                    .map(|d| d.join(if cfg!(windows) { "xfel.exe" } else { "xfel" }))
            })
            .filter(|p| std::fs::File::open(p).is_ok());
        let xfel = beside_xfel.or_else(XfelBackend::locate);
        let (tx, rx) = channel();
        let working = Arc::new(AtomicBool::new(false));
        spawn_scanner(
            cc.egui_ctx.clone(),
            tx.clone(),
            profiles.clone(),
            xfel.clone(),
            working.clone(),
        );
        Self {
            paths,
            profiles,
            xfel,
            screen: Screen::Key,
            session: None,
            busy: None,
            message: None,
            found: Vec::new(),
            tx,
            rx,
            working,
            restore_choice: None,
            shot: std::env::var_os("CARDROID_FLASHER_SHOT").map(|p| (PathBuf::from(p), 0)),
        }
    }

    /// Runs `task` on the session in a worker thread; its outcome comes back as a message.
    fn run(
        &mut self,
        ctx: &egui::Context,
        what: &str,
        task: impl FnOnce(&mut Session, &mut XfelBackend) -> Result<Outcome, String> + Send + 'static,
    ) {
        let (Some(mut session), Some(xfel)) = (self.session.take(), self.xfel.clone()) else {
            self.message = Some((true, "xfel is missing: see the note at the bottom.".into()));
            return;
        };
        self.busy = Some(what.into());
        self.message = None;
        self.working.store(true, Ordering::SeqCst);
        let (tx, ctx, working) = (self.tx.clone(), ctx.clone(), self.working.clone());
        std::thread::spawn(move || {
            let mut be = XfelBackend::new(xfel);
            let result = task(&mut session, &mut be);
            working.store(false, Ordering::SeqCst);
            let _ = tx.send(Msg::Done(Box::new(session), result));
            ctx.request_repaint();
        });
    }

    fn receive(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Scanned(found) => self.found = found,
                Msg::Done(session, result) => {
                    self.session = Some(*session);
                    self.busy = None;
                    match result {
                        Ok(outcome) => self.advance(outcome),
                        Err(e) => self.message = Some((true, e)),
                    }
                }
            }
        }
    }

    fn advance(&mut self, outcome: Outcome) {
        self.screen = match outcome {
            Outcome::Probed(info) => {
                let text = format!(
                    "Found the key: {}, {} MiB of flash.",
                    info.chip_name,
                    info.flash_size >> 20
                );
                self.message = Some((false, text));
                Screen::Backup
            }
            Outcome::BackedUp(dir) => {
                self.message = Some((false, format!("Backup kept in {}.", dir.display())));
                Screen::Build
            }
            Outcome::UsedBackup => Screen::Build,
            Outcome::Built(image, vendor) => {
                let mut text = format!("Built {}.", image.display());
                if let Some(v) = vendor {
                    text = format!("{text} {v}");
                }
                self.message = Some((false, text));
                Screen::Review
            }
            Outcome::Flashed(plan) => {
                let parts: Vec<&str> = plan.partitions.iter().map(|p| p.name.as_str()).collect();
                let text = if parts.is_empty() {
                    "Nothing needed writing.".to_owned()
                } else {
                    format!("Wrote {}.", parts.join(", "))
                };
                self.message = Some((false, text));
                Screen::Done
            }
            Outcome::Restored => {
                self.message = Some((
                    false,
                    "The backup is back on the key. Unplug it: it starts as it was.".into(),
                ));
                Screen::Restore
            }
        };
    }
}

/// Looks for devices every two seconds (FEL through xfel, keys running their firmware over USB),
/// except while a task holds the FEL device.
fn spawn_scanner(
    ctx: egui::Context,
    tx: Sender<Msg>,
    profiles: Vec<KeyProfile>,
    xfel: Option<PathBuf>,
    working: Arc<AtomicBool>,
) {
    std::thread::spawn(move || {
        let mut usb = UsbDetector;
        loop {
            if !working.load(Ordering::SeqCst) {
                let mut found = usb.scan(&profiles);
                if let Some(bin) = &xfel {
                    let mut fel = FelDetector {
                        backend: XfelBackend::new(bin.clone()),
                    };
                    let chips = fel.scan(&profiles);
                    // A chip on USB that xfel cannot open: say what this computer lacks.
                    if chips.is_empty() {
                        found.extend(RecoveryUsbDetector.scan(&profiles));
                    }
                    found.extend(chips);
                }
                if tx.send(Msg::Scanned(found)).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

// ---------------------------------------------------------------------------------------
// The window

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.receive();
        let ctx = ui.ctx().clone();
        self.screenshot(&ctx);
        let b = Brand::new();
        egui::Panel::left("steps")
            .exact_size(260.0)
            .resizable(false)
            .frame(Frame::NONE.fill(b.field).inner_margin(Margin::same(24)))
            .show(ui, |ui| self.sidebar(ui, &b));
        egui::CentralPanel::default()
            .frame(
                Frame::NONE
                    .fill(b.ink)
                    .inner_margin(Margin::symmetric(40, 32)),
            )
            .show(ui, |ui| {
                // The brand's corner shapes, behind the content: an ice disc off the corner and a
                // cobalt half-disc hanging from the top edge.
                let r = ui.max_rect();
                let painter = ui.painter();
                painter.circle_filled(
                    Pos2::new(r.right() + 40.0, r.top() - 50.0),
                    105.0,
                    b.accent2,
                );
                let (x, w) = (r.right() - 150.0, 46.0);
                let mut drop = vec![
                    Pos2::new(x, r.top() - 32.0),
                    Pos2::new(x + w, r.top() - 32.0),
                ];
                for i in 0..=16 {
                    let a = std::f32::consts::PI * i as f32 / 16.0;
                    drop.push(Pos2::new(
                        x + w / 2.0 + w / 2.0 * a.cos(),
                        r.top() + 6.0 + w / 2.0 * a.sin(),
                    ));
                }
                painter.add(Shape::convex_polygon(drop, b.accent1, Stroke::NONE));
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.set_max_width(560.0);
                    self.content(ui, &ctx, &b);
                });
            });
    }
}

impl App {
    fn screenshot(&mut self, ctx: &egui::Context) {
        let Some((path, frames)) = &mut self.shot else {
            return;
        };
        *frames += 1;
        if *frames == 20 && std::env::var("CARDROID_FLASHER_SCREEN").as_deref() == Ok("recovery") {
            self.session = self.profiles.first().cloned().map(Session::new);
            self.screen = Screen::Recovery;
        }
        if *frames == 30 {
            let (path, done) = (path.clone(), ctx.clone());
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                egui::ScreenshotCallback::new(move |image| {
                    let (w, h) = (image.size[0] as u32, image.size[1] as u32);
                    let rgba: Vec<u8> = image.pixels.iter().flat_map(|p| p.to_array()).collect();
                    if let Ok(file) = std::fs::File::create(&path) {
                        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
                        enc.set_color(png::ColorType::Rgba);
                        enc.set_depth(png::BitDepth::Eight);
                        if let Ok(mut writer) = enc.write_header() {
                            let _ = writer.write_image_data(&rgba);
                        }
                    }
                    done.send_viewport_cmd(egui::ViewportCommand::Close);
                    done.request_repaint();
                }),
            ));
        }
        ctx.request_repaint();
    }

    fn sidebar(&mut self, ui: &mut egui::Ui, b: &Brand) {
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(40.0), egui::Sense::hover());
            monogram(ui.painter(), rect.min, 40.0, b);
            ui.label(
                RichText::new("Car Droid")
                    .font(display(18.0))
                    .color(b.paper),
            );
        });
        ui.label(RichText::new("Flasher").font(strong(14.0)).color(b.muted));
        ui.add_space(36.0);
        let current = STEPS.iter().position(|(s, _)| *s == self.screen);
        for (i, (screen, label)) in STEPS.iter().enumerate() {
            let done = current.is_some_and(|c| i < c);
            let here = *screen == self.screen;
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(22.0), egui::Sense::hover());
                let fill = if here {
                    b.accent1
                } else if done {
                    b.accent2
                } else {
                    Color32::TRANSPARENT
                };
                ui.painter().circle(
                    rect.center(),
                    10.0,
                    fill,
                    Stroke::new(if here || done { 0.0 } else { 1.5 }, b.muted),
                );
                let colour = if here { b.paper } else { b.muted };
                ui.label(
                    RichText::new(*label)
                        .font(if here {
                            strong(15.0)
                        } else {
                            FontId::proportional(15.0)
                        })
                        .color(colour),
                );
            });
            ui.add_space(10.0);
        }
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            if self.busy.is_none()
                && ui
                    .link(RichText::new("Restore a backup").color(b.accent2))
                    .clicked()
            {
                self.screen = Screen::Restore;
                self.message = None;
            }
        });
    }

    fn title(ui: &mut egui::Ui, b: &Brand, title: &str, text: &str) {
        ui.label(RichText::new(title).font(display(26.0)).color(b.paper));
        ui.add_space(8.0);
        ui.label(RichText::new(text).size(16.0).color(b.muted));
        ui.add_space(20.0);
    }

    fn button(ui: &mut egui::Ui, b: &Brand, label: &str, enabled: bool) -> bool {
        let text = RichText::new(label).font(strong(15.0)).color(if enabled {
            Color32::WHITE
        } else {
            b.muted
        });
        let button = egui::Button::new(text)
            .fill(if enabled { b.accent1 } else { b.panel })
            .corner_radius(CornerRadius::same(24))
            .min_size(Vec2::new(0.0, 44.0));
        ui.add_enabled(enabled, button).clicked()
    }

    fn content(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, b: &Brand) {
        match self.screen {
            Screen::Key => self.key_screen(ui, b),
            Screen::Recovery => self.recovery_screen(ui, ctx, b),
            Screen::Backup => self.backup_screen(ui, ctx, b),
            Screen::Build => self.build_screen(ui, ctx, b),
            Screen::Review => self.review_screen(ui, ctx, b),
            Screen::Flash => {
                Self::title(
                    ui,
                    b,
                    "Writing Car Droid",
                    "Keep the key plugged in and still until this finishes.",
                );
            }
            Screen::Done => {
                Self::title(
                    ui,
                    b,
                    "Your key runs Car Droid",
                    "Unplug it and plug it into the car. On the phone, open Car Droid: its setup guide does the rest.",
                );
                if Self::button(ui, b, "Flash another key", true) {
                    self.session = None;
                    self.screen = Screen::Key;
                }
            }
            Screen::Restore => self.restore_screen(ui, ctx, b),
        }
        if let Some(what) = &self.busy {
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(what).color(b.paper));
            });
        }
        if let Some((error, text)) = &self.message {
            ui.add_space(16.0);
            Frame::NONE
                .fill(if *error {
                    b.error.gamma_multiply(0.18)
                } else {
                    b.panel
                })
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::same(14))
                .show(ui, |ui| {
                    ui.label(RichText::new(text).color(if *error { b.error } else { b.paper }));
                });
        }
        ui.add_space(28.0);
        self.devices(ui, b);
    }

    /// What is plugged in, whatever it is, with what to do.
    fn devices(&self, ui: &mut egui::Ui, b: &Brand) {
        ui.label(
            RichText::new("Plugged in")
                .font(display(13.0))
                .color(b.muted),
        );
        ui.add_space(6.0);
        if self.found.is_empty() {
            ui.label(RichText::new("No supported key yet. Plug one in.").color(b.muted));
        }
        for f in &self.found {
            let name = f
                .profile
                .as_ref()
                .and_then(|id| self.profiles.iter().find(|p| &p.id == id))
                .map_or("A device", |p| p.name.as_str());
            let (state, advice) = match (&f.state, &f.advice) {
                (DeviceState::Recovery(info), Advice::BackUpAndFlash) => (
                    format!(
                        "in recovery mode ({}, {} MiB)",
                        info.chip_name,
                        info.flash_size >> 20
                    ),
                    "Ready to back up and flash.".to_owned(),
                ),
                (DeviceState::Recovery(info), _) => (
                    format!("in recovery mode ({})", info.chip_name),
                    "No profile knows this chip.".to_owned(),
                ),
                (DeviceState::Running { .. }, Advice::Installed(_)) => (
                    "running Car Droid".to_owned(),
                    "Plug it into the car. To update it, put it in recovery mode.".to_owned(),
                ),
                (DeviceState::Running { product }, Advice::EnterRecovery(how)) => (
                    format!("running its own firmware ({product})"),
                    format!("To flash it, unplug it, then: {how}"),
                ),
                (DeviceState::Running { product }, _) => {
                    (format!("running ({product})"), String::new())
                }
                (DeviceState::RecoveryUnreachable { .. }, Advice::SetUp(how)) => (
                    "in recovery mode, but this computer cannot talk to it yet".to_owned(),
                    how.clone(),
                ),
                (DeviceState::RecoveryUnreachable { .. }, _) => {
                    ("in recovery mode".to_owned(), String::new())
                }
            };
            Frame::NONE
                .fill(b.panel)
                .corner_radius(CornerRadius::same(14))
                .inner_margin(Margin::same(14))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(format!("{name}: {state}"))
                            .font(strong(14.0))
                            .color(b.paper),
                    );
                    if !advice.is_empty() {
                        ui.label(RichText::new(advice).color(b.muted));
                    }
                });
            ui.add_space(6.0);
        }
        if self.xfel.is_none() {
            ui.add_space(8.0);
            ui.label(
                RichText::new("xfel was not found: put it beside the flasher, on PATH, or set CARDROID_XFEL. Recovery mode needs it.")
                    .color(b.error),
            );
        }
    }

    fn key_screen(&mut self, ui: &mut egui::Ui, b: &Brand) {
        Self::title(
            ui,
            b,
            "Which key do you have?",
            "Car Droid supports these keys. Pick yours: the next steps follow it.",
        );
        if self.profiles.is_empty() {
            ui.label(
                RichText::new(format!(
                    "No key profiles in {}.",
                    self.paths.profiles.display()
                ))
                .color(b.error),
            );
        }
        for p in self.profiles.clone() {
            let ready = p.payload_ready();
            let resp = Frame::NONE
                .fill(b.panel)
                .corner_radius(CornerRadius::same(16))
                .inner_margin(Margin::same(16))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(&p.name).font(display(16.0)).color(b.paper));
                    ui.label(
                        RichText::new(format!("{} · {} MiB flash", p.chip, p.flash_mib))
                            .color(b.muted),
                    );
                    if !ready {
                        ui.label(
                            RichText::new(format!(
                                "Its Car Droid files are missing ({}).",
                                p.payload.display()
                            ))
                            .color(b.error),
                        );
                    }
                });
            if ready && resp.response.interact(egui::Sense::click()).clicked() {
                self.session = Some(Session::new(p.clone()).with_keys(self.paths.keys.clone()));
                self.screen = Screen::Recovery;
                self.message = None;
            }
            ui.add_space(8.0);
        }
    }

    fn recovery_screen(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, b: &Brand) {
        let Some(profile) = self.session.as_ref().map(|s| s.profile.clone()) else {
            self.screen = Screen::Key;
            return;
        };
        Self::title(ui, b, "Put the key in recovery mode", &profile.fel);
        let here = self.found.iter().any(|f| {
            f.profile.as_deref() == Some(&profile.id) && f.advice == Advice::BackUpAndFlash
        });
        ui.label(
            RichText::new(if here {
                "The key is in recovery mode."
            } else {
                "Waiting for the key in recovery mode…"
            })
            .color(if here { b.accent2 } else { b.muted }),
        );
        ui.add_space(12.0);
        if Self::button(ui, b, "Continue", here && self.busy.is_none()) {
            self.run(ctx, "Identifying the chip…", |s, be| {
                s.probe(be).map(Outcome::Probed).map_err(|e| e.to_string())
            });
        }
    }

    fn backup_screen(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, b: &Brand) {
        Self::title(
            ui,
            b,
            "Back up the key",
            "The whole flash is read three times and kept on this computer, so the key can always go back to how it is now. It takes a few minutes: keep it plugged in.",
        );
        let uid = self
            .session
            .as_ref()
            .and_then(|s| s.info.as_ref())
            .map(|i| i.unique_id.clone())
            .unwrap_or_default();
        let earlier = backups_for(&self.paths.backups, &uid);
        let busy = self.busy.is_some();
        if Self::button(ui, b, "Make a backup", !busy) {
            let (root, date) = (self.paths.backups.clone(), today());
            self.run(ctx, "Reading the flash three times…", move |s, be| {
                s.back_up(be, &root, &date)
                    .map(Outcome::BackedUp)
                    .map_err(|e| e.to_string())
            });
        }
        if !earlier.is_empty() {
            ui.add_space(16.0);
            ui.label(RichText::new("Or use a backup of this key made earlier").color(b.muted));
            for (dir, m) in earlier {
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(format!(
                            "{} ({})",
                            dir.file_name().unwrap_or_default().to_string_lossy(),
                            m.created
                        )),
                    )
                    .clicked()
                {
                    self.run(ctx, "Checking the backup…", move |s, _| {
                        s.use_backup(&dir)
                            .map(|_| Outcome::UsedBackup)
                            .map_err(|e| e.to_string())
                    });
                }
            }
        }
    }

    fn build_screen(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, b: &Brand) {
        Self::title(
            ui,
            b,
            "Build Car Droid for this key",
            "The new firmware is your key's own, from the backup, with the vendor's latest update (downloaded from the vendor) and Car Droid added. Nothing is written to the key yet.",
        );
        if Self::button(ui, b, "Build", self.busy.is_none()) {
            let (out, firmware) = (self.paths.images.clone(), self.paths.firmware.clone());
            self.run(ctx, "Fetching the vendor's update and building…", move |s, be| {
                // The vendor's own package, from the vendor's server on this computer: its
                // partitions go in first, so the recipe meets the version it was written for.
                let update = flasher::vendor::fetch_update(&s.profile, &firmware, &flasher::vendor::Ureq)
                    .map_err(|e| e.to_string())?;
                let image = s.build(&out, update.as_ref().map(|u| u.package.as_path())).map_err(|e| e.to_string())?;
                // Straight on to the plan: it reads the key and writes nothing.
                s.review(be).map_err(|e| e.to_string())?;
                let note = update.map(|u| {
                    if u.tested {
                        format!("Vendor firmware {}.", u.version)
                    } else {
                        format!(
                            "The vendor's firmware is now {}, newer than Car Droid was checked with: review the plan before flashing.",
                            u.version
                        )
                    }
                });
                Ok(Outcome::Built(image, note))
            });
        }
    }

    fn review_screen(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, b: &Brand) {
        let plan = self.session.as_ref().and_then(|s| s.plan.clone());
        Self::title(
            ui,
            b,
            "Ready to write",
            "Only the parts that change are written; the bootloader stays as it is.",
        );
        match &plan {
            Some(p) if p.spans.is_empty() => {
                ui.label(
                    RichText::new("The key already holds this firmware: nothing to write.")
                        .color(b.accent2),
                );
            }
            Some(p) => {
                for part in &p.partitions {
                    ui.label(
                        RichText::new(format!("{}: {} KiB", part.name, part.size / 1024))
                            .color(b.paper),
                    );
                }
                let bytes: u64 = p.spans.iter().map(|s| s.size).sum();
                ui.label(
                    RichText::new(format!("{} KiB written in all.", bytes / 1024)).color(b.muted),
                );
                ui.add_space(12.0);
                ui.label(
                    RichText::new("Keep the key plugged in and still until the end.")
                        .font(strong(15.0))
                        .color(b.accent2),
                );
                ui.add_space(12.0);
                if Self::button(ui, b, "Flash", self.busy.is_none()) {
                    self.screen = Screen::Flash;
                    self.run(ctx, "Writing…", |s, be| {
                        s.flash(be).map(Outcome::Flashed).map_err(|e| e.to_string())
                    });
                }
            }
            None => {
                ui.label(RichText::new("No plan yet.").color(b.muted));
            }
        }
    }

    fn restore_screen(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, b: &Brand) {
        Self::title(
            ui,
            b,
            "Restore a backup",
            "Put the key in recovery mode; then choose one of its backups. Only a backup of this very key can be written back.",
        );
        let fel: Option<FelInfo> = self.found.iter().find_map(|f| match &f.state {
            DeviceState::Recovery(info) => Some(info.clone()),
            DeviceState::Running { .. } | DeviceState::RecoveryUnreachable { .. } => None,
        });
        let Some(info) = fel else {
            ui.label(RichText::new("Waiting for a key in recovery mode…").color(b.muted));
            return;
        };
        let backups = backups_for(&self.paths.backups, &info.unique_id);
        if backups.is_empty() {
            ui.label(
                RichText::new("There is no backup of this key on this computer.").color(b.error),
            );
        }
        for (dir, m) in backups {
            let picked = self.restore_choice.as_ref() == Some(&dir);
            if ui
                .selectable_label(
                    picked,
                    format!(
                        "{} ({})",
                        dir.file_name().unwrap_or_default().to_string_lossy(),
                        m.created
                    ),
                )
                .clicked()
            {
                self.restore_choice = Some(dir.clone());
            }
        }
        ui.add_space(12.0);
        let choice = self.restore_choice.clone();
        if Self::button(ui, b, "Restore", choice.is_some() && self.busy.is_none())
            && let Some(dir) = choice
        {
            // A session for the work thread; the restore checks the chip against the backup.
            let profile = self
                .profiles
                .iter()
                .find(|p| p.matches_chip(&info.chip_name, info.flash_size))
                .cloned();
            if let Some(p) = profile {
                self.session = Some(Session::new(p));
                self.run(ctx, "Writing the backup back…", move |_, be| {
                    restore(be, &dir)
                        .map(|_| Outcome::Restored)
                        .map_err(|e| e.to_string())
                });
            } else {
                self.message = Some((true, "No profile knows this chip.".into()));
            }
        }
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([980.0, 680.0])
            .with_min_inner_size([820.0, 560.0])
            .with_title("Car Droid Flasher"),
        ..Default::default()
    };
    eframe::run_native(
        "Car Droid Flasher",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}
