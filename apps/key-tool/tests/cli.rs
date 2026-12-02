use std::process::Command;

fn run(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_cardroid-key"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn dump_requires_label() {
    let out = run(&["dump"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("--label"));
}

#[test]
fn flash_requires_backup_and_image() {
    for args in [
        &["flash"][..],
        &["flash", "--backup", "x"],
        &["flash", "--image", "y"],
    ] {
        let out = run(args);
        assert!(!out.status.success());
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("--backup") || err.contains("--image"), "{err}");
    }
}

#[test]
fn flash_help_lists_the_safety_flags() {
    let out = run(&["flash", "--help"]);
    assert!(out.status.success());
    let help = String::from_utf8_lossy(&out.stdout);
    for flag in ["--dry-run", "--yes", "--revert-drifted", "--keep-drifted"] {
        assert!(help.contains(flag), "{flag}: {help}");
    }
    assert!(help.contains("differ from what is on the key"), "{help}");
    let out = run(&[
        "flash",
        "--backup",
        "b",
        "--image",
        "i",
        "--revert-drifted",
        "--keep-drifted",
    ]);
    assert!(!out.status.success());
}

#[test]
fn layout_of_a_missing_file_fails() {
    let out = run(&["layout", "/nonexistent/image.bin"]);
    assert!(!out.status.success());
}

#[test]
fn screens_with_no_pictures_writes_nothing() {
    let images = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let res = run(&[
        "screens",
        "--images",
        images.path().to_str().unwrap(),
        "--out",
        out.path().to_str().unwrap(),
    ]);
    assert!(res.status.success());
    assert!(String::from_utf8_lossy(&res.stdout).contains("built-in"));
    assert_eq!(std::fs::read_dir(out.path()).unwrap().count(), 0);
}

#[test]
fn screens_reports_a_bad_picture() {
    let images = tempfile::tempdir().unwrap();
    std::fs::write(images.path().join("waiting.png"), b"nope").unwrap();
    let res = run(&[
        "screens",
        "--images",
        images.path().to_str().unwrap(),
        "--out",
        images.path().join("out").to_str().unwrap(),
    ]);
    assert!(!res.status.success());
    assert!(String::from_utf8_lossy(&res.stderr).contains("waiting.png"));
}

#[test]
fn brand_writes_the_profile() {
    let dir = tempfile::tempdir().unwrap();
    let profile = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../profiles/keys/smartbox/brand.toml"
    );
    let out = run(&[
        "brand",
        "--profile",
        profile,
        "--out",
        dir.path().to_str().unwrap(),
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    for file in [
        "app/logo/800x480.png",
        "app/logo/1024x480.png",
        "app/logo/768x884.png",
        "app/logo/aa-n.png",
        "app/logo/bg.png",
        "app/logo/update.png",
        "app/my.ttf",
        "app/OFL.txt",
    ] {
        assert!(dir.path().join(file).is_file(), "{file} missing");
    }
    let missing = run(&[
        "brand",
        "--profile",
        "/nonexistent/brand.toml",
        "--out",
        "x",
    ]);
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("/nonexistent/brand.toml"));
}

#[test]
fn replace_requires_its_arguments_and_guards_backups() {
    let out = run(&["replace", "img.bin", "--partition", "boot", "--file", "k"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("--out"));
    let dir = tempfile::tempdir().unwrap();
    let backup = dir.path().join("backup/2026-11-30-x");
    std::fs::create_dir_all(&backup).unwrap();
    std::fs::write(backup.join("manifest.toml"), "label = \"x\"\n").unwrap();
    let image = backup.join("flash.bin");
    std::fs::write(&image, [0xFFu8; 64]).unwrap();
    let inside = backup.join("new.bin");
    let out = run(&[
        "replace",
        image.to_str().unwrap(),
        "--partition",
        "boot",
        "--file",
        image.to_str().unwrap(),
        "--out",
        inside.to_str().unwrap(),
    ]);
    assert!(!out.status.success());
    assert!(!inside.exists(), "nothing written inside a backup");
}

#[test]
fn image_requires_its_arguments() {
    let out = run(&["image", "--base", "b.bin", "--recipe", "r.toml"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("--out"));
    let out = run(&[
        "image",
        "--base",
        "b.bin",
        "--recipe",
        "r.toml",
        "--out",
        "o.bin",
        "--vendor-update",
        "u.img",
    ]);
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("--vendor-profile"),
        "a package needs the profile that maps its parts"
    );
}
