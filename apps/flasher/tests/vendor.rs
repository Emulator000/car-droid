// SPDX-License-Identifier: GPL-3.0-or-later
//! The vendor's update: fetched once from the vendor's own server, checked, and written into the
//! image before the recipe, so a key that already runs Car Droid is rebuilt, not patched twice.

use std::cell::RefCell;
use std::fs;
use std::path::Path;
use std::process::Command;

use cardroid_key::{FelInfo, FileBackend, FlashLayout, unpack_partition};
use flasher::profiles::load_profiles;
use flasher::vendor::{Http, fetch_update};
use flasher::wizard::{Session, WizardError};
use md5::{Digest, Md5};

static TOOLS: std::sync::Mutex<()> = std::sync::Mutex::new(());
const SPEC: &[u8] = b"mtdparts=spi0.0:64K(boot),960K(customer),0K(UDISK)";
const SIZE: usize = 1024 * 1024;

/// A fake server: answers from a table and counts what was asked.
struct Fake {
    pages: Vec<(String, Vec<u8>)>,
    asked: RefCell<Vec<String>>,
}

impl Http for Fake {
    fn get(&self, url: &str, _limit: u64) -> Result<Vec<u8>, String> {
        self.asked.borrow_mut().push(url.to_owned());
        self.pages
            .iter()
            .find(|(u, _)| u == url)
            .map(|(_, b)| b.clone())
            .ok_or_else(|| "404".to_owned())
    }
}

/// A vendor OTA package (`<md5>  update.swu` and a cpio newc archive with crc sums).
fn package(entries: &[(&str, &[u8])]) -> Vec<u8> {
    fn entry(out: &mut Vec<u8>, name: &str, mode: u32, data: &[u8]) {
        let sum = data.iter().fold(0u32, |a, b| a.wrapping_add(u32::from(*b)));
        let mut h = String::from("070702");
        for f in [
            1,
            mode,
            0,
            0,
            1,
            0,
            data.len() as u32,
            0,
            0,
            0,
            0,
            name.len() as u32 + 1,
            sum,
        ] {
            h.push_str(&format!("{f:08X}"));
        }
        out.extend_from_slice(h.as_bytes());
        out.extend_from_slice(name.as_bytes());
        out.push(0);
        while !out.len().is_multiple_of(4) {
            out.push(0);
        }
        out.extend_from_slice(data);
        while !out.len().is_multiple_of(4) {
            out.push(0);
        }
    }
    let mut cpio = Vec::new();
    for (n, d) in entries {
        entry(&mut cpio, n, 0o100644, d);
    }
    entry(&mut cpio, "TRAILER!!!", 0, b"");
    let mut img = format!("{}  update.swu\n", hex::encode(Md5::digest(&cpio))).into_bytes();
    img.extend_from_slice(&cpio);
    img
}

fn squash(dir: &Path, name: &str, run_sh: &str, agent: bool) -> Vec<u8> {
    let tree = dir.join(name);
    fs::create_dir_all(tree.join("app/cardroid")).unwrap();
    fs::write(tree.join("app/run.sh"), run_sh).unwrap();
    if agent {
        fs::write(tree.join("app/cardroid/agent"), "an old agent").unwrap();
    }
    let out = dir.join(format!("{name}.sqsh"));
    let st = Command::new("mksquashfs")
        .arg(&tree)
        .arg(&out)
        .args([
            "-noappend",
            "-all-root",
            "-no-progress",
            "-quiet",
            "-no-xattrs",
            "-comp",
            "xz",
            "-b",
            "131072",
        ])
        .status()
        .unwrap();
    assert!(st.success());
    fs::read(out).unwrap()
}

/// A profile with a payload and a vendor.toml on a fake server.
fn setup(dir: &Path) -> flasher::profiles::KeyProfile {
    let profiles = dir.join("profiles/testkey");
    let payload = dir.join("payload/testkey");
    fs::create_dir_all(&profiles).unwrap();
    fs::create_dir_all(&payload).unwrap();
    fs::write(
        profiles.join("key.toml"),
        "name = \"Test key\"\nfel = \"Hold the button.\"\nchip = \"F1C100S\"\nflash_mib = 1\n",
    )
    .unwrap();
    fs::write(
        profiles.join("vendor.toml"),
        "version_url = \"https://vendor.example/v.json\"\ntested_version = \"2.0\"\n[parts]\ncustomer = \"customer\"\n",
    )
    .unwrap();
    fs::write(payload.join("agent"), "the new agent").unwrap();
    fs::write(
        payload.join("recipe.toml"),
        "partition = \"customer\"\n[[op]]\nkind = \"put\"\nsrc = \"agent\"\ndst = \"app/cardroid/agent\"\nmode = \"0755\"\n[[op]]\nkind = \"replace_line\"\nfile = \"app/run.sh\"\nfind = \"exit 0\"\nreplace = \"exit 3\"\n",
    )
    .unwrap();
    load_profiles(&dir.join("profiles"), &dir.join("payload"))
        .unwrap()
        .remove(0)
}

