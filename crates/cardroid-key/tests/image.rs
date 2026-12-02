// Unix only: folders with Unix modes, symlinks and `sh`.
#![cfg(unix)]
use std::path::Path;
use std::process::Command;

use cardroid_key::{
    FlashLayout, ImageError, Partition, Recipe, SquashInfo, build_image, pack_partition,
    put_partition, replace_partition, squash_info, unpack_partition,
};

/// A synthetic squashfs with a char device, built from a temp tree.
/// squashfs-tools spawns a thread per CPU and fails in constrained environments when
/// several test processes do it at once, so tests that run the tools take turns.
static TOOLS: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    TOOLS.lock().unwrap_or_else(|e| e.into_inner())
}

fn make_squashfs(dir: &Path, comp: &str, block: u32) -> Vec<u8> {
    let tree = dir.join("tree");
    std::fs::create_dir_all(tree.join("app")).unwrap();
    std::fs::create_dir_all(tree.join("dev")).unwrap();
    std::fs::write(tree.join("app/run.sh"), "#!/bin/sh\nexit 0\n").unwrap();
    std::fs::write(tree.join("readme"), vec![b'x'; 70_000]).unwrap();
    let out = dir.join("orig.sqsh");
    let st = Command::new("mksquashfs")
        .arg(&tree)
        .arg(&out)
        .args([
            "-noappend",
            "-all-root",
            "-no-progress",
            "-quiet",
            "-no-xattrs",
        ])
        .args(["-comp", comp, "-b", &block.to_string()])
        .args(["-p", "dev/null c 666 0 0 1 3"])
        .status()
        .unwrap();
    assert!(st.success());
    std::fs::read(out).unwrap()
}

