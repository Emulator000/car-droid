// SPDX-License-Identifier: GPL-3.0-or-later
//! The flasher's steps without the window, for tests with a real key: the key in recovery mode is
//! identified, backed up (or its newest backup reused), the vendor's update fetched, Car Droid
//! built, the plan printed, and the plan written only with `--flash`. Paths as the window uses
//! them (`~/CarDroid/…`); payloads from `CARDROID_PAYLOAD` or `local/key`.
//!
//! `cargo run --release -p flasher --example headless -- <profile> [--reuse-backup] [--flash]`

use std::path::{Path, PathBuf};

use cardroid_key::XfelBackend;
use flasher::profiles::load_profiles;
use flasher::vendor::{Ureq, fetch_update};
use flasher::wizard::{Session, backups_for, today};

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let id = args
        .first()
        .ok_or("usage: headless <profile> [--reuse-backup] [--flash]")?;
    let reuse = args.iter().any(|a| a == "--reuse-backup");
    let write = args.iter().any(|a| a == "--flash");
    let home = cardroid_usb::known::home_dir()
        .ok_or("no home folder")?
        .join("CarDroid");
    let payload = std::env::var_os("CARDROID_PAYLOAD")
        .map_or_else(|| PathBuf::from("local/key"), PathBuf::from);
    let profiles =
        load_profiles(Path::new("profiles/keys"), &payload).map_err(|e| e.to_string())?;
    let profile = profiles
        .into_iter()
        .find(|p| &p.id == id)
        .ok_or("no such profile")?;
    println!(
        "key: {} (payload {})",
        profile.name,
        profile.payload.display()
    );
    let mut be = XfelBackend::new(XfelBackend::locate().ok_or("xfel not found")?);
    let mut s = Session::new(profile).with_keys(home.join("keys"));
    let info = s.probe(&mut be).map_err(|e| e.to_string())?;
    println!(
        "found: {} with {} MiB of flash",
        info.chip_name,
        info.flash_size >> 20
    );
    let earlier = backups_for(&home.join("backups"), &info.unique_id);
    match earlier.first() {
        Some((dir, m)) if reuse => {
            s.use_backup(dir).map_err(|e| e.to_string())?;
            println!("backup: reusing {} ({})", dir.display(), m.created);
        }
        _ => {
            println!("backup: reading the flash three times…");
            let dir = s
                .back_up(&mut be, &home.join("backups"), &today())
                .map_err(|e| e.to_string())?;
            println!("backup: kept in {}", dir.display());
        }
    }
    let update =
        fetch_update(&s.profile, &home.join("firmware"), &Ureq).map_err(|e| e.to_string())?;
    if let Some(u) = &update {
        println!(
            "vendor: {} ({}){}",
            u.version,
            u.package.display(),
            if u.tested {
                ""
            } else {
                " NOT the tested version"
            }
        );
    }
    let image = s
        .build(
            &home.join("images"),
            update.as_ref().map(|u| u.package.as_path()),
        )
        .map_err(|e| e.to_string())?;
    println!("built: {}", image.display());
    let plan = s.review(&mut be).map_err(|e| e.to_string())?;
    for p in &plan.partitions {
        println!("plan: write {} ({} KiB)", p.name, p.size / 1024);
    }
    for p in &plan.drifted {
        println!(
            "plan: keep {} as it is on the key (changed since the backup)",
            p.name
        );
    }
    if plan.spans.is_empty() {
        println!("plan: nothing to write");
        return Ok(());
    }
    if !write {
        println!("review only: run again with --flash to write");
        return Ok(());
    }
    let done = s.flash(&mut be).map_err(|e| e.to_string())?;
    println!(
        "flashed: {}",
        done.partitions
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    );
    Ok(())
}
