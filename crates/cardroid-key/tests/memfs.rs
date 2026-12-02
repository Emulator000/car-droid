//! The in-memory image builder (Windows and macOS) against squashfs-tools (Linux): the same base
//! partition and recipe built both ways must give the same filesystem, entry by entry, read back
//! by backhand and by `unsquashfs`. Synthetic trees only (no vendor file); the real partition is
//! compared by `examples/compare_builders.rs` before a release.
#![cfg(target_os = "linux")]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

mod common;

use cardroid_key::memfs::{Body, Tree, differences};
use cardroid_key::{
    FlashLayout, ImageError, Op, Partition, Recipe, build_image, build_image_in_memory,
    squash_info, unpack_partition,
};

/// squashfs-tools spawn a thread per CPU: tests that run them take turns (as `tests/image.rs`).
static TOOLS: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    TOOLS.lock().unwrap_or_else(|e| e.into_inner())
}

const PART: u64 = 4 << 20;

fn smartbox() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../profiles/keys/smartbox")
}

fn noise(seed: u32, len: usize) -> Vec<u8> {
    let mut x = seed | 1;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x >> 24) as u8
        })
        .collect()
}

/// A tree shaped like a key's customer partition (the lines the smartBox recipes edit, the
/// CarPlay files, a `lypack` archive, the web page, the branding's files), with what a
/// filesystem can hold besides: symlinks to files and folders, a hard link, an empty file, a file
/// larger than a block, setuid, sticky and private modes, a named pipe, nested folders.
fn vendor_like_tree(root: &Path) {
    let write = |rel: &str, data: &[u8], mode: u32| {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, data).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    write(
        "app/lyLink.sh",
        b"#!/bin/sh\nmkdir /tmp/app\nlypack d $WORKDIR/lylink /tmp/app\n\
          if [ -f /mnt/UDISK/ly_linktype_aa ];then\n\tcp $WORKDIR/lyLoadModule.sh /tmp/\n\
          \t$WORKDIR/lyUpdate.sh $WORKDIR &\n\traaservice -B -w\nelse\n\techo stock\n\
          \t$WORKDIR/lyUpdate.sh $WORKDIR &\nfi\n",
        0o755,
    );
    write("app/raa.crt", b"container", 0o644);
    for pic in ["800x480", "1024x480", "768x884", "aa-n", "bg", "update"] {
        write(&format!("app/logo/{pic}.png"), b"vendor picture", 0o644);
    }
    write("app/my.ttf", b"vendor font", 0o644);
    write("app/lyUpdate.sh", b"vendor updater", 0o755);
    write("ota/httpd.conf", b"H:/tmp/ota/www", 0o644);
    write("ota/www/index.html", b"page", 0o644);
    for file in [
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
    ] {
        write(file, &noise(file.len() as u32, 3000), 0o755);
    }
    let libs: Vec<(String, Vec<u8>)> = ["liblyx264.so", "libx264.so.159", "liblylinkpcm.so"]
        .iter()
        .chain(["rcpservice"].iter())
        .enumerate()
        .map(|(i, n)| (n.to_string(), noise(i as u32 + 40, 20_000)))
        .collect();
    let entries: Vec<(&str, &[u8], bool)> = libs
        .iter()
        .map(|(n, d)| (n.as_str(), d.as_slice(), true))
        .collect();
    write(
        "app/lylink",
        &cardroid_key::lypack::encode(&common::zip(&entries)),
        0o644,
    );
    // Beyond what the recipes touch.
    write("app/bin/big", &noise(7, 300_000), 0o755);
    write("app/bin/empty", b"", 0o644);
    write("app/bin/su", b"setuid", 0o4755);
    write("app/private.key", b"secret", 0o600);
    write("data/keep/deep/file.txt", b"deep", 0o640);
    std::fs::create_dir_all(root.join("tmp")).unwrap();
    std::fs::set_permissions(root.join("tmp"), std::fs::Permissions::from_mode(0o1777)).unwrap();
    std::os::unix::fs::symlink("bin/big", root.join("app/big-link")).unwrap();
    std::os::unix::fs::symlink("../data/keep", root.join("app/keep-dir")).unwrap();
    std::os::unix::fs::symlink("/does/not/exist", root.join("app/dangling")).unwrap();
    std::fs::hard_link(root.join("app/raa.crt"), root.join("app/raa-copy.crt")).unwrap();
    let st = Command::new("mkfifo")
        .arg(root.join("tmp/pipe"))
        .status()
        .unwrap();
    assert!(st.success());
}

