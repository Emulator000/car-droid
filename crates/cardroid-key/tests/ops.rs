use std::fs;
use std::path::{Path, PathBuf};

use cardroid_key::{
    BackupManifest, DriftPolicy, FelBackend, FelInfo, FileBackend, FlashLayout, FlashPlan,
    OpsError, PartitionChange, Span, dump, flash, plan_flash, restore, verify_backup,
};

const SIZE: usize = 1024 * 1024;
const SPEC: &[u8] = b"mtdparts=spi0.0:64K(boot),256K(rootfs),0K(UDISK)";

/// 1 MiB synthetic flash: boot at 0 (with the partition string), rootfs at 64K, UDISK after.
fn image() -> Vec<u8> {
    let mut img: Vec<u8> = (0..SIZE).map(|i| (i % 251) as u8).collect();
    img[..8].copy_from_slice(b"ANDROID!");
    img[0x100..0x100 + SPEC.len()].copy_from_slice(SPEC);
    img[0x100 + SPEC.len()] = 0;
    img[64 * 1024..64 * 1024 + 4].copy_from_slice(b"hsqs");
    img
}

fn info(uid: &str) -> FelInfo {
    FelInfo {
        chip_id: 0x1681,
        chip_name: "TEST-SOC".into(),
        unique_id: uid.into(),
        flash_size: SIZE as u64,
    }
}

fn device(dir: &Path, img: &[u8], uid: &str) -> FileBackend {
    let path = dir.join("device.img");
    fs::write(&path, img).unwrap();
    FileBackend::new(path, info(uid))
}

fn make_backup(root: &Path, img: &[u8]) -> PathBuf {
    let mut be = device(root, img, "uid-1");
    dump(&mut be, &root.join("backup"), "key", "2026-11-30")
        .unwrap()
        .0
}

fn patched(img: &[u8]) -> Vec<u8> {
    let mut new = img.to_vec();
    new[64 * 1024 + 1000] ^= 0xFF;
    new
}

fn entries(dir: &Path) -> Vec<String> {
    match fs::read_dir(dir) {
        Ok(rd) => rd
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect(),
        Err(_) => Vec::new(),
    }
}

/// The confirmation `--yes` gives.
fn yes(_: &FlashPlan) -> bool {
    true
}

const KEY_BOOT: usize = 64 * 1024;
const KEY_ROOTFS: usize = 128 * 1024;
/// Not 64 KiB-aligned: UDISK starts inside the erase sector 320K..384K that ends rootfs.
const KEY_UDISK: usize = KEY_ROOTFS + 252 * 1024;
const SECTOR: u64 = 64 * 1024;
const KEY_SPEC: &[u8] = b"mtdparts=spi0.0:64K(boot),252K(rootfs),0K(UDISK)";

/// 1 MiB synthetic flash laid out like a real key: a 64 KiB bootloader holding the partition
/// string, then boot at 64K, rootfs at 128K and UDISK at 380K.
fn keyed_image() -> Vec<u8> {
    let mut img: Vec<u8> = (0..SIZE).map(|i| (i % 253) as u8).collect();
    img[0x100..0x100 + KEY_SPEC.len()].copy_from_slice(KEY_SPEC);
    img[0x100 + KEY_SPEC.len()] = 0;
    img[KEY_BOOT..KEY_BOOT + 8].copy_from_slice(b"ANDROID!");
    img[KEY_ROOTFS..KEY_ROOTFS + 4].copy_from_slice(b"hsqs");
    img
}

fn flipped(img: &[u8], at: &[usize]) -> Vec<u8> {
    let mut out = img.to_vec();
    for &i in at {
        out[i] ^= 0xFF;
    }
    out
}

fn on_device(dir: &Path) -> Vec<u8> {
    fs::read(dir.join("device.img")).unwrap()
}

fn names(changes: &[PartitionChange]) -> Vec<&str> {
    changes.iter().map(|c| c.name.as_str()).collect()
}

fn write_image(dir: &Path, img: &[u8]) -> PathBuf {
    let path = dir.join("new.bin");
    fs::write(&path, img).unwrap();
    path
}

