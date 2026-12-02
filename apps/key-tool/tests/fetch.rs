// Unix only: folders with Unix modes, symlinks and `sh`.
#![cfg(unix)]
//! contrib/key/fetch-vendor-update.sh, offline: the vendor's description and package come from
//! `file://` URLs, and the real `cardroid-key` checks the package.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use md5::{Digest, Md5};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A vendor package: an MD5 line, then a `070702` cpio whose entries carry their byte sum.
fn package(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut cpio = Vec::new();
    let mut entry = |name: &str, mode: u32, data: &[u8]| {
        let sum = data.iter().fold(0u32, |a, b| a.wrapping_add(u32::from(*b)));
        let fields = [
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
        ];
        let mut header = String::from("070702");
        for f in fields {
            header.push_str(&format!("{f:08X}"));
        }
        cpio.extend_from_slice(header.as_bytes());
        cpio.extend_from_slice(name.as_bytes());
        cpio.push(0);
        while cpio.len() % 4 != 0 {
            cpio.push(0);
        }
        cpio.extend_from_slice(data);
        while cpio.len() % 4 != 0 {
            cpio.push(0);
        }
    };
    for (name, data) in entries {
        entry(name, 0o100644, data);
    }
    entry("TRAILER!!!", 0, b"");
    let mut img = format!("{}  update.swu\n", hex::encode(Md5::digest(&cpio))).into_bytes();
    img.extend_from_slice(&cpio);
    img
}

/// Serves `package` behind a version.json in `dir`, then runs the script for profile `testkey`.
fn fetch(dir: &Path, package: &[u8]) -> Output {
    let img = dir.join("update.img");
    std::fs::write(&img, package).unwrap();
    std::fs::write(
        dir.join("version.json"),
        format!(
            "{{\"appver\": \"1.2.3\", \"url\": \"file://{}\", \"test\": [{{\"appver\": \"9.9\", \
             \"url\": \"file:///nowhere/test.img\"}}]}}",
            img.display()
        ),
    )
    .unwrap();
    let vendor = dir.join("vendor.toml");
    std::fs::write(
        &vendor,
        format!(
            "version_url = \"file://{}\"\ntested_version = \"1.2.3\"\n[parts]\nkernel = \"boot\"\n",
            dir.join("version.json").display()
        ),
    )
    .unwrap();
    Command::new("sh")
        .arg(repo().join("contrib/key/fetch-vendor-update.sh"))
        .arg("testkey")
        .env("CARDROID_VENDOR_TOML", &vendor)
        .env("CARDROID_FIRMWARE_DIR", dir.join("firmware"))
        .env("CARDROID_KEY", env!("CARGO_BIN_EXE_cardroid-key"))
        .output()
        .unwrap()
}

#[test]
fn fetches_and_checks_the_latest_package() {
    let dir = tempfile::tempdir().unwrap();
    let pkg = package(&[("kernel", b"ANDROID!k"), ("customer", b"hsqs")]);
    let out = fetch(dir.path(), &pkg);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{stdout}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let got = dir.path().join("firmware/testkey/1.2.3");
    assert_eq!(std::fs::read(got.join("update.img")).unwrap(), pkg);
    assert!(got.join("version.json").is_file());
    assert!(stdout.contains("1.2.3"), "{stdout}");
    assert!(
        !stdout.contains("9.9"),
        "the test build is not the latest: {stdout}"
    );
}

#[test]
fn refuses_a_damaged_package() {
    let dir = tempfile::tempdir().unwrap();
    let mut pkg = package(&[("kernel", b"ANDROID!k")]);
    let last = pkg.len() - 200;
    pkg[last] ^= 0x01;
    let out = fetch(dir.path(), &pkg);
    assert!(!out.status.success());
    assert!(
        !dir.path().join("firmware/testkey/1.2.3").exists(),
        "nothing kept from a damaged download"
    );
}
