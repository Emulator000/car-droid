// Unix only: folders with Unix modes, symlinks and `sh`.
#![cfg(unix)]
//! The built-in key profiles' recipes, applied to a synthetic tree shaped like a vendor's
//! customer partition (no vendor file is used).

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

mod common;

use cardroid_key::{Op, Recipe, apply};

const VENDOR_LINE: &str = "raaservice -B -w";
const UNPACK_LINE: &str = "lypack d $WORKDIR/lylink /tmp/app";
const MODE_LINE: &str = "if [ -f /mnt/UDISK/ly_linktype_aa ];then";
/// The line before the vendor's scripts read the key's name: the rename goes here.
const NAME_LINE: &str = "mkdir /tmp/app";

/// The CarPlay-only files of vendor version 25092511.2809.2, which every image removes.
const CARPLAY: [&str; 13] = [
    "app/libwcarplay_new.so",
    "app/libiap_new.so",
    "app/libdns_sd.so",
    "app/lylinkapp",
    "app/liblylinkui.so",
    "app/liblylinkserver.so",
    "app/liblylinkclient.so",
    "app/liblylinkmw.so",
    "app/libavutil.so.56",
    "app/libswresample.so.3",
    "app/mdnsd",
    "app/ly_testcp",
    "app/led_test.sh",
];

/// What Android Auto needs out of the vendor's `lypack` archive.
const ARCHIVE_LIBS: [&str; 3] = ["liblyx264.so", "libx264.so.159", "liblylinkpcm.so"];

fn smartbox() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../profiles/keys/smartbox")
}

/// A synthetic tree shaped like the vendor's customer partition (version 25092511.2809.2): the
/// start script's lines the recipes edit (inside the same `if`/`else` as the vendor's), the
/// CarPlay files, a `lypack` archive with the Android Auto libraries and the CarPlay service,
/// the web update page and the files the branding replaces.
fn vendor_like_tree(root: &Path) {
    let write = |rel: &str, data: &[u8]| {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, data).unwrap();
    };
    write(
        "app/lyLink.sh",
        b"#!/bin/sh\nmkdir /tmp/app\nlypack d $WORKDIR/lylink /tmp/app\n\
          if [ -f /mnt/UDISK/ly_linktype_aa ];then\n\tcp $WORKDIR/lyLoadModule.sh /tmp/\n\
          \t$WORKDIR/lyUpdate.sh $WORKDIR &\n\traaservice -B -w\nelse\n\techo stock\n\
          \t$WORKDIR/lyUpdate.sh $WORKDIR &\nfi\n",
    );
    write("app/raa.crt", b"container");
    write("app/logo/800x480.png", b"vendor picture");
    write("app/my.ttf", b"vendor font");
    write("app/lyUpdate.sh", b"vendor updater");
    write("ota/httpd.conf", b"H:/tmp/ota/www");
    write("ota/www/index.html", b"page");
    for file in CARPLAY {
        write(file, b"carplay");
    }
    let libs: Vec<(String, Vec<u8>)> = ARCHIVE_LIBS
        .iter()
        .chain(["rcpservice"].iter())
        .map(|n| (n.to_string(), format!("contents of {n}").into_bytes()))
        .collect();
    let entries: Vec<(&str, &[u8], bool)> = libs
        .iter()
        .map(|(n, d)| (n.as_str(), d.as_slice(), true))
        .collect();
    write(
        "app/lylink",
        &cardroid_key::lypack::encode(&common::zip(&entries)),
    );
}

