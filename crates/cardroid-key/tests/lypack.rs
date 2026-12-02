// Unix only: folders with Unix modes, symlinks and `sh`.
#![cfg(unix)]
//! The vendor's `lypack` archive format (a zip with its first and last 128 bytes obfuscated and
//! a `lypackfile` marker), on synthetic archives built here.

use std::os::unix::fs::PermissionsExt;

mod common;

use cardroid_key::lypack::{MARKER, decode, encode, extract};
use cardroid_key::{ImageError, Recipe, apply};
use common::zip;

fn payload(seed: u8, len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| (i as u8).wrapping_mul(31) ^ seed)
        .collect()
}

fn sample() -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let lib = payload(7, 5000);
    let svc = payload(9, 900);
    let archive = encode(&zip(&[
        ("liblyx264.so", &lib, true),
        ("rcpservice", &svc, false),
    ]));
    (archive, lib, svc)
}

#[test]
fn encode_and_decode_are_inverse() {
    let plain = zip(&[("a", &payload(1, 600), false)]);
    let archive = encode(&plain);
    assert!(archive.ends_with(MARKER));
    assert_eq!(archive.len(), plain.len() + MARKER.len());
    assert_ne!(archive[..4], plain[..4], "the head is obfuscated");
    assert_ne!(
        archive[plain.len() - 4..plain.len()],
        plain[plain.len() - 4..],
        "the tail is obfuscated"
    );
    assert_eq!(
        archive[200..300],
        plain[200..300],
        "the middle is left as it is"
    );
    assert_eq!(decode(&archive).unwrap(), plain);
}

#[test]
fn extract_reads_stored_and_deflated_entries() {
    let (archive, lib, svc) = sample();
    let files = extract(&archive, &["rcpservice", "liblyx264.so"]).unwrap();
    assert_eq!(
        files,
        vec![
            ("rcpservice".to_owned(), svc),
            ("liblyx264.so".to_owned(), lib)
        ]
    );
}

#[test]
fn extract_names_a_missing_entry() {
    let (archive, _, _) = sample();
    let err = extract(&archive, &["libx264.so.159"])
        .unwrap_err()
        .to_string();
    assert!(err.contains("libx264.so.159"), "{err}");
}

#[test]
fn extract_checks_the_crc() {
    let data = payload(3, 700);
    let mut plain = zip(&[("blob", &data, false)]);
    plain[30 + 4 + 300] ^= 0xff; // a byte in the middle of the stored data
    let err = extract(&encode(&plain), &["blob"]).unwrap_err();
    assert!(matches!(err, ImageError::BadArchive(_)), "{err}");
}

#[test]
fn refuses_what_is_not_an_archive() {
    assert!(decode(b"not an archive at all").is_err());
    assert!(extract(&encode(&payload(5, 400)), &["x"]).is_err());
    let (archive, _, _) = sample();
    assert!(
        extract(&archive[..archive.len() - 50], &["rcpservice"]).is_err(),
        "a truncated archive"
    );
}

#[test]
fn recipe_extracts_files_from_an_archive_in_the_tree() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    std::fs::create_dir_all(root.join("app")).unwrap();
    let (archive, lib, _) = sample();
    std::fs::write(root.join("app/lylink"), &archive).unwrap();
    let recipe = Recipe::parse(
        r#"
partition = "customer"
[[op]]
kind = "extract_lypack"
archive = "app/lylink"
files = ["liblyx264.so"]
dst = "app"
mode = "0755"
[[op]]
kind = "remove"
path = "app/lylink"
"#,
    )
    .unwrap();
    let log = apply(&recipe, &root, dir.path()).unwrap();
    assert!(log[0].contains("liblyx264.so"), "{log:?}");
    assert_eq!(std::fs::read(root.join("app/liblyx264.so")).unwrap(), lib);
    let mode = std::fs::metadata(root.join("app/liblyx264.so"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o7777, 0o755);
    assert!(!root.join("app/lylink").exists());
    assert!(!root.join("app/rcpservice").exists(), "only what was asked");
}

#[test]
fn recipe_refuses_unsafe_names_in_extract() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    std::fs::create_dir_all(root.join("app")).unwrap();
    let (archive, _, _) = sample();
    std::fs::write(root.join("app/lylink"), &archive).unwrap();
    let recipe = Recipe::parse(
        r#"
partition = "customer"
[[op]]
kind = "extract_lypack"
archive = "app/lylink"
files = ["../liblyx264.so"]
dst = "app"
"#,
    )
    .unwrap();
    assert!(apply(&recipe, &root, dir.path()).is_err());
}
