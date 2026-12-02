// SPDX-License-Identifier: GPL-3.0-or-later
//! The flasher's wizard end to end on a file-backed key: no hardware.

use std::fs;
use std::path::Path;
use std::process::Command;

use cardroid_key::{FelInfo, FileBackend};
use flasher::profiles::{KeyProfile, load_profiles};
use flasher::wizard::{Session, WizardError, backups_for};

/// squashfs-tools runs a thread per CPU; tests that run it take turns.
static TOOLS: std::sync::Mutex<()> = std::sync::Mutex::new(());

const SPEC: &[u8] = b"mtdparts=spi0.0:64K(boot),960K(customer),0K(UDISK)";
const SIZE: usize = 1024 * 1024;

/// A key's flash: a boot area with the partition string, then a SquashFS customer partition.
fn key_image(dir: &Path) -> Vec<u8> {
    let tree = dir.join("tree");
    fs::create_dir_all(tree.join("app")).unwrap();
    fs::write(tree.join("app/run.sh"), "#!/bin/sh\nexit 0\n").unwrap();
    let sq = dir.join("customer.sqsh");
    let st = Command::new("mksquashfs")
        .arg(&tree)
        .arg(&sq)
        .args([
            "-noappend",
            "-all-root",
            "-no-progress",
            "-quiet",
            "-no-xattrs",
        ])
        .args(["-comp", "xz", "-b", "131072"])
        .status()
        .unwrap();
    assert!(st.success());
    let sq = fs::read(sq).unwrap();
    let mut img: Vec<u8> = (0..SIZE).map(|i| (i % 251) as u8).collect();
    img[..8].copy_from_slice(b"ANDROID!");
    img[0x100..0x100 + SPEC.len()].copy_from_slice(SPEC);
    img[0x100 + SPEC.len()] = 0;
    let customer = &mut img[64 * 1024..64 * 1024 + 960 * 1024];
    customer.fill(0xFF);
    customer[..sq.len()].copy_from_slice(&sq);
    img
}

fn info(uid: &str) -> FelInfo {
    FelInfo {
        chip_id: 0x1663,
        chip_name: "F1C100S".into(),
        unique_id: uid.into(),
        flash_size: SIZE as u64,
    }
}

/// A profile with its payload: a recipe that puts the agent and edits the start script.
fn profile(dir: &Path) -> KeyProfile {
    let profiles = dir.join("profiles");
    let payload = dir.join("payload");
    fs::create_dir_all(profiles.join("testkey")).unwrap();
    fs::create_dir_all(payload.join("testkey")).unwrap();
    fs::write(
        profiles.join("testkey/key.toml"),
        "name = \"Test key\"\nfel = \"Hold the button while plugging it in.\"\nchip = \"F1C100S\"\nflash_mib = 1\n",
    )
    .unwrap();
    fs::write(payload.join("testkey/agent"), "the agent").unwrap();
    fs::write(
        payload.join("testkey/recipe.toml"),
        "partition = \"customer\"\n[[op]]\nkind = \"put\"\nsrc = \"agent\"\ndst = \"app/cardroid/agent\"\nmode = \"0755\"\n[[op]]\nkind = \"replace_line\"\nfile = \"app/run.sh\"\nfind = \"exit 0\"\nreplace = \"exit 3\"\n",
    )
    .unwrap();
    load_profiles(&profiles, &payload).unwrap().remove(0)
}

fn device(dir: &Path, img: &[u8], uid: &str) -> FileBackend {
    let path = dir.join("device.img");
    fs::write(&path, img).unwrap();
    FileBackend::new(path, info(uid))
}