#[test]
fn dump_reads_three_times_and_writes_manifest() {
    let t = tempfile::tempdir().unwrap();
    let img = image();
    let (dir, m) = {
        let mut be = device(t.path(), &img, "uid-1");
        dump(&mut be, &t.path().join("backup"), "key", "2026-11-30").unwrap()
    };
    assert_eq!(dir, t.path().join("backup/2026-11-30-key"));
    assert_eq!(m.reads, 3);
    assert_eq!(m.unique_id, "uid-1");
    assert_eq!(m.created, "2026-11-30");
    assert_eq!(fs::read(dir.join("flash.bin")).unwrap(), img);
    assert!(dir.join("flash.bin.sha256").exists());
    assert_eq!(verify_backup(&dir).unwrap(), m);
    assert_eq!(entries(&t.path().join("backup")).len(), 1);
    assert_eq!(entries(&dir).len(), 3);
}

#[test]
fn dump_refuses_when_reads_differ() {
    let t = tempfile::tempdir().unwrap();
    let mut be = device(t.path(), &image(), "uid-1").flaky_read(2);
    let err = dump(&mut be, &t.path().join("backup"), "key", "2026-11-30").unwrap_err();
    assert!(matches!(err, OpsError::ReadsDiffer));
    assert!(entries(&t.path().join("backup")).is_empty());
}

#[test]
fn dump_cleans_up_after_failed_read() {
    let t = tempfile::tempdir().unwrap();
    let mut be = device(t.path(), &image(), "uid-1").fail_read(3);
    let err = dump(&mut be, &t.path().join("backup"), "key", "2026-11-30").unwrap_err();
    assert!(matches!(err, OpsError::Step { .. }));
    assert!(entries(&t.path().join("backup")).is_empty());
}

#[test]
fn flash_refuses_without_matching_unique_id() {
    let t = tempfile::tempdir().unwrap();
    let img = image();
    let backup = make_backup(t.path(), &img);
    let mut other = device(t.path(), &img, "uid-2");
    let new = t.path().join("new.bin");
    fs::write(&new, patched(&img)).unwrap();
    let err = flash(&mut other, &backup, &new, DriftPolicy::Refuse, &mut yes).unwrap_err();
    assert!(matches!(err, OpsError::UniqueIdMismatch { .. }));
    assert!(other.writes().is_empty());
    assert!(matches!(
        restore(&mut other, &backup).unwrap_err(),
        OpsError::UniqueIdMismatch { .. }
    ));
    assert!(other.writes().is_empty());
}

#[test]
fn flash_refuses_tampered_backup() {
    let t = tempfile::tempdir().unwrap();
    let img = image();
    let backup = make_backup(t.path(), &img);
    let mut bytes = fs::read(backup.join("flash.bin")).unwrap();
    bytes[5000] ^= 1;
    fs::write(backup.join("flash.bin"), bytes).unwrap();
    let mut be = device(t.path(), &img, "uid-1");
    let new = t.path().join("new.bin");
    fs::write(&new, patched(&img)).unwrap();
    assert!(matches!(
        flash(&mut be, &backup, &new, DriftPolicy::Refuse, &mut yes).unwrap_err(),
        OpsError::BackupCorrupt
    ));
    assert!(matches!(
        restore(&mut be, &backup).unwrap_err(),
        OpsError::BackupCorrupt
    ));
    assert!(be.writes().is_empty());
}

#[test]
fn backup_with_fewer_than_three_reads_is_refused() {
    let t = tempfile::tempdir().unwrap();
    let backup = make_backup(t.path(), &image());
    let mut m = cardroid_key::BackupManifest::load(&backup).unwrap();
    m.reads = 1;
    m.write(&backup).unwrap();
    assert!(matches!(
        verify_backup(&backup).unwrap_err(),
        OpsError::BackupCorrupt
    ));
}

