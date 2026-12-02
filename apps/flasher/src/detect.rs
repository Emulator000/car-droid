// SPDX-License-Identifier: GPL-3.0-or-later
//! What is plugged in, in what state, and what to do with it, whatever the device: each
//! [`Detector`] knows one way a device shows up (a chip in FEL recovery mode, a key running its
//! firmware and waiting for a car; later a Raspberry Pi's USB boot or an SD card) and reports
//! [`Found`] devices; [`advise`] turns a state into the next step. Keys are recognised by
//! behaviour and by their profile's data, never by a vendor/product id list (rule 4).

use cardroid_key::{FelBackend, FelInfo};

use crate::profiles::KeyProfile;

/// The name a key running Car Droid shows (its profile's `device_name`).
pub const CAR_DROID_PRODUCT: &str = "CarDroid";

/// What a device is doing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceState {
    /// A chip in its boot ROM's recovery (FEL) mode: it can be read and written.
    Recovery(FelInfo),
    /// A key running its firmware, waiting for a car: `product` as it names itself on USB.
    Running { product: String },
    /// A chip in recovery mode that shows on USB (with a profile's `recovery_usb` id, `usb`) but
    /// that xfel cannot open: this computer lacks something; `driver` is what Windows bound to it.
    RecoveryUnreachable {
        usb: (u16, u16),
        driver: Option<String>,
    },
}

/// What to do next with a device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Advice {
    /// In recovery mode and supported: back it up, then flash.
    BackUpAndFlash,
    /// Running stock firmware: unplug it and put it in recovery mode (the profile's words).
    EnterRecovery(String),
    /// Already runs Car Droid: plug it into the car; recovery mode updates it.
    Installed(String),
    /// Something this computer needs first (a driver, a permission), in the user's words.
    SetUp(String),
    /// A device of a kind no profile describes.
    Unsupported,
}

/// What a computer needs before xfel can open the chip with USB id `usb` in recovery mode, in
/// the user's words: on Windows the WinUSB driver (`driver` is the one Windows bound, if any), on
/// Linux the udev rule; elsewhere nothing is known to be missing.
pub fn setup_advice(usb: (u16, u16), driver: Option<&str>) -> String {
    if cfg!(windows) {
        if driver.is_some_and(|d| d.eq_ignore_ascii_case("winusb")) {
            "It has the WinUSB driver, but xfel could not open it: unplug it and put it in \
             recovery mode again."
                .into()
        } else {
            format!(
                "Windows has no driver for it yet. Once: run Zadig (zadig.akeo.ie), choose \
                 Options > List All Devices, pick the device with USB ID {:04X} {:04X}, choose \
                 WinUSB and Install Driver. Then unplug the key and put it in recovery mode \
                 again. README.txt has the steps.",
                usb.0, usb.1
            )
        }
    } else if cfg!(target_os = "linux") {
        "Your user may not open it yet. Once: sudo cp udev/71-allwinner-fel.rules \
         /etc/udev/rules.d/ && sudo udevadm control --reload, then unplug the key and put it in \
         recovery mode again."
            .into()
    } else {
        "xfel could not open it: unplug it and put it in recovery mode again.".into()
    }
}

/// One device found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// Which detector saw it.
    pub detector: &'static str,
    pub state: DeviceState,
    /// The supported key it is, when a profile recognises it.
    pub profile: Option<String>,
    pub advice: Advice,
}

/// The profile and the advice for a device in `state`.
pub fn advise<'a>(
    state: &DeviceState,
    profiles: &'a [KeyProfile],
) -> (Option<&'a KeyProfile>, Advice) {
    match state {
        DeviceState::Recovery(info) => {
            match profiles
                .iter()
                .find(|p| p.matches_chip(&info.chip_name, info.flash_size))
            {
                Some(p) => (Some(p), Advice::BackUpAndFlash),
                None => (None, Advice::Unsupported),
            }
        }
        DeviceState::Running { product } => {
            let p = profiles
                .iter()
                .find(|p| p.usb_products.iter().any(|n| n == product));
            match (p, product == CAR_DROID_PRODUCT) {
                (Some(p), true) => (Some(p), Advice::Installed(p.fel.clone())),
                (None, true) => (None, Advice::Installed(String::new())),
                (Some(p), false) => (Some(p), Advice::EnterRecovery(p.fel.clone())),
                (None, false) => (None, Advice::Unsupported),
            }
        }
        DeviceState::RecoveryUnreachable { usb, driver } => {
            (None, Advice::SetUp(setup_advice(*usb, driver.as_deref())))
        }
    }
}