fn listing(img: &Path) -> String {
    let o = Command::new("unsquashfs")
        .args(["-lln"])
        .arg(img)
        .output()
        .unwrap();
    assert!(o.status.success());
    // drop the time column differences: keep perms, owner, size/major,minor and path
    String::from_utf8(o.stdout)
        .unwrap()
        .lines()
        .map(|l| {
            let mut t = l.split_whitespace().collect::<Vec<_>>();
            let path = t.pop().unwrap().to_string();
            t.truncate(t.len().saturating_sub(2)); // date, time
            format!("{} {path}", t.join(" "))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn layout_for(image_len: usize, part_size: u64) -> FlashLayout {
    FlashLayout {
        flash_size: image_len as u64,
        partitions: vec![
            Partition {
                name: "boot".into(),
                offset: 0,
                size: 4096,
            },
            Partition {
                name: "customer".into(),
                offset: 4096,
                size: part_size,
            },
        ],
    }
}

fn flash_with(sq: &[u8], part_size: u64) -> (Vec<u8>, FlashLayout) {
    let mut image = vec![0xFF; 4096 + part_size as usize];
    image[4096..4096 + sq.len()].copy_from_slice(sq);
    let layout = layout_for(image.len(), part_size);
    (image, layout)
}

#[test]
fn squash_info_reads_superblock() {
    let _g = serial();
    let d = tempfile::tempdir().unwrap();
    let sq = make_squashfs(d.path(), "xz", 65536);
    assert_eq!(
        squash_info(&sq).unwrap(),
        SquashInfo {
            compression: "xz".into(),
            block_size: 65536
        }
    );
    assert!(squash_info(b"nope").is_err());
}

#[test]
fn unpack_pack_round_trip_keeps_listing() {
    let _g = serial();
    let d = tempfile::tempdir().unwrap();
    let sq = make_squashfs(d.path(), "gzip", 131072);
    let (image, layout) = flash_with(&sq, 1 << 20);
    let work = d.path().join("work");
    let info = unpack_partition(&image, &layout, "customer", &work).unwrap();
    assert_eq!(info.compression, "gzip");
    assert_eq!(info.block_size, 131072);
    // files extracted in full despite the device node, which is only recorded
    assert!(work.join("customer/app/run.sh").is_file());
    assert_eq!(
        std::fs::read(work.join("customer/readme")).unwrap().len(),
        70_000
    );
    assert!(!work.join("customer/dev/null").exists());
    let special = std::fs::read_to_string(work.join("customer.special")).unwrap();
    assert_eq!(special.trim(), "dev/null c 666 0 0 1 3");

    let new = pack_partition(&work, "customer", &info, 1 << 20).unwrap();
    assert_eq!(squash_info(&new).unwrap(), info);
    let new_path = d.path().join("new.sqsh");
    std::fs::write(&new_path, &new).unwrap();
    let a = listing(&d.path().join("orig.sqsh"));
    let b = listing(&new_path);
    assert_eq!(a, b);
    assert!(
        b.lines()
            .any(|l| l.starts_with('c') && l.ends_with("dev/null"))
    );
}

#[test]
fn unpack_refuses_existing_target_and_unknown_partition() {
    let _g = serial();
    let d = tempfile::tempdir().unwrap();
    let sq = make_squashfs(d.path(), "gzip", 131072);
    let (image, layout) = flash_with(&sq, 1 << 20);
    let work = d.path().join("work");
    unpack_partition(&image, &layout, "customer", &work).unwrap();
    assert!(matches!(
        unpack_partition(&image, &layout, "customer", &work),
        Err(ImageError::Exists(_))
    ));
    assert!(matches!(
        unpack_partition(&image, &layout, "nope", &work),
        Err(ImageError::NoPartition(_))
    ));
    assert!(matches!(
        unpack_partition(&image, &layout, "boot", &work),
        Err(ImageError::BadSquashfs(_))
    ));
}

#[test]
fn pack_refuses_when_too_big() {
    let _g = serial();
    let d = tempfile::tempdir().unwrap();
    let sq = make_squashfs(d.path(), "gzip", 131072);
    let (image, layout) = flash_with(&sq, 1 << 20);
    let work = d.path().join("work");
    let info = unpack_partition(&image, &layout, "customer", &work).unwrap();
    match pack_partition(&work, "customer", &info, 100) {
        Err(ImageError::TooBig { size, max }) => {
            assert!(size > 100);
            assert_eq!(max, 100);
        }
        other => panic!("expected TooBig, got {other:?}"),
    }
}

#[test]
fn replace_partition_pads_with_ff() {
    let layout = layout_for(4096 + 64, 64);
    let mut image = vec![0u8; 4096 + 64];
    replace_partition(&mut image, &layout, "customer", &[1, 2, 3]).unwrap();
    assert_eq!(&image[4096..4099], &[1, 2, 3]);
    assert!(image[4099..].iter().all(|b| *b == 0xFF));
    assert!(image[..4096].iter().all(|b| *b == 0));
    assert!(matches!(
        replace_partition(&mut image, &layout, "customer", &[0; 65]),
        Err(ImageError::TooBig { size: 65, max: 64 })
    ));
}

#[test]
fn missing_tool_is_reported() {
    let _g = serial();
    // an image whose partition has a valid superblock but cannot be listed
    let d = tempfile::tempdir().unwrap();
    let mut sq = vec![0u8; 200];
    sq[..4].copy_from_slice(b"hsqs");
    sq[12..16].copy_from_slice(&131072u32.to_le_bytes());
    sq[20] = 1;
    let (image, layout) = flash_with(&sq, 4096);
    let err = unpack_partition(&image, &layout, "customer", &d.path().join("w")).unwrap_err();
    assert!(matches!(err, ImageError::ToolFailed { .. }), "{err}");
}

/// A squashfs from a fresh tree plus arbitrary pseudo definitions; `prep` can add entries.
fn squash_with(dir: &Path, pseudo: &[&str], prep: impl Fn(&Path)) -> Vec<u8> {
    let tree = dir.join("tree");
    std::fs::create_dir_all(tree.join("dev")).unwrap();
    std::fs::write(tree.join("file"), "data").unwrap();
    prep(&tree);
    let out = dir.join("orig.sqsh");
    let mut cmd = Command::new("mksquashfs");
    cmd.arg(&tree).arg(&out).args([
        "-noappend",
        "-all-root",
        "-no-progress",
        "-quiet",
        "-no-xattrs",
    ]);
    for p in pseudo {
        cmd.args(["-p", p]);
    }
    assert!(cmd.status().unwrap().success());
    std::fs::read(out).unwrap()
}

fn unpack_synthetic(dir: &Path, sq: &[u8]) -> (Result<SquashInfo, ImageError>, std::path::PathBuf) {
    let (image, layout) = flash_with(sq, 1 << 20);
    let work = dir.join("work");
    (unpack_partition(&image, &layout, "customer", &work), work)
}

fn device_round_trip(pseudo: &str, expected: &str) {
    let d = tempfile::tempdir().unwrap();
    let sq = squash_with(d.path(), &[pseudo], |_| {});
    let (res, work) = unpack_synthetic(d.path(), &sq);
    let info = res.unwrap();
    assert!(work.join("customer/file").is_file());
    let special = std::fs::read_to_string(work.join("customer.special")).unwrap();
    assert_eq!(special.trim(), expected);
    let new = pack_partition(&work, "customer", &info, 1 << 20).unwrap();
    let new_path = d.path().join("new.sqsh");
    std::fs::write(&new_path, &new).unwrap();
    assert_eq!(listing(&d.path().join("orig.sqsh")), listing(&new_path));
}

#[test]
fn device_minor_above_99_round_trips() {
    let _g = serial();
    device_round_trip("dev/misc c 600 0 0 10 130", "dev/misc c 600 0 0 10 130");
}

#[test]
fn device_minor_above_255_round_trips() {
    let _g = serial();
    device_round_trip("dev/big c 600 0 0 8 300", "dev/big c 600 0 0 8 300");
}

#[test]
fn tab_in_device_name_cannot_inject() {
    let _g = serial();
    let d = tempfile::tempdir().unwrap();
    let sq = squash_with(d.path(), &["dev/a\\\tb c 666 0 0 1 3"], |_| {});
    let (res, work) = unpack_synthetic(d.path(), &sq);
    assert!(
        matches!(&res, Err(ImageError::BadSquashfs(m)) if m.contains("control")),
        "{res:?}"
    );
    assert!(!work.join("customer.special").exists());
}

#[test]
fn newline_in_directory_name_is_refused() {
    let _g = serial();
    let d = tempfile::tempdir().unwrap();
    let sq = squash_with(d.path(), &[], |t| {
        std::fs::create_dir(t.join("a\nb")).unwrap();
    });
    let (res, _) = unpack_synthetic(d.path(), &sq);
    assert!(matches!(res, Err(ImageError::BadSquashfs(_))), "{res:?}");
}

#[test]
fn special_file_grammar_is_enforced_at_pack() {
    let _g = serial();
    let d = tempfile::tempdir().unwrap();
    let sq = squash_with(d.path(), &[], |_| {});
    let (res, work) = unpack_synthetic(d.path(), &sq);
    let info = res.unwrap();
    let bad = [
        "x\tf\t644\t0\t0\ttouch\tPWNED",
        "dev/x f 644 0 0 touch PWNED",
        "dev/x c 666 0 0 1",
        "dev/x c 999 0 0 1 3",
        "dev/x c 666 0 0 1 3 extra",
        "dev/x c 666 0 0 a 3",
        "/dev/x c 666 0 0 1 3",
        "../x c 666 0 0 1 3",
        "dev/x\\\ty c 666 0 0 1 3",
    ];
    for line in bad {
        std::fs::write(work.join("customer.special"), format!("{line}\n")).unwrap();
        let r = pack_partition(&work, "customer", &info, 1 << 20);
        assert!(
            matches!(r, Err(ImageError::BadSquashfs(_))),
            "{line}: {r:?}"
        );
    }
    std::fs::write(work.join("customer.special"), "dev/a\\ b c 666 0 0 1 3\n").unwrap();
    assert!(pack_partition(&work, "customer", &info, 1 << 20).is_ok());
}

#[test]
fn pack_requires_the_special_file() {
    let _g = serial();
    let d = tempfile::tempdir().unwrap();
    let sq = squash_with(d.path(), &[], |_| {});
    let (res, work) = unpack_synthetic(d.path(), &sq);
    let info = res.unwrap();
    std::fs::remove_file(work.join("customer.special")).unwrap();
    let err = pack_partition(&work, "customer", &info, 1 << 20).unwrap_err();
    assert!(matches!(err, ImageError::Io { .. }));
    assert!(err.to_string().contains("customer.special"), "{err}");
}

#[test]
fn symlink_target_cannot_forge_a_device_over_a_file() {
    let _g = serial();
    let d = tempfile::tempdir().unwrap();
    let sq = squash_with(d.path(), &[], |t| {
        std::os::unix::fs::symlink(
            "x\ncrw-rw-rw- 0/0 1, 3 2026-01-01 00:00 squashfs-root/file",
            t.join("l"),
        )
        .unwrap();
    });
    let (res, _) = unpack_synthetic(d.path(), &sq);
    assert!(matches!(res, Err(ImageError::BadSquashfs(_))), "{res:?}");
}

#[test]
fn symlink_target_cannot_forge_a_device_over_itself() {
    let _g = serial();
    let d = tempfile::tempdir().unwrap();
    let sq = squash_with(d.path(), &[], |t| {
        std::os::unix::fs::symlink(
            "x\ncrw-rw-rw- 0/0 1, 3 2026-01-01 00:00 squashfs-root/l",
            t.join("l"),
        )
        .unwrap();
    });
    let (res, _) = unpack_synthetic(d.path(), &sq);
    assert!(matches!(res, Err(ImageError::BadSquashfs(_))), "{res:?}");
}

#[test]
fn control_characters_in_tree_are_refused() {
    use cardroid_key::ImageError as E;
    let _g = serial();
    let d = tempfile::tempdir().unwrap();
    let sq = squash_with(d.path(), &[], |t| {
        std::os::unix::fs::symlink("a\tb", t.join("l")).unwrap();
    });
    let (res, _) = unpack_synthetic(d.path(), &sq);
    assert!(matches!(res, Err(E::BadSquashfs(_))), "{res:?}");
}

#[test]
fn exclude_names_are_literal() {
    let _g = serial();
    let d = tempfile::tempdir().unwrap();
    let sq = squash_with(d.path(), &["dev/\\!\\(z\\) c 600 0 0 1 3"], |t| {
        std::fs::write(t.join("dev/keep"), "k").unwrap();
    });
    let (res, work) = unpack_synthetic(d.path(), &sq);
    let info = res.unwrap();
    assert!(work.join("customer/dev/keep").is_file());
    let new = pack_partition(&work, "customer", &info, 1 << 20).unwrap();
    let new_path = d.path().join("new.sqsh");
    std::fs::write(&new_path, &new).unwrap();
    let l = listing(&new_path);
    assert!(l.lines().any(|x| x.ends_with("dev/keep")), "{l}");
    assert_eq!(listing(&d.path().join("orig.sqsh")), l);
}

#[test]
fn put_partition_keeps_the_partition_kind() {
    let layout = layout_for(4096 + 128, 128);
    let mut image = vec![0xFFu8; 4096 + 128];
    image[4096..4100].copy_from_slice(b"hsqs");
    let kernel = b"ANDROID!kernel".to_vec();
    match put_partition(&mut image, &layout, "customer", &kernel) {
        Err(ImageError::KindMismatch {
            partition,
            holds,
            file,
        }) => {
            assert_eq!(partition, "customer");
            assert_eq!(holds, "squashfs");
            assert_eq!(file, "android-boot");
        }
        other => panic!("expected KindMismatch, got {other:?}"),
    }
    assert_eq!(&image[4096..4100], b"hsqs", "nothing written on refusal");
    put_partition(&mut image, &layout, "customer", b"hsqs-new").unwrap();
    assert_eq!(&image[4096..4104], b"hsqs-new");
    assert!(image[4104..].iter().all(|b| *b == 0xFF));
    // A partition with nothing recognisable in it takes any file.
    put_partition(&mut image, &layout, "boot", b"ANDROID!").unwrap();
    assert_eq!(&image[..8], b"ANDROID!");
    assert!(matches!(
        put_partition(&mut image, &layout, "nope", b"x"),
        Err(ImageError::NoPartition(_))
    ));
}

#[test]
fn build_image_applies_vendor_parts_then_the_recipe() {
    let _g = serial();
    let d = tempfile::tempdir().unwrap();
    let sq = make_squashfs(d.path(), "xz", 131072);
    let (mut base, layout) = flash_with(&sq, 1 << 20);
    base[..4].copy_from_slice(b"\xff\xff\xff\xff");
    let stage = d.path().join("stage");
    std::fs::create_dir_all(&stage).unwrap();
    std::fs::write(stage.join("agent"), "the agent").unwrap();
    let recipe = Recipe::parse(
        r#"
partition = "customer"
[[op]]
kind = "put"
src = "agent"
dst = "app/cardroid/agent"
mode = "0755"
[[op]]
kind = "replace_line"
file = "app/run.sh"
find = "exit 0"
replace = "exit 3"
"#,
    )
    .unwrap();
    let kernel = b"ANDROID!new kernel".to_vec();
    let built = build_image(
        &base,
        &layout,
        &[("boot", kernel.as_slice()), ("customer", sq.as_slice())],
        &recipe,
        &stage,
        &d.path().join("work"),
    )
    .unwrap();
    assert_eq!(&built.image[..kernel.len()], kernel.as_slice());
    assert_eq!(built.log.len(), 2, "{:?}", built.log);
    assert!(built.used <= built.max && built.max == 1 << 20);
    let check = d.path().join("check");
    unpack_partition(&built.image, &layout, "customer", &check).unwrap();
    assert_eq!(
        std::fs::read_to_string(check.join("customer/app/cardroid/agent")).unwrap(),
        "the agent"
    );
    assert_eq!(
        std::fs::read_to_string(check.join("customer/app/run.sh")).unwrap(),
        "#!/bin/sh\nexit 3\n"
    );
    // The base image itself is untouched.
    assert_eq!(&base[4096..4096 + sq.len()], sq.as_slice());
}

#[test]
fn build_image_refuses_a_recipe_for_another_partition() {
    let _g = serial();
    let d = tempfile::tempdir().unwrap();
    let sq = make_squashfs(d.path(), "xz", 131072);
    let (base, layout) = flash_with(&sq, 1 << 20);
    let recipe = Recipe::parse("partition = \"rootfs\"\n").unwrap();
    let err = build_image(&base, &layout, &[], &recipe, d.path(), &d.path().join("w"));
    assert!(matches!(err, Err(ImageError::NoPartition(_))), "{err:?}");
}