#[test]
fn plan_finds_only_changed_partition() {
    let img = image();
    let layout = FlashLayout::discover(&img).unwrap();
    let plan = plan_flash(&img, &img, &patched(&img), &layout, DriftPolicy::Refuse).unwrap();
    assert_eq!(plan.partitions.len(), 1);
    assert_eq!(plan.partitions[0].name, "rootfs");
    assert_eq!(plan.partitions[0].offset, 64 * 1024);
    assert_eq!(plan.partitions[0].size, 256 * 1024);
    let none = plan_flash(&img, &img, &img, &layout, DriftPolicy::Refuse).unwrap();
    assert!(none.partitions.is_empty() && none.spans.is_empty());
}

#[test]
fn change_outside_partitions_is_refused() {
    let img = image();
    let mut layout = FlashLayout::discover(&img).unwrap();
    // Shrink the last partition so its tail belongs to nothing.
    layout.partitions.last_mut().unwrap().size -= 4096;
    let mut new = img.clone();
    let off = SIZE - 10;
    new[off] ^= 0xFF;
    match plan_flash(&img, &img, &new, &layout, DriftPolicy::Refuse).unwrap_err() {
        OpsError::OutsidePartitions { offset } => assert_eq!(offset, off as u64),
        e => panic!("unexpected {e:?}"),
    }
    let mut short = img.clone();
    short.pop();
    assert!(matches!(
        plan_flash(&img, &img, &short, &layout, DriftPolicy::Refuse).unwrap_err(),
        OpsError::SizeMismatch { .. }
    ));
}

#[test]
fn flash_writes_only_changed_partition() {
    let t = tempfile::tempdir().unwrap();
    let img = image();
    let backup = make_backup(t.path(), &img);
    let mut be = device(t.path(), &img, "uid-1");
    let new = t.path().join("new.bin");
    fs::write(&new, patched(&img)).unwrap();
    let plan = flash(&mut be, &backup, &new, DriftPolicy::Refuse, &mut yes).unwrap();
    assert_eq!(names(&plan.partitions), ["rootfs"]);
    assert_eq!(be.writes(), &[(64 * 1024, 256 * 1024)]);
    assert_eq!(
        fs::read(t.path().join("device.img")).unwrap(),
        patched(&img)
    );
    assert_eq!(entries(&t.path().join("backup")), vec!["2026-11-30-key"]);
}

#[test]
fn flash_detects_read_back_mismatch() {
    let t = tempfile::tempdir().unwrap();
    let img = image();
    let backup = make_backup(t.path(), &img);
    let mut be = device(t.path(), &img, "uid-1").corrupt_writes(true);
    let new = t.path().join("new.bin");
    fs::write(&new, patched(&img)).unwrap();
    let err = flash(&mut be, &backup, &new, DriftPolicy::Refuse, &mut yes).unwrap_err();
    match &err {
        OpsError::PartlyWritten { source, .. } => match source.as_ref() {
            OpsError::ReadBackMismatch { name } => assert_eq!(name, "rootfs"),
            e => panic!("unexpected {e:?}"),
        },
        e => panic!("unexpected {e:?}"),
    }
    // The message says how to get back.
    let text = err.to_string();
    assert!(text.contains("the key is partly written"), "{text}");
    assert!(
        text.contains(&format!("restore --backup {}", backup.display())),
        "{text}"
    );
    assert_eq!(entries(&t.path().join("backup")), vec!["2026-11-30-key"]);
}

#[test]
fn dry_run_writes_nothing() {
    let t = tempfile::tempdir().unwrap();
    let img = image();
    let backup = make_backup(t.path(), &img);
    let mut be = device(t.path(), &img, "uid-1");
    let new = t.path().join("new.bin");
    fs::write(&new, patched(&img)).unwrap();
    // The plan is shown before any write; declining it (or a dry run) writes nothing.
    let mut shown = None;
    let plan = flash(&mut be, &backup, &new, DriftPolicy::Refuse, &mut |plan| {
        shown = Some(plan.clone());
        false
    })
    .unwrap();
    assert_eq!(shown.as_ref(), Some(&plan));
    assert_eq!(names(&plan.partitions), ["rootfs"]);
    assert!(be.writes().is_empty());
    assert_eq!(fs::read(t.path().join("device.img")).unwrap(), img);
}