/// Applies `recipe-<variant>.toml` to a fresh tree and checks what every variant shares: the
/// CarPlay files, the archive and the web page are gone, the archive's Android Auto libraries
/// are plain files, the vendor updater is stopped, Android Auto is always chosen, and the
/// script still parses. Returns the vendor service's start line (trimmed) and the agent's files
/// put into `app/cardroid/`, with their modes. Any other `put` must be a branding file (`brand/<dst>`
/// to `<dst>`, mode 0644) or the updater stop (`app/lyUpdate.sh`).
fn apply_variant(variant: &str) -> (String, Vec<(String, u32)>) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("customer");
    let stage = dir.path().join("stage");
    vendor_like_tree(&root);
    let recipe = Recipe::load(&smartbox().join(format!("recipe-{variant}.toml"))).unwrap();
    assert_eq!(recipe.partition, "customer");

    let mut puts = Vec::new();
    let mut replaces = std::collections::BTreeMap::new();
    let mut removes = Vec::new();
    let mut extracted = false;
    for op in &recipe.ops {
        match op {
            Op::Put { src, dst, mode } => {
                let path = stage.join(src);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(&path, format!("staged {}", src.display())).unwrap();
                if dst.starts_with("app/cardroid/") {
                    puts.push((dst.clone(), *mode));
                } else if dst == "app/lyUpdate.sh" {
                    assert_eq!(src, Path::new("stop-vendor-update.sh"));
                    assert_eq!(*mode, 0o755);
                } else {
                    assert_eq!(src, &Path::new("brand").join(dst), "{dst}");
                    assert_eq!(*mode, 0o644, "{dst}");
                }
            }
            Op::ReplaceLine {
                file,
                find,
                replace,
            } => {
                assert_eq!(file, "app/lyLink.sh");
                replaces.insert(find.clone(), replace.clone());
            }
            Op::Remove { path } => removes.push(path.clone()),
            Op::ExtractLypack {
                archive,
                files,
                dst,
                mode,
            } => {
                assert_eq!(archive, "app/lylink");
                assert_eq!(files, &ARCHIVE_LIBS);
                assert_eq!((dst.as_str(), *mode), ("app", 0o755));
                assert!(!removes.contains(archive), "extract before removing");
                extracted = true;
            }
        }
    }
    assert!(
        extracted,
        "{variant}: the archive's libraries are extracted"
    );
    let mut expected_removes: Vec<String> = CARPLAY.iter().map(|s| s.to_string()).collect();
    expected_removes.extend(["app/lylink".to_owned(), "ota".to_owned()]);
    removes.sort();
    expected_removes.sort();
    assert_eq!(removes, expected_removes, "{variant}");
    let finds: Vec<&str> = replaces.keys().map(String::as_str).collect();
    if variant == "measure" {
        assert_eq!(
            finds,
            [MODE_LINE, UNPACK_LINE, VENDOR_LINE],
            "the vendor's name"
        );
    } else {
        assert_eq!(
            finds,
            [MODE_LINE, UNPACK_LINE, NAME_LINE, VENDOR_LINE],
            "{variant}"
        );
    }
    let replacement = replaces[VENDOR_LINE].clone();

    apply(&recipe, &root, &stage).unwrap();

    for gone in removes.iter().map(|r| root.join(r)) {
        assert!(!gone.exists(), "{}", gone.display());
    }
    for lib in ARCHIVE_LIBS {
        let path = root.join("app").join(lib);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            format!("contents of {lib}")
        );
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o7777,
            0o755
        );
    }
    assert!(!root.join("app/rcpservice").exists());
    assert_eq!(
        std::fs::read_to_string(root.join("app/lyUpdate.sh")).unwrap(),
        "staged stop-vendor-update.sh"
    );
    let script = std::fs::read_to_string(root.join("app/lyLink.sh")).unwrap();
    let cp_line = script
        .lines()
        .find(|l| l.contains("liblyx264.so"))
        .expect("the libraries are copied where the archive was unpacked");
    for lib in ARCHIVE_LIBS {
        assert!(cp_line.contains(&format!("$WORKDIR/{lib}")), "{cp_line}");
    }
    assert!(cp_line.trim_end().ends_with("/tmp/app/"), "{cp_line}");
    assert!(!script.contains("lypack d"), "{script}");
    assert!(
        script.lines().any(|l| l.starts_with("if true; then")),
        "Android Auto always: {script}"
    );
    let line = script
        .lines()
        .find(|l| l.contains("raaservice"))
        .expect("the vendor service is still started");
    assert_eq!(line, format!("\t{replacement}"), "the tab is kept");
    assert!(line.ends_with(VENDOR_LINE), "{line}");
    for (dst, mode) in &puts {
        let meta = std::fs::metadata(root.join(dst)).unwrap();
        assert_eq!(meta.permissions().mode() & 0o7777, *mode, "{dst}");
    }
    assert_eq!(
        std::fs::read_to_string(root.join("app/raa.crt")).unwrap(),
        "container",
        "the vendor's container is left alone"
    );
    let check = Command::new("sh")
        .arg("-n")
        .arg(root.join("app/lyLink.sh"))
        .output()
        .unwrap();
    assert!(
        check.status.success(),
        "{}",
        String::from_utf8_lossy(&check.stderr)
    );
    puts.sort();
    (line.trim().to_owned(), puts)
}

