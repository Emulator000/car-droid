use cardroid_key::{ImageError, unpack_ota};
use md5::{Digest, Md5};

fn entry(out: &mut Vec<u8>, magic: &str, name: &str, mode: u32, data: &[u8], check: Option<u32>) {
    let sum = check.unwrap_or_else(|| data.iter().fold(0u32, |a, b| a.wrapping_add(*b as u32)));
    let mut h = String::from(magic);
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

fn package(entries: &[(&str, &[u8], Option<u32>)]) -> Vec<u8> {
    let mut cpio = Vec::new();
    for (n, d, c) in entries {
        entry(&mut cpio, "070702", n, 0o100644, d, *c);
    }
    entry(&mut cpio, "070702", "TRAILER!!!", 0, b"", None);
    let md5 = hex::encode(Md5::digest(&cpio));
    let mut img = format!("{md5}  update.swu\n").into_bytes();
    img.extend_from_slice(&cpio);
    img
}

#[test]
fn ota_unpacks_and_checks_sums() {
    let d = tempfile::tempdir().unwrap();
    // an odd-length first entry exercises alignment relative to the cpio start
    let img = package(&[
        ("sw-description", b"abc", None),
        ("images/../../evil/rootfs.img", &[0xFF; 1000], None),
    ]);
    let out = d.path().join("out");
    let list = unpack_ota(&img, &out).unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].name, "sw-description");
    assert_eq!(list[0].size, 3);
    assert_eq!(list[1].name, "rootfs.img");
    assert_eq!(std::fs::read(out.join("sw-description")).unwrap(), b"abc");
    assert_eq!(std::fs::read(out.join("rootfs.img")).unwrap().len(), 1000);
    // nothing escaped
    assert!(!d.path().join("evil").exists());
    assert_eq!(std::fs::read_dir(&out).unwrap().count(), 2);
}

#[test]
fn ota_detects_bad_md5() {
    let d = tempfile::tempdir().unwrap();
    let mut img = package(&[("a", b"hello", None)]);
    let n = img.len();
    img[n - 20] ^= 1;
    assert!(matches!(
        unpack_ota(&img, &d.path().join("o")),
        Err(ImageError::BadOta(m)) if m.contains("MD5")
    ));
}

#[test]
fn ota_detects_bad_entry_sum() {
    let d = tempfile::tempdir().unwrap();
    let img = package(&[("a", b"hello", Some(1))]);
    assert!(matches!(
        unpack_ota(&img, &d.path().join("o")),
        Err(ImageError::BadOta(m)) if m.contains("checksum")
    ));
}

#[test]
fn ota_rejects_garbage_without_panicking() {
    let d = tempfile::tempdir().unwrap();
    let o = d.path().join("o");
    assert!(unpack_ota(b"", &o).is_err());
    assert!(unpack_ota(b"no newline", &o).is_err());
    assert!(unpack_ota(b"zz  x\n", &o).is_err());
    // valid md5 over a truncated archive
    let cpio = b"07070200000001".to_vec();
    let mut img = format!("{}  u\n", hex::encode(Md5::digest(&cpio))).into_bytes();
    img.extend_from_slice(&cpio);
    assert!(unpack_ota(&img, &o).is_err());
}