#[test]
fn profiles_come_from_folders_with_a_key_toml() {
    let d = tempfile::tempdir().unwrap();
    let p = profile(d.path());
    assert_eq!(p.id, "testkey");
    assert_eq!(p.name, "Test key");
    assert_eq!(p.chip, "F1C100S");
    assert!(p.payload_ready(), "the payload has its recipe");
    // A folder without key.toml is not a supported key.
    fs::create_dir_all(d.path().join("profiles/other")).unwrap();
    assert_eq!(
        load_profiles(&d.path().join("profiles"), &d.path().join("payload"))
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn backs_up_builds_reviews_and_flashes_only_what_changes() {
    let _g = TOOLS.lock().unwrap_or_else(|e| e.into_inner());
    let d = tempfile::tempdir().unwrap();
    let img = key_image(d.path());
    let mut be = device(d.path(), &img, "uid-1");
    let mut s = Session::new(profile(d.path()));
    let found = s.probe(&mut be).unwrap();
    assert_eq!(found.unique_id, "uid-1");
    let backup = s
        .back_up(&mut be, &d.path().join("backups"), "2000-01-01")
        .unwrap();
    assert!(backup.join("flash.bin").exists());
    assert_eq!(backups_for(&d.path().join("backups"), "uid-1").len(), 1);
    let image = s.build(&d.path().join("out"), None).unwrap();
    assert_eq!(fs::metadata(&image).unwrap().len(), SIZE as u64);
    let plan = s.review(&mut be).unwrap();
    assert_eq!(
        plan.partitions
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>(),
        ["customer"]
    );
    assert_eq!(
        fs::read(d.path().join("device.img")).unwrap(),
        img,
        "review writes nothing"
    );
    s.flash(&mut be).unwrap();
    let after = fs::read(d.path().join("device.img")).unwrap();
    assert_eq!(
        after[..64 * 1024],
        img[..64 * 1024],
        "the boot area is untouched"
    );
    assert_eq!(
        after,
        fs::read(&image).unwrap(),
        "the key holds the new image"
    );
}

#[test]
fn refuses_a_chip_the_profile_does_not_expect() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("device.img");
    fs::write(&path, vec![0u8; SIZE]).unwrap();
    let mut be = FileBackend::new(
        path,
        FelInfo {
            chip_name: "V3S".into(),
            ..info("uid-1")
        },
    );
    let mut s = Session::new(profile(d.path()));
    assert!(matches!(
        s.probe(&mut be),
        Err(WizardError::UnexpectedChip { .. })
    ));
}

#[test]
fn will_not_flash_without_a_backup_or_a_review() {
    let _g = TOOLS.lock().unwrap_or_else(|e| e.into_inner());
    let d = tempfile::tempdir().unwrap();
    let img = key_image(d.path());
    let mut be = device(d.path(), &img, "uid-1");
    let mut s = Session::new(profile(d.path()));
    s.probe(&mut be).unwrap();
    assert!(matches!(
        s.build(&d.path().join("out"), None),
        Err(WizardError::NoBackup)
    ));
    s.back_up(&mut be, &d.path().join("backups"), "2000-01-01")
        .unwrap();
    s.build(&d.path().join("out"), None).unwrap();
    assert!(matches!(s.flash(&mut be), Err(WizardError::NotReviewed)));
    assert_eq!(fs::read(d.path().join("device.img")).unwrap(), img);
}

#[test]
fn another_keys_backup_is_refused() {
    let _g = TOOLS.lock().unwrap_or_else(|e| e.into_inner());
    let d = tempfile::tempdir().unwrap();
    let img = key_image(d.path());
    let mut first = device(d.path(), &img, "uid-1");
    let mut s = Session::new(profile(d.path()));
    s.probe(&mut first).unwrap();
    let backup = s
        .back_up(&mut first, &d.path().join("backups"), "2000-01-01")
        .unwrap();
    let other_dir = d.path().join("other");
    fs::create_dir_all(&other_dir).unwrap();
    let mut other = device(&other_dir, &img, "uid-2");
    let mut s2 = Session::new(profile(d.path()));
    s2.probe(&mut other).unwrap();
    assert!(matches!(s2.use_backup(&backup), Err(WizardError::OtherKey)));
    assert!(backups_for(&d.path().join("backups"), "uid-2").is_empty());
}

#[test]
fn advice_follows_the_state_whatever_the_device() {
    use flasher::detect::{Advice, CAR_DROID_PRODUCT, DeviceState, advise};
    let d = tempfile::tempdir().unwrap();
    let mut p = profile(d.path());
    p.usb_products = vec!["smartBox".into(), CAR_DROID_PRODUCT.into()];
    let profiles = vec![p];
    // Recovery mode, the profile's chip and flash: back up and flash.
    let (who, advice) = advise(
        &DeviceState::Recovery(FelInfo {
            flash_size: 1024 * 1024,
            ..info("u")
        }),
        &profiles,
    );
    assert_eq!(
        (who.map(|p| p.id.as_str()), advice),
        (Some("testkey"), Advice::BackUpAndFlash)
    );
    // Another chip in recovery mode: not supported.
    let (who, advice) = advise(
        &DeviceState::Recovery(FelInfo {
            chip_name: "V3S".into(),
            ..info("u")
        }),
        &profiles,
    );
    assert_eq!((who, advice), (None, Advice::Unsupported));
    // Running stock: how to enter recovery mode, in the profile's words.
    let (_, advice) = advise(
        &DeviceState::Running {
            product: "smartBox".into(),
        },
        &profiles,
    );
    assert_eq!(
        advice,
        Advice::EnterRecovery("Hold the button while plugging it in.".into())
    );
    // Running Car Droid: installed.
    let (_, advice) = advise(
        &DeviceState::Running {
            product: CAR_DROID_PRODUCT.into(),
        },
        &profiles,
    );
    assert!(matches!(advice, Advice::Installed(_)));
    // A phone or anything else running: not a supported key.
    let (_, advice) = advise(
        &DeviceState::Running {
            product: "Pixel 9".into(),
        },
        &profiles,
    );
    assert_eq!(advice, Advice::Unsupported);
}

#[test]
fn the_smartbox_profile_reads() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../profiles/keys");
    let all = load_profiles(&root, Path::new("/nonexistent")).unwrap();
    let sb = all
        .iter()
        .find(|p| p.id == "smartbox")
        .expect("smartbox has a key.toml");
    assert_eq!(sb.chip, "V851/V853");
    assert!(sb.matches_chip("V851/V853", 16 * 1024 * 1024));
    assert!(sb.usb_products.iter().any(|p| p == "CarDroid"));
    // The boot ROM's id in recovery mode, to explain a missing driver or permission.
    assert_eq!(sb.recovery_usb, vec![(0x1f3a, 0xefe8)]);
}