fn files(list: &[(&str, u32)]) -> Vec<(String, u32)> {
    let mut v: Vec<(String, u32)> = list
        .iter()
        .map(|(name, mode)| (format!("app/cardroid/{name}"), *mode))
        .collect();
    v.sort();
    v
}

const RELEASE_FILES: [(&str, u32); 10] = [
    ("device-name", 0o644),
    ("cardroid-key-agent", 0o755),
    ("cardroid-shim.so", 0o755),
    ("supervisor.sh", 0o755),
    ("run-agent.sh", 0o755),
    ("agent.toml", 0o644),
    ("pairing.token", 0o600),
    ("hu_cert.pem", 0o644),
    ("hu_key.pem", 0o600),
    ("wait-agent.sh", 0o755),
];

#[test]
fn smartbox_recipes_apply_to_a_vendor_like_tree_release() {
    let (line, puts) = apply_variant("release");
    assert_eq!(puts, files(&RELEASE_FILES));
    assert!(
        line.contains("supervisor.sh \"$WORKDIR\"/cardroid/run-agent.sh &"),
        "{line}"
    );
    assert!(
        line.contains("LD_PRELOAD=\"$WORKDIR\"/cardroid/cardroid-shim.so"),
        "{line}"
    );
    assert!(!line.contains("dev-hook"), "{line}");
    assert!(
        line.contains("cardroid/wait-agent.sh; CARDROID_SHIM_BLACKBOX="),
        "the vendor service waits for the agent: {line}"
    );
    assert!(
        line.contains("CARDROID_SHIM_BLACKBOX=/mnt/UDISK/cardroid-blackbox.log LD_PRELOAD="),
        "the shim writes the service's reboots in the agent's black box: {line}"
    );
    assert!(!line.contains("CARDROID_SHIM_PROBE"), "{line}");
}

#[test]
fn smartbox_recipes_apply_to_a_vendor_like_tree_dev() {
    let (line, puts) = apply_variant("dev");
    let mut expected = RELEASE_FILES.to_vec();
    expected.push(("dev-hook.sh", 0o755));
    assert_eq!(puts, files(&expected));
    assert!(
        line.starts_with("\"$WORKDIR\"/cardroid/dev-hook.sh dev &"),
        "{line}"
    );
    assert!(line.contains("supervisor.sh"), "{line}");
    assert!(
        line.contains("cardroid/wait-agent.sh; CARDROID_SHIM_PROBE="),
        "{line}"
    );
    assert!(
        line.contains("CARDROID_SHIM_PROBE=/tmp/cardroid-shim.log"),
        "{line}"
    );
}

#[test]
fn smartbox_recipes_apply_to_a_vendor_like_tree_measure() {
    let (line, puts) = apply_variant("measure");
    assert_eq!(
        puts,
        files(&[
            ("cardroid-key-agent", 0o755),
            ("cardroid-shim.so", 0o755),
            ("dev-hook.sh", 0o755)
        ])
    );
    assert!(
        line.starts_with("\"$WORKDIR\"/cardroid/dev-hook.sh measure &"),
        "{line}"
    );
    assert!(!line.contains("supervisor"), "no agent runs: {line}");
    assert!(
        line.contains("CARDROID_SHIM_PROBE=/tmp/cardroid-shim.log"),
        "{line}"
    );
}

/// The branding files: every picture of `brand.toml`, its font and the font's licence.
fn brand_files() -> Vec<String> {
    let text = std::fs::read_to_string(smartbox().join("brand.toml")).unwrap();
    let brand: toml::Value = toml::from_str(&text).unwrap();
    let font = brand["font"].as_str().unwrap().to_owned();
    let licence = Path::new(&font).with_file_name("OFL.txt");
    let mut files: Vec<String> = brand["picture"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["path"].as_str().unwrap().to_owned())
        .collect();
    files.push(font);
    files.push(licence.display().to_string());
    files
}

