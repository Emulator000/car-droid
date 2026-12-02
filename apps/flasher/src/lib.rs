// SPDX-License-Identifier: GPL-3.0-or-later
//! Car Droid Flasher: supported keys ([`profiles`]), what is plugged in and what to do with it
//! ([`detect`]), and the steps from a stock key to a Car Droid key ([`wizard`]). The window is
//! `main.rs`.

pub mod detect;
pub mod keys;
pub mod profiles;
pub mod vendor;
pub mod wizard;