/// One way devices show up.
pub trait Detector {
    /// Its name, for the log.
    fn name(&self) -> &'static str;
    /// The devices it sees now.
    fn scan(&mut self, profiles: &[KeyProfile]) -> Vec<Found>;
}

fn found(detector: &'static str, state: DeviceState, profiles: &[KeyProfile]) -> Found {
    let (profile, advice) = advise(&state, profiles);
    Found {
        detector,
        state,
        profile: profile.map(|p| p.id.clone()),
        advice,
    }
}

/// A chip in FEL recovery mode, through a [`FelBackend`] (xfel on a real computer).
pub struct FelDetector<B: FelBackend> {
    pub backend: B,
}

impl<B: FelBackend> Detector for FelDetector<B> {
    fn name(&self) -> &'static str {
        "recovery mode"
    }

    fn scan(&mut self, profiles: &[KeyProfile]) -> Vec<Found> {
        match self.backend.info() {
            Ok(info) => vec![found(self.name(), DeviceState::Recovery(info), profiles)],
            Err(_) => Vec::new(),
        }
    }
}

/// Keys running their firmware: USB devices that could start Android Auto's accessory mode
/// (`cardroid_usb::candidate::is_candidate`), named by their USB product string.
pub struct UsbDetector;

impl Detector for UsbDetector {
    fn name(&self) -> &'static str {
        "USB"
    }

    fn scan(&mut self, profiles: &[KeyProfile]) -> Vec<Found> {
        let Ok(devices) = nusb_list() else {
            return Vec::new();
        };
        devices
            .into_iter()
            .filter(cardroid_usb::candidate::is_candidate)
            .filter_map(|d| d.product.clone())
            .map(|product| found(self.name(), DeviceState::Running { product }, profiles))
            // Phones are candidates too: only devices a profile recognises are shown.
            .filter(|f| f.advice != Advice::Unsupported)
            .collect()
    }
}

/// Chips in recovery mode that show on USB with a profile's `recovery_usb` id. Only meaningful when
/// the [`FelDetector`] sees nothing: then xfel cannot open them, and [`setup_advice`] says why.
pub struct RecoveryUsbDetector;

impl Detector for RecoveryUsbDetector {
    fn name(&self) -> &'static str {
        "recovery mode on USB"
    }

    fn scan(&mut self, profiles: &[KeyProfile]) -> Vec<Found> {
        use nusb::MaybeFuture;
        let ids: Vec<(u16, u16)> = profiles
            .iter()
            .flat_map(|p| p.recovery_usb.iter().copied())
            .collect();
        let Ok(list) = nusb::list_devices().wait() else {
            return Vec::new();
        };
        list.filter(|i| ids.contains(&(i.vendor_id(), i.product_id())))
            .map(|i| {
                #[cfg(windows)]
                let driver = i.driver().map(str::to_owned);
                #[cfg(not(windows))]
                let driver = {
                    let _ = &i;
                    None
                };
                let usb = (i.vendor_id(), i.product_id());
                found(
                    self.name(),
                    DeviceState::RecoveryUnreachable { usb, driver },
                    profiles,
                )
            })
            .collect()
    }
}

fn nusb_list() -> Result<Vec<cardroid_usb::candidate::DeviceSummary>, std::io::Error> {
    use nusb::MaybeFuture;
    let list = nusb::list_devices().wait().map_err(std::io::Error::other)?;
    Ok(list
        .map(|i| cardroid_usb::candidate::DeviceSummary::from_info(&i))
        .collect())
}