#[test]
fn restore_round_trips() {
    let t = tempfile::tempdir().unwrap();
    let img = image();
    let backup = make_backup(t.path(), &img);
    let mut be = device(t.path(), &img, "uid-1");
    let new = t.path().join("new.bin");
    fs::write(&new, patched(&img)).unwrap();
    flash(&mut be, &backup, &new, DriftPolicy::Refuse, &mut yes).unwrap();
    assert_ne!(fs::read(t.path().join("device.img")).unwrap(), img);
    restore(&mut be, &backup).unwrap();
    assert_eq!(fs::read(t.path().join("device.img")).unwrap(), img);
    assert!(be.info().is_ok());
}

#[test]
fn restore_detects_read_back_mismatch() {
    let t = tempfile::tempdir().unwrap();
    let img = image();
    let backup = make_backup(t.path(), &img);
    let mut be = device(t.path(), &img, "uid-1").corrupt_writes(true);
    let err = restore(&mut be, &backup).unwrap_err();
    assert!(
        matches!(&err, OpsError::PartlyWritten { source, .. }
            if matches!(source.as_ref(), OpsError::ReadBackMismatch { .. })),
        "{err:?}"
    );
    assert!(err.to_string().contains("restore --backup"), "{err}");
}

#[test]
fn failed_dump_names_the_step() {
    let t = tempfile::tempdir().unwrap();
    let mut be = device(t.path(), &image(), "uid-1").fail_read(2);
    let text = dump(&mut be, &t.path().join("backup"), "key", "2026-11-30")
        .unwrap_err()
        .to_string();
    assert!(text.starts_with("read 2 of 3 failed"), "{text}");
}

#[test]
fn duplicate_partition_names_are_refused() {
    let img = image();
    let mut layout = FlashLayout::discover(&img).unwrap();
    layout.partitions[1].name = "boot".into();
    let err = plan_flash(&img, &img, &img, &layout, DriftPolicy::Refuse).unwrap_err();
    assert!(
        err.to_string().contains("duplicate partition name `boot`"),
        "{err}"
    );
}

#[test]
fn flash_writes_bytes_at_each_partitions_own_offset() {
    let t = tempfile::tempdir().unwrap();
    // rootfs (at 64K) and UDISK (at 320K) get identical content; only UDISK changes.
    let mut img = image();
    let (a, b) = (64 * 1024, 320 * 1024);
    let first: Vec<u8> = img[a..a + 256 * 1024].to_vec();
    img[b..b + 256 * 1024].copy_from_slice(&first);
    let backup = make_backup(t.path(), &img);
    let mut new = img.clone();
    new[b + 7] ^= 0xFF;
    let mut be = device(t.path(), &img, "uid-1");
    let new_path = t.path().join("new.bin");
    fs::write(&new_path, &new).unwrap();
    let plan = flash(&mut be, &backup, &new_path, DriftPolicy::Refuse, &mut yes).unwrap();
    assert_eq!(names(&plan.partitions), ["UDISK"]);
    assert_eq!(plan.partitions[0].offset, b as u64);
    assert_eq!(be.writes()[0].0, b as u64);
    assert_eq!(fs::read(t.path().join("device.img")).unwrap(), new);
}