#[test]
fn brand_files_are_put_by_release_and_dev() {
    let files = brand_files();
    assert_eq!(files.len(), 8);
    for variant in ["release", "dev", "measure"] {
        let recipe = Recipe::load(&smartbox().join(format!("recipe-{variant}.toml"))).unwrap();
        let branded: Vec<(String, String, u32)> = recipe
            .ops
            .iter()
            .filter_map(|op| match op {
                // The device name has its own test.
                Op::Put { src, dst, mode }
                    if src.starts_with("brand") && src != Path::new("brand/device-name") =>
                {
                    Some((src.display().to_string(), dst.clone(), *mode))
                }
                _ => None,
            })
            .collect();
        if variant == "measure" {
            assert!(branded.is_empty(), "measure keeps the vendor's look");
            continue;
        }
        for file in &files {
            assert!(
                branded.contains(&(format!("brand/{file}"), file.clone(), 0o644)),
                "{variant} does not put {file}"
            );
        }
        assert_eq!(branded.len(), files.len(), "{variant}");
    }
}

/// The vendor-like tree with `variant`'s recipe applied, the staged device name being `name`.
fn named_tree(variant: &str, name: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("customer");
    let stage = dir.path().join("stage");
    vendor_like_tree(&root);
    let recipe = Recipe::load(&smartbox().join(format!("recipe-{variant}.toml"))).unwrap();
    for op in &recipe.ops {
        if let Op::Put { src, .. } = op {
            let path = stage.join(src);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let text = if src == Path::new("brand/device-name") {
                name.to_owned()
            } else {
                format!("staged {}", src.display())
            };
            std::fs::write(&path, text).unwrap();
        }
    }
    apply(&recipe, &root, &stage).unwrap();
    (dir, root)
}

/// Runs the patched start script's rename line with the vendor's names set as its profile
/// sets them; returns the three names afterwards, and what went to stderr.
fn names_after_rename(root: &Path) -> (String, String) {
    let script = std::fs::read_to_string(root.join("app/lyLink.sh")).unwrap();
    let line = script
        .lines()
        .find(|l| l.contains("BT_NAME"))
        .expect("a rename line");
    let rename = line
        .strip_suffix(&format!("; {NAME_LINE}"))
        .expect("the rename line still makes the directory");
    let out = Command::new("sh")
        .arg("-c")
        .arg(format!(
            "{rename}; echo \"$BT_NAME|$WIFI_NAME|$PRODUCT_NAME\""
        ))
        .env("WORKDIR", root.join("app"))
        .env("BT_NAME", "smartBox-1A2B")
        .env("WIFI_NAME", "smartBox-1A2B")
        .env("PRODUCT_NAME", "smartBox-1A2B")
        .output()
        .unwrap();
    assert!(out.status.success());
    (
        String::from_utf8(out.stdout).unwrap().trim().to_owned(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

#[test]
fn release_and_dev_give_the_key_its_device_name() {
    for variant in ["release", "dev"] {
        let (_dir, root) = named_tree(variant, "AndroidAutoTV");
        assert_eq!(
            std::fs::read_to_string(root.join("app/cardroid/device-name")).unwrap(),
            "AndroidAutoTV"
        );
        let (names, stderr) = names_after_rename(&root);
        assert_eq!(
            names, "AndroidAutoTV-1A2B|AndroidAutoTV-1A2B|AndroidAutoTV-1A2B",
            "{variant}: the vendor's product number stays"
        );
        assert_eq!(stderr, "");

        // Without the file (or with an empty one) the key keeps the vendor's names, quietly.
        std::fs::remove_file(root.join("app/cardroid/device-name")).unwrap();
        let (names, stderr) = names_after_rename(&root);
        assert_eq!(names, "smartBox-1A2B|smartBox-1A2B|smartBox-1A2B");
        assert_eq!(stderr, "");
        std::fs::write(root.join("app/cardroid/device-name"), "").unwrap();
        assert_eq!(
            names_after_rename(&root).0,
            "smartBox-1A2B|smartBox-1A2B|smartBox-1A2B"
        );
    }
}