/// The base partition, as a key's own: built without `-all-root`, so its entries are this user's
/// (the builds must make them root's), with device nodes of several owners and numbers.
fn base_squashfs(dir: &Path, comp: &str, block: u32) -> Vec<u8> {
    let tree = dir.join("tree");
    vendor_like_tree(&tree);
    let out = dir.join("base.sqsh");
    let st = Command::new("mksquashfs")
        .arg(&tree)
        .arg(&out)
        .args(["-noappend", "-no-progress", "-quiet", "-no-xattrs"])
        .args(["-comp", comp, "-b", &block.to_string()])
        .args(["-mkfs-time", "1700000000", "-all-time", "1700000000"])
        .args(["-p", "dev d 755 0 0"])
        .args(["-p", "dev/null c 666 0 0 1 3"])
        .args(["-p", "dev/tty1 c 620 0 5 4 1"])
        .args(["-p", "dev/mmcblk0 b 660 0 6 179 0"])
        .args(["-p", "dev/wide c 600 1000 1000 240 300"])
        .status()
        .unwrap();
    assert!(st.success());
    std::fs::read(out).unwrap()
}

fn flash_with(sq: &[u8]) -> (Vec<u8>, FlashLayout) {
    let mut image = vec![0xFF; 4096 + PART as usize];
    image[4096..4096 + sq.len()].copy_from_slice(sq);
    let layout = FlashLayout {
        flash_size: image.len() as u64,
        partitions: vec![
            Partition {
                name: "boot".into(),
                offset: 0,
                size: 4096,
            },
            Partition {
                name: "customer".into(),
                offset: 4096,
                size: PART,
            },
        ],
    };
    (image, layout)
}

/// Every `put` source of `recipe` staged under `stage`, each with contents of its own.
fn stage_sources(recipe: &Recipe, stage: &Path) {
    for (i, op) in recipe.ops.iter().enumerate() {
        if let Op::Put { src, .. } = op {
            let path = stage.join(src);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let mut data = format!("staged {}\n", src.display()).into_bytes();
            data.extend(noise(i as u32 + 100, 500 + i * 300));
            std::fs::write(&path, data).unwrap();
        }
    }
}

fn now() -> u32 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as u32
}