#[test]
fn a_chip_xfel_cannot_open_gets_the_setup_step() {
    use flasher::detect::{Advice, DeviceState, advise, setup_advice};
    let d = tempfile::tempdir().unwrap();
    let profiles = vec![profile(d.path())];
    let usb = (0x1f3a, 0xefe8);
    let (who, advice) = advise(
        &DeviceState::RecoveryUnreachable { usb, driver: None },
        &profiles,
    );
    assert_eq!(who, None);
    let Advice::SetUp(how) = advice else {
        panic!("{advice:?}")
    };
    assert_eq!(how, setup_advice(usb, None));
    // What to do, in this system's terms.
    if cfg!(windows) {
        assert!(how.contains("Zadig") && how.contains("1F3A EFE8"), "{how}");
        assert!(!setup_advice(usb, Some("WinUSB")).contains("Zadig"));
    } else if cfg!(target_os = "linux") {
        assert!(how.contains("71-allwinner-fel.rules"), "{how}");
    }
}

#[test]
fn a_recovery_usb_id_must_be_one() {
    let d = tempfile::tempdir().unwrap();
    let profiles = d.path().join("profiles/k");
    fs::create_dir_all(&profiles).unwrap();
    fs::write(
        profiles.join("key.toml"),
        "name = \"K\"\nfel = \"x\"\nchip = \"c\"\nflash_mib = 1\n[detect]\nrecovery_usb = [\"1f3a\"]\n",
    )
    .unwrap();
    assert!(load_profiles(&d.path().join("profiles"), d.path()).is_err());
}

#[test]
fn today_is_a_date() {
    let t = flasher::wizard::today();
    assert_eq!(t.len(), 10);
    assert!(t.starts_with("20"), "{t}");
}

#[test]
fn each_key_gets_its_own_secret_kept_across_builds() {
    let _g = TOOLS.lock().unwrap_or_else(|e| e.into_inner());
    let d = tempfile::tempdir().unwrap();
    let img = key_image(d.path());
    // The recipe also puts the key's own files.
    let p = profile(d.path());
    let recipe = fs::read_to_string(p.recipe()).unwrap()
        + "[[op]]\nkind = \"put\"\nsrc = \"pairing.token\"\ndst = \"app/cardroid/pairing.token\"\nmode = \"0600\"\n";
    fs::write(p.recipe(), recipe).unwrap();
    let keys = d.path().join("keys");
    let build = |uid: &str, out: &str| {
        let dir = d.path().join(uid);
        fs::create_dir_all(&dir).unwrap();
        let mut be = device(&dir, &img, uid);
        let mut s = Session::new(p.clone()).with_keys(keys.clone());
        s.probe(&mut be).unwrap();
        s.back_up(
            &mut be,
            &d.path().join(format!("backups-{uid}-{out}")),
            "2000-01-01",
        )
        .unwrap();
        let image = s.build(&d.path().join(out), None).unwrap();
        let built = fs::read(image).unwrap();
        let layout = cardroid_key::FlashLayout::discover(&built).unwrap();
        let tree = d.path().join(format!("{out}-tree"));
        cardroid_key::unpack_partition(&built, &layout, "customer", &tree).unwrap();
        fs::read(tree.join("customer/app/cardroid/pairing.token")).unwrap()
    };
    let first = build("aaaa01", "out1");
    let again = build("aaaa01", "out2");
    let other = build("bbbb02", "out3");
    assert_eq!(first.len(), 32);
    assert_eq!(first, again, "the same key keeps its token");
    assert_ne!(first, other, "another key gets its own");
    assert!(
        fs::read(keys.join("aaaa01/hu_cert.pem"))
            .unwrap()
            .starts_with(b"-----BEGIN CERTIFICATE-----")
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::File::open(keys.join("aaaa01/pairing.token"))
            .unwrap()
            .metadata()
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