#[test]
fn flash_plans_against_the_device() {
    let t = tempfile::tempdir().unwrap();
    let original = keyed_image();
    let backup = make_backup(t.path(), &original);
    // An earlier flash put image A on the key: its rootfs differs from the backup.
    let a = flipped(&original, &[KEY_ROOTFS + 100]);
    let mut be = device(t.path(), &a, "uid-1").erase_size(SECTOR);

    // B keeps A's rootfs and changes UDISK: only UDISK is written, although rootfs differs
    // from the backup.
    let b = flipped(&a, &[KEY_UDISK + 5000]);
    let new = write_image(t.path(), &b);
    let plan = flash(&mut be, &backup, &new, DriftPolicy::Refuse, &mut yes).unwrap();
    assert_eq!(names(&plan.partitions), ["UDISK"]);
    assert!(plan.drifted.is_empty());
    assert_eq!(on_device(t.path()), b);

    // C has the backup's rootfs, which is no longer what the key holds: rootfs is written
    // too. The key's rootfs drifted from the backup, so that takes --revert-drifted.
    let c = flipped(&original, &[KEY_UDISK + 9000]);
    let new = write_image(t.path(), &c);
    let plan = flash(&mut be, &backup, &new, DriftPolicy::Revert, &mut yes).unwrap();
    assert_eq!(names(&plan.partitions), ["rootfs", "UDISK"]);
    assert_eq!(names(&plan.drifted), ["rootfs"]);
    assert_eq!(on_device(t.path()), c);
}

/// The key's UDISK changed since the backup (runtime data such as pairing); the new image
/// changes rootfs and keeps the backup's UDISK.
fn drifted_setup(dir: &Path) -> (PathBuf, FileBackend, Vec<u8>, Vec<u8>, PathBuf) {
    let original = keyed_image();
    let backup = make_backup(dir, &original);
    // The drift sits in the erase sector UDISK shares with the end of rootfs.
    let key_now = flipped(&original, &[KEY_UDISK + 10]);
    let be = device(dir, &key_now, "uid-1").erase_size(SECTOR);
    let new_img = flipped(&original, &[KEY_ROOTFS + 100]);
    let new = write_image(dir, &new_img);
    (backup, be, key_now, new_img, new)
}

#[test]
fn drifted_partitions_are_refused_by_default() {
    let t = tempfile::tempdir().unwrap();
    let (backup, mut be, key_now, _, new) = drifted_setup(t.path());
    let err = flash(&mut be, &backup, &new, DriftPolicy::Refuse, &mut yes).unwrap_err();
    match &err {
        OpsError::Drifted { names } => assert_eq!(names, &["UDISK"]),
        e => panic!("unexpected {e:?}"),
    }
    let text = err.to_string();
    for hint in ["UDISK", "--revert-drifted", "--keep-drifted", "restore"] {
        assert!(text.contains(hint), "{hint}: {text}");
    }
    assert!(be.writes().is_empty());
    assert_eq!(on_device(t.path()), key_now);
}

#[test]
fn keep_drifted_leaves_them() {
    let t = tempfile::tempdir().unwrap();
    let (backup, mut be, key_now, new_img, new) = drifted_setup(t.path());
    let plan = flash(&mut be, &backup, &new, DriftPolicy::Keep, &mut yes).unwrap();
    assert_eq!(names(&plan.partitions), ["rootfs"]);
    assert_eq!(names(&plan.drifted), ["UDISK"]);
    assert_eq!(
        plan.spans,
        vec![Span {
            offset: KEY_ROOTFS as u64,
            size: 256 * 1024,
            partitions: vec!["rootfs".into()],
        }]
    );
    // UDISK keeps the key's content, even in the erase sector it shares with rootfs.
    let mut expected = new_img;
    expected[KEY_UDISK + 10] = key_now[KEY_UDISK + 10];
    assert_eq!(on_device(t.path()), expected);
}

#[test]
fn revert_drifted_writes_them() {
    let t = tempfile::tempdir().unwrap();
    let (backup, mut be, _, new_img, new) = drifted_setup(t.path());
    let plan = flash(&mut be, &backup, &new, DriftPolicy::Revert, &mut yes).unwrap();
    assert_eq!(names(&plan.partitions), ["rootfs", "UDISK"]);
    assert_eq!(names(&plan.drifted), ["UDISK"]);
    assert_eq!(on_device(t.path()), new_img);
}