/// `unsquashfs -lln` of a filesystem, without the date and time columns, and without the group
/// and other write bits of directories: a folder the Linux path creates takes the user's umask
/// (`differences` compares the modes exactly where no build touched them).
fn listing(dir: &Path, name: &str, fs: &[u8]) -> String {
    let path = dir.join(name);
    std::fs::write(&path, fs).unwrap();
    let o = Command::new("unsquashfs")
        .arg("-lln")
        .arg(&path)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8(o.stdout)
        .unwrap()
        .lines()
        .map(|l| {
            let (head, path) = l.split_once(" squashfs-root").unwrap();
            let mut t: Vec<String> = head.split_whitespace().map(str::to_owned).collect();
            t.truncate(t.len().saturating_sub(2));
            if t[0].starts_with('d') {
                let mut perms: Vec<char> = t[0].chars().collect();
                perms[5] = '-';
                perms[8] = if perms[8] == 't' { 'T' } else { '-' };
                t[0] = perms.into_iter().collect();
            }
            format!("{} squashfs-root{path}", t.join(" "))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn customer(image: &[u8], layout: &FlashLayout) -> Vec<u8> {
    let part = layout.slice(image, "customer").unwrap();
    let used = u64::from_le_bytes(part[40..48].try_into().unwrap()) as usize;
    part[..used.div_ceil(4096) * 4096].to_vec()
}

/// Builds `recipe` over a base made with `comp` and `block` both ways and checks they agree.
fn both_ways(recipe: &Recipe, comp: &str, block: u32) -> (Tree, Tree) {
    let d = tempfile::tempdir().unwrap();
    let base = base_squashfs(d.path(), comp, block);
    let (image, layout) = flash_with(&base);
    let stage = d.path().join("stage");
    stage_sources(recipe, &stage);
    let started = now();
    let linux = build_image(&image, &layout, &[], recipe, &stage, &d.path().join("work")).unwrap();
    let memory = build_image_in_memory(&image, &layout, &[], recipe, &stage).unwrap();
    assert_eq!(
        linux.log, memory.log,
        "the same operations, reported the same"
    );
    assert_eq!(linux.max, memory.max);
    // Outside the partition nothing differs.
    assert_eq!(linux.image[..4096], memory.image[..4096]);
    assert_eq!(linux.image.len(), memory.image.len());
    let (l, m) = (
        customer(&linux.image, &layout),
        customer(&memory.image, &layout),
    );
    // The rest of the partition is erased flash on both.
    let tail = |img: &[u8], used: usize| img[4096 + used..].iter().all(|b| *b == 0xFF);
    assert!(tail(&linux.image, l.len()) && tail(&memory.image, m.len()));
    // Same superblock settings: compression, block size, creation time, no compressor options
    // (mksquashfs writes none for its default options).
    assert_eq!(squash_info(&l).unwrap(), squash_info(&m).unwrap());
    assert_eq!(l[8..12], m[8..12], "creation time");
    assert_eq!(l[8..12], 1_700_000_000u32.to_le_bytes());
    let flags = |b: &[u8]| u16::from_le_bytes([b[24], b[25]]);
    assert_eq!(flags(&l) & 0x400, 0, "mksquashfs wrote compressor options");
    assert_eq!(
        flags(&m) & 0x400,
        0,
        "the in-memory builder wrote compressor options"
    );
    // Entry by entry, read back by backhand.
    let (tl, tm) = (Tree::read(&l).unwrap(), Tree::read(&m).unwrap());
    let diff = differences(&tl, &tm, started);
    assert!(diff.is_empty(), "the builders differ:\n{}", diff.join("\n"));
    // And by squashfs-tools: the same listing (modes, owners, sizes, devices, link targets).
    assert_eq!(
        listing(d.path(), "linux.sqsh", &l),
        listing(d.path(), "memory.sqsh", &m)
    );
    // squashfs-tools also read every byte the in-memory builder wrote (data blocks, fragments,
    // symlinks), as the key's kernel will.
    let check = d.path().join("check");
    unpack_partition(&memory.image, &layout, "customer", &check).unwrap();
    for (path, entry) in &tm.entries {
        let on_disk = check.join("customer").join(path);
        match &entry.body {
            Body::File(data) => {
                assert_eq!(&std::fs::read(&on_disk).unwrap(), data, "{path}");
            }
            Body::Symlink(target) => {
                assert_eq!(
                    std::fs::read_link(&on_disk).unwrap(),
                    Path::new(target),
                    "{path}"
                );
            }
            _ => {}
        }
    }
    // A size of the same order: the layouts differ, the data is compressed alike.
    let (a, b) = (l.len() as f64, m.len() as f64);
    assert!(b < a * 1.1 + 8192.0, "in memory {b} bytes against {a}");
    (tl, tm)
}

#[test]
fn the_smartbox_release_recipe_builds_the_same_filesystem_both_ways_xz() {
    let _g = serial();
    let recipe = Recipe::load(&smartbox().join("recipe-release.toml")).unwrap();
    let (_, tree) = both_ways(&recipe, "xz", 131_072);
    // What the recipe did, as the key will see it.
    let e = |p: &str| tree.entries.get(p).unwrap_or_else(|| panic!("{p}"));
    assert_eq!(e("app/cardroid/cardroid-key-agent").meta.mode, 0o755);
    assert_eq!(e("app/cardroid/pairing.token").meta.mode, 0o600);
    assert_eq!(e("app/cardroid").body, Body::Dir);
    // The Linux path drops the setuid bit of the partition's own files (unsquashfs as an
    // ordinary user), and so does the in-memory builder; the sticky bit stays.
    assert_eq!(e("app/bin/su").meta.mode, 0o755);
    assert_eq!(e("tmp").meta.mode, 0o1777);
    assert_eq!(
        e("dev/wide").body,
        Body::Char((240 << 8) | (300 & 0xff) | ((300 & !0xff) << 12))
    );
    assert!(!tree.entries.contains_key("app/lylink"));
    assert!(!tree.entries.contains_key("ota"));
    assert!(
        tree.entries
            .values()
            .all(|e| (e.meta.uid, e.meta.gid) == (0, 0))
    );
    let Body::File(script) = &e("app/lyLink.sh").body else {
        panic!()
    };
    let script = String::from_utf8_lossy(script);
    assert!(script.contains("cardroid/supervisor.sh"), "{script}");
}

#[test]
fn the_dev_recipe_builds_the_same_filesystem_both_ways_gzip() {
    let _g = serial();
    let recipe = Recipe::load(&smartbox().join("recipe-dev.toml")).unwrap();
    both_ways(&recipe, "gzip", 65_536);
}

#[test]
fn every_kind_of_operation_builds_the_same_filesystem_both_ways() {
    let _g = serial();
    let recipe = Recipe::parse(
        r#"
partition = "customer"
[[op]]
kind = "put"
src = "new/agent"
dst = "a/b/c/agent"
mode = "0750"
[[op]]
kind = "put"
src = "over"
dst = "app/raa.crt"
mode = "0600"
[[op]]
kind = "put"
src = "suid"
dst = "app/bin/tool"
mode = "04711"
[[op]]
kind = "put"
src = "into-symlinked-folder"
dst = "data/keep/new.txt"
[[op]]
kind = "replace_line"
file = "app/lyLink.sh"
find = "echo stock"
replace = "echo car droid"
[[op]]
kind = "remove"
path = "app/keep-dir"
[[op]]
kind = "remove"
path = "data/keep/deep"
[[op]]
kind = "remove"
path = "tmp/pipe"
[[op]]
kind = "extract_lypack"
archive = "app/lylink"
files = ["rcpservice"]
dst = "app/new-dir/"
mode = "0700"
"#,
    )
    .unwrap();
    let (_, tree) = both_ways(&recipe, "xz", 4096);
    assert_eq!(tree.entries["a/b/c/agent"].meta.mode, 0o750);
    assert_eq!(tree.entries["app/raa.crt"].meta.mode, 0o600);
    // The hard link's other name keeps the old contents (a put replaces, never writes through).
    assert_eq!(
        tree.entries["app/raa-copy.crt"].body,
        Body::File(b"container".to_vec())
    );
    assert!(!tree.entries.contains_key("app/keep-dir"));
    assert!(tree.entries.contains_key("data/keep/new.txt"));
    // A file the recipe puts keeps the setuid bit it is given.
    assert_eq!(tree.entries["app/bin/tool"].meta.mode, 0o4711);
    assert!(!tree.entries.contains_key("data/keep/deep/file.txt"));
    assert_eq!(tree.entries["app/new-dir/rcpservice"].meta.mode, 0o700);
}

/// Each refusal of the folder path is a refusal in memory too, with the same error.
#[test]
fn refusals_are_the_same_both_ways() {
    let _g = serial();
    let d = tempfile::tempdir().unwrap();
    let base = base_squashfs(d.path(), "xz", 131_072);
    let (image, layout) = flash_with(&base);
    std::fs::create_dir_all(d.path().join("stage")).unwrap();
    std::fs::write(d.path().join("stage/f"), b"f").unwrap();
    let cases = [
        // through a symlinked folder
        r#"[[op]]
kind = "put"
src = "f"
dst = "app/keep-dir/x""#,
        // a symlink as the file to edit
        r#"[[op]]
kind = "replace_line"
file = "app/big-link"
find = "x"
replace = "y""#,
        r#"[[op]]
kind = "remove"
path = "../etc""#,
        r#"[[op]]
kind = "remove"
path = "/app""#,
        r#"[[op]]
kind = "remove"
path = ".""#,
        r#"[[op]]
kind = "replace_line"
file = "app/lyLink.sh"
find = "no such line"
replace = "y""#,
        r#"[[op]]
kind = "replace_line"
file = "app/lyLink.sh"
find = "$WORKDIR/lyUpdate.sh $WORKDIR &"
replace = "y""#,
        r#"[[op]]
kind = "put"
src = "f"
dst = "app/logo""#,
        r#"[[op]]
kind = "extract_lypack"
archive = "app/lylink"
files = ["../x"]
dst = "app""#,
        r#"[[op]]
kind = "put"
src = "../outside"
dst = "app/x""#,
        // device nodes are not in the Linux path's folder: a recipe cannot see them
        r#"[[op]]
kind = "remove"
path = "dev/tty1""#,
        r#"[[op]]
kind = "replace_line"
file = "app/missing"
find = "x"
replace = "y""#,
    ];
    for (i, case) in cases.iter().enumerate() {
        let recipe = Recipe::parse(&format!("partition = \"customer\"\n{case}\n")).unwrap();
        let work = d.path().join(format!("work{i}"));
        let linux = build_image(
            &image,
            &layout,
            &[],
            &recipe,
            &d.path().join("stage"),
            &work,
        );
        let memory = build_image_in_memory(&image, &layout, &[], &recipe, &d.path().join("stage"));
        let (Err(l), Err(m)) = (&linux, &memory) else {
            panic!("case {i}: {:?} against {:?}", linux.is_ok(), memory.is_ok());
        };
        let same = match (l, m) {
            (ImageError::UnsafePath(a, x), ImageError::UnsafePath(b, y)) => a == b && x == y,
            (ImageError::NoMatch { .. }, ImageError::NoMatch { .. }) => true,
            (ImageError::Io { source: a, .. }, ImageError::Io { source: b, .. }) => {
                a.kind() == b.kind()
            }
            (ImageError::Ambiguous { count: a, .. }, ImageError::Ambiguous { count: b, .. }) => {
                a == b
            }
            _ => false,
        };
        assert!(same, "case {i}: {l} against {m}");
    }
}

#[test]
fn a_filesystem_too_big_for_its_partition_is_refused_in_memory() {
    let _g = serial();
    let d = tempfile::tempdir().unwrap();
    let base = base_squashfs(d.path(), "xz", 131_072);
    let (image, mut layout) = flash_with(&base);
    std::fs::create_dir_all(d.path().join("stage")).unwrap();
    std::fs::write(d.path().join("stage/big"), noise(3, 2 << 20)).unwrap();
    layout.partitions[1].size = 1 << 20;
    let recipe = Recipe::parse(
        "partition = \"customer\"\n[[op]]\nkind = \"put\"\nsrc = \"big\"\ndst = \"big\"\n",
    )
    .unwrap();
    let image = image[..4096 + (1 << 20)].to_vec();
    let layout = FlashLayout {
        flash_size: image.len() as u64,
        ..layout
    };
    let err = build_image_in_memory(&image, &layout, &[], &recipe, &d.path().join("stage"));
    assert!(matches!(err, Err(ImageError::TooBig { .. })), "{err:?}");
}
