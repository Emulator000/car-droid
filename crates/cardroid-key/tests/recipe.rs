// Unix only: folders with Unix modes, symlinks and `sh`.
#![cfg(unix)]
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;

use cardroid_key::{ImageError, Op, Recipe, apply};

fn setup() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("root");
    let rdir = d.path().join("recipe");
    std::fs::create_dir_all(root.join("app")).unwrap();
    std::fs::create_dir_all(&rdir).unwrap();
    std::fs::write(
        root.join("app/lyLink.sh"),
        "#!/bin/sh\nstart() {\n    raaservice -B -w\n}\necho raaservice -B -w\n",
    )
    .unwrap();
    std::fs::write(root.join("app/lib.so"), "x").unwrap();
    std::fs::write(rdir.join("cardroid-agent"), "binary").unwrap();
    (d, root, rdir)
}

fn recipe(ops: &str) -> Recipe {
    Recipe::parse(&format!("partition = \"customer\"\n{ops}")).unwrap()
}

fn read(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap()
}

#[test]
fn recipe_parses_example_with_both_mode_spellings() {
    let r = Recipe::parse(
        r#"
partition = "customer"
[[op]]
kind = "put"
src = "cardroid-agent"
dst = "app/cardroid-agent"
mode = "0755"
[[op]]
kind = "put"
src = "a"
dst = "b"
mode = 493
[[op]]
kind = "replace_line"
file = "app/lyLink.sh"
find = "raaservice -B -w"
replace = "/mnt/customer/app/cardroid-supervisor"
[[op]]
kind = "remove"
path = "app/libwcarplay_new.so"
"#,
    )
    .unwrap();
    assert_eq!(r.partition, "customer");
    assert_eq!(r.ops.len(), 4);
    assert!(matches!(&r.ops[0], Op::Put { mode: 0o755, .. }));
    assert!(matches!(&r.ops[1], Op::Put { mode: 0o755, .. }));
    assert!(Recipe::parse("partition = \"x\"\n[[op]]\nkind = \"nope\"").is_err());
}

#[test]
fn recipe_replaces_exactly_one_line() {
    let (_d, root, rdir) = setup();
    let r = recipe(
        "[[op]]\nkind='replace_line'\nfile='app/lyLink.sh'\nfind='raaservice -B -w'\nreplace='/mnt/customer/app/cardroid-supervisor'\n",
    );
    // the `echo ...` line differs, so only the indented one matches
    let log = apply(&r, &root, &rdir).unwrap();
    assert_eq!(log.len(), 1);
    assert_eq!(
        read(&root.join("app/lyLink.sh")),
        "#!/bin/sh\nstart() {\n    /mnt/customer/app/cardroid-supervisor\n}\necho raaservice -B -w\n"
    );
}

#[test]
fn recipe_refuses_ambiguous_line() {
    let (_d, root, rdir) = setup();
    std::fs::write(root.join("dup"), "a\n a \nb\n").unwrap();
    let r = recipe("[[op]]\nkind='replace_line'\nfile='dup'\nfind='a'\nreplace='z'\n");
    assert!(matches!(
        apply(&r, &root, &rdir),
        Err(ImageError::Ambiguous { count: 2, .. })
    ));
    assert_eq!(read(&root.join("dup")), "a\n a \nb\n");
    let r = recipe("[[op]]\nkind='replace_line'\nfile='dup'\nfind='c'\nreplace='z'\n");
    assert!(matches!(
        apply(&r, &root, &rdir),
        Err(ImageError::NoMatch { .. })
    ));
}

#[test]
fn recipe_refuses_escaping_paths() {
    let (d, root, rdir) = setup();
    std::fs::write(d.path().join("outside"), "secret").unwrap();
    for ops in [
        "[[op]]\nkind='remove'\npath='../outside'\n",
        "[[op]]\nkind='remove'\npath='/etc/passwd'\n",
        "[[op]]\nkind='put'\nsrc='cardroid-agent'\ndst='app/../../x'\n",
        "[[op]]\nkind='put'\nsrc='../x'\ndst='x'\n",
        "[[op]]\nkind='replace_line'\nfile='/etc/passwd'\nfind='a'\nreplace='b'\n",
    ] {
        assert!(
            matches!(
                apply(&recipe(ops), &root, &rdir),
                Err(ImageError::UnsafePath(..))
            ),
            "{ops}"
        );
    }
    // symlinks already in the tree
    symlink(d.path(), root.join("escape")).unwrap();
    for ops in [
        "[[op]]\nkind='put'\nsrc='cardroid-agent'\ndst='escape/new'\n",
        "[[op]]\nkind='remove'\npath='escape/outside'\n",
        "[[op]]\nkind='replace_line'\nfile='escape/outside'\nfind='secret'\nreplace='b'\n",
    ] {
        assert!(
            matches!(
                apply(&recipe(ops), &root, &rdir),
                Err(ImageError::UnsafePath(..))
            ),
            "{ops}"
        );
    }
    assert_eq!(read(&d.path().join("outside")), "secret");
    assert!(!d.path().join("new").exists());
}

#[test]
fn recipe_put_sets_mode() {
    let (_d, root, rdir) = setup();
    let r = recipe(
        "[[op]]\nkind='put'\nsrc='cardroid-agent'\ndst='new/dir/cardroid-agent'\nmode='0755'\n",
    );
    apply(&r, &root, &rdir).unwrap();
    let p = root.join("new/dir/cardroid-agent");
    assert_eq!(read(&p), "binary");
    assert_eq!(
        std::fs::metadata(&p).unwrap().permissions().mode() & 0o7777,
        0o755
    );
    // overwriting keeps working and applies the new mode
    let r = recipe(
        "[[op]]\nkind='put'\nsrc='cardroid-agent'\ndst='new/dir/cardroid-agent'\nmode=420\n",
    );
    apply(&r, &root, &rdir).unwrap();
    assert_eq!(
        std::fs::metadata(&p).unwrap().permissions().mode() & 0o7777,
        0o644
    );
}

#[test]
fn recipe_remove_deletes_files_and_trees() {
    let (_d, root, rdir) = setup();
    apply(
        &recipe("[[op]]\nkind='remove'\npath='app/lib.so'\n[[op]]\nkind='remove'\npath='app'\n"),
        &root,
        &rdir,
    )
    .unwrap();
    assert!(!root.join("app").exists());
    assert!(apply(&recipe("[[op]]\nkind='remove'\npath='app'\n"), &root, &rdir).is_err());
}