#[test]
fn unaligned_partition_does_not_corrupt_its_neighbour() {
    let t = tempfile::tempdir().unwrap();
    let original = keyed_image();
    let backup = make_backup(t.path(), &original);
    // The flash erases whole 64 KiB sectors; rootfs ends at 380K, inside the sector
    // 320K..384K where UDISK begins.
    let mut be = device(t.path(), &original, "uid-1").erase_size(SECTOR);
    let new_img = flipped(&original, &[KEY_ROOTFS + 100, KEY_UDISK - 1]);
    let new = write_image(t.path(), &new_img);
    let plan = flash(&mut be, &backup, &new, DriftPolicy::Refuse, &mut yes).unwrap();
    assert_eq!(names(&plan.partitions), ["rootfs"]);
    // One write, widened to whole sectors.
    assert_eq!(be.writes(), &[(KEY_ROOTFS as u64, 256 * 1024)]);
    // The first bytes of UDISK survived the erase.
    assert_eq!(on_device(t.path()), new_img);
}

#[test]
fn degenerate_unique_id_is_refused() {
    for uid in [
        "00000000000000000000000000000000",
        "ffffffffffffffffffffffffffffffff",
        "FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF",
    ] {
        let t = tempfile::tempdir().unwrap();
        let img = image();
        let mut be = device(t.path(), &img, uid);
        let err = dump(&mut be, &t.path().join("backup"), "key", "2026-11-30").unwrap_err();
        assert!(
            matches!(err, OpsError::DegenerateUniqueId),
            "{uid}: {err:?}"
        );
        assert!(err.to_string().contains("unprogrammed"), "{err}");
        assert!(entries(&t.path().join("backup")).is_empty());

        // A backup that claims such an id (edited, or from an older tool) is refused too.
        let backup = make_backup(t.path(), &img);
        let mut m = BackupManifest::load(&backup).unwrap();
        m.unique_id = uid.into();
        m.write(&backup).unwrap();
        let mut be = device(t.path(), &img, uid);
        let new = write_image(t.path(), &patched(&img));
        let err = flash(&mut be, &backup, &new, DriftPolicy::Refuse, &mut yes).unwrap_err();
        assert!(
            matches!(err, OpsError::DegenerateUniqueId),
            "{uid}: {err:?}"
        );
        let err = restore(&mut be, &backup).unwrap_err();
        assert!(
            matches!(err, OpsError::DegenerateUniqueId),
            "{uid}: {err:?}"
        );
        assert!(be.writes().is_empty());
    }
}

#[test]
fn flash_refuses_a_different_bootloader() {
    let t = tempfile::tempdir().unwrap();
    let original = keyed_image();
    let backup = make_backup(t.path(), &original);
    // Same unique id, but the bytes before the first partition differ.
    let other = flipped(&original, &[0x8000]);
    let mut be = device(t.path(), &other, "uid-1");
    let new = write_image(t.path(), &flipped(&original, &[KEY_ROOTFS + 100]));
    let err = flash(&mut be, &backup, &new, DriftPolicy::Revert, &mut yes).unwrap_err();
    assert!(matches!(err, OpsError::BootloaderMismatch), "{err:?}");
    assert!(err.to_string().contains("is it the same key?"), "{err}");
    assert!(be.writes().is_empty());
    assert_eq!(on_device(t.path()), other);
}

#[test]
fn restore_only_warns_about_a_different_bootloader() {
    let t = tempfile::tempdir().unwrap();
    let original = keyed_image();
    let backup = make_backup(t.path(), &original);
    let other = flipped(&original, &[0x8000]);
    let mut be = device(t.path(), &other, "uid-1");
    // Restore is the way back: it writes anyway and reports the difference.
    let report = restore(&mut be, &backup).unwrap();
    assert!(report.bootloader_differs);
    assert_eq!(on_device(t.path()), original);
    let report = restore(&mut be, &backup).unwrap();
    assert!(!report.bootloader_differs);
}

#[test]
fn restore_checks_before_writing() {
    let t = tempfile::tempdir().unwrap();
    let original = keyed_image();
    let backup = make_backup(t.path(), &original);
    // The read that compares the bootloader fails: nothing has been written.
    let mut be = device(t.path(), &original, "uid-1").fail_read(1);
    let err = restore(&mut be, &backup).unwrap_err();
    assert!(!err.to_string().contains("partly written"), "{err}");
    assert!(be.writes().is_empty());
}