fn json(url: &str) -> Vec<u8> {
    format!("{{\"appver\": \"2.0\", \"url\": \"{url}\", \"test\": {{\"appver\": \"9.9\"}}}}")
        .into_bytes()
}

#[test]
fn downloads_the_vendors_package_once_and_keeps_it() {
    let d = tempfile::tempdir().unwrap();
    let profile = setup(d.path());
    let pkg = package(&[("sw-description", b"x"), ("customer", b"fresh")]);
    let fake = Fake {
        pages: vec![
            (
                "https://vendor.example/v.json".into(),
                json("https://vendor.example/pkg/update.img"),
            ),
            ("https://vendor.example/pkg/update.img".into(), pkg.clone()),
        ],
        asked: RefCell::new(Vec::new()),
    };
    let firmware = d.path().join("firmware");
    let got = fetch_update(&profile, &firmware, &fake).unwrap().unwrap();
    assert_eq!(got.version, "2.0");
    assert!(got.tested);
    assert_eq!(fs::read(&got.package).unwrap(), pkg);
    fetch_update(&profile, &firmware, &fake).unwrap();
    let downloads = fake
        .asked
        .borrow()
        .iter()
        .filter(|u| u.ends_with("update.img"))
        .count();
    assert_eq!(downloads, 1, "kept, not downloaded again");
}

#[test]
fn refuses_a_package_elsewhere_or_broken() {
    let d = tempfile::tempdir().unwrap();
    let profile = setup(d.path());
    let elsewhere = Fake {
        pages: vec![(
            "https://vendor.example/v.json".into(),
            json("https://evil.example/update.img"),
        )],
        asked: RefCell::new(Vec::new()),
    };
    assert!(matches!(
        fetch_update(&profile, &d.path().join("f"), &elsewhere),
        Err(WizardError::Vendor(_))
    ));
    let mut broken = package(&[("customer", b"fresh")]);
    let last = broken.len() - 1;
    broken[last] ^= 1;
    let corrupt = Fake {
        pages: vec![
            (
                "https://vendor.example/v.json".into(),
                json("https://vendor.example/u.img"),
            ),
            ("https://vendor.example/u.img".into(), broken),
        ],
        asked: RefCell::new(Vec::new()),
    };
    assert!(matches!(
        fetch_update(&profile, &d.path().join("f"), &corrupt),
        Err(WizardError::Vendor(_))
    ));
    assert!(
        fs::read_dir(d.path().join("f/testkey"))
            .map(|r| r.flatten().all(|e| e.file_name() != "2.0"))
            .unwrap_or(true)
    );
}

#[test]
fn a_key_already_running_car_droid_is_rebuilt_from_the_vendors_partition() {
    let _g = TOOLS.lock().unwrap_or_else(|e| e.into_inner());
    let d = tempfile::tempdir().unwrap();
    let profile = setup(d.path());
    // The key already runs an older Car Droid: its customer partition is patched.
    let patched = squash(d.path(), "patched", "#!/bin/sh\nexit 3\n", true);
    let mut img: Vec<u8> = (0..SIZE).map(|i| (i % 251) as u8).collect();
    img[..8].copy_from_slice(b"ANDROID!");
    img[0x100..0x100 + SPEC.len()].copy_from_slice(SPEC);
    img[0x100 + SPEC.len()] = 0;
    let customer = &mut img[64 * 1024..SIZE];
    customer.fill(0xFF);
    customer[..patched.len()].copy_from_slice(&patched);
    let dev = d.path().join("device.img");
    fs::write(&dev, &img).unwrap();
    let mut be = FileBackend::new(
        dev,
        FelInfo {
            chip_id: 1,
            chip_name: "F1C100S".into(),
            unique_id: "uid-1".into(),
            flash_size: SIZE as u64,
        },
    );
    let fresh = squash(d.path(), "fresh", "#!/bin/sh\nexit 0\n", false);
    let pkg_path = d.path().join("update.img");
    fs::write(
        &pkg_path,
        package(&[("sw-description", b"x"), ("customer", &fresh)]),
    )
    .unwrap();
    let mut s = Session::new(profile);
    s.probe(&mut be).unwrap();
    s.back_up(&mut be, &d.path().join("backups"), "2000-01-01")
        .unwrap();
    // Without the vendor's partition the recipe meets an already patched file and stops.
    assert!(s.build(&d.path().join("out"), None).is_err());
    // With it, the recipe applies once to the vendor's fresh partition.
    let image = s.build(&d.path().join("out"), Some(&pkg_path)).unwrap();
    let built = fs::read(image).unwrap();
    let layout = FlashLayout::discover(&built).unwrap();
    let tree = d.path().join("check");
    unpack_partition(&built, &layout, "customer", &tree).unwrap();
    assert_eq!(
        fs::read_to_string(tree.join("customer/app/run.sh")).unwrap(),
        "#!/bin/sh\nexit 3\n"
    );
    assert_eq!(
        fs::read_to_string(tree.join("customer/app/cardroid/agent")).unwrap(),
        "the new agent"
    );
}
