//! The real-key check for the in-memory image builder (Windows and macOS): builds a key's image
//! from a real flash image both ways on Linux, with squashfs-tools and in memory, and compares
//! the two filesystems entry by entry. Prints paths and sizes only, never contents.
//!
//! ```sh
//! cargo run -p cardroid-key --example compare_builders -- <flash.bin> <payload dir>
//! ```
//!
//! `<payload dir>` holds `recipe.toml` and the files it puts, as `contrib/key/build.sh <key>
//! release` stages them in `local/key/<key>/release/`. To check a vendor update too, write its
//! partition into a copy of the backup first (`cardroid-key replace`). Exit status 1 when the
//! builders differ.

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("compare_builders needs Linux and squashfs-tools (the builder it compares with)");
    std::process::exit(2);
}

#[cfg(target_os = "linux")]
fn main() {
    use cardroid_key::memfs::{Tree, differences};
    use cardroid_key::{FlashLayout, Recipe, build_image, build_image_in_memory, squash_info};

    let args: Vec<String> = std::env::args().skip(1).collect();
    let [image, payload] = args.as_slice() else {
        eprintln!("usage: compare_builders <flash image> <payload dir with recipe.toml>");
        std::process::exit(2);
    };
    let fail = |what: &str, e: &dyn std::fmt::Display| -> ! {
        eprintln!("{what}: {e}");
        std::process::exit(2);
    };
    let base = std::fs::read(image).unwrap_or_else(|e| fail(image, &e));
    let layout = FlashLayout::discover(&base).unwrap_or_else(|e| fail("layout", &e));
    let payload = std::path::Path::new(payload);
    let recipe = Recipe::load(&payload.join("recipe.toml")).unwrap_or_else(|e| fail("recipe", &e));
    let work = tempfile::tempdir().unwrap_or_else(|e| fail("temp folder", &e));
    let started = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as u32)
        .unwrap_or(0);
    let linux = build_image(
        &base,
        &layout,
        &[],
        &recipe,
        payload,
        &work.path().join("w"),
    )
    .unwrap_or_else(|e| fail("squashfs-tools build", &e));
    let memory = build_image_in_memory(&base, &layout, &[], &recipe, payload)
        .unwrap_or_else(|e| fail("in-memory build", &e));
    let part = |img: &[u8]| {
        layout
            .slice(img, &recipe.partition)
            .unwrap_or_default()
            .to_vec()
    };
    let (l, m) = (part(&linux.image), part(&memory.image));
    println!(
        "partition {}: {} bytes; squashfs-tools {} bytes, in memory {} bytes",
        recipe.partition, linux.max, linux.used, memory.used
    );
    let (il, im) = (squash_info(&l), squash_info(&m));
    println!("squashfs-tools: {il:?}\nin memory:      {im:?}");
    let flags = |b: &[u8]| u16::from_le_bytes([b[24], b[25]]);
    let mut differ = il.ok() != im.ok()
        || l[8..12] != m[8..12]
        || (flags(&l) & 0x400) != (flags(&m) & 0x400)
        || linux.image.len() != memory.image.len();
    let outside = linux
        .image
        .iter()
        .zip(&memory.image)
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .map(|(i, _)| i as u64)
        .filter(|i| {
            layout
                .get(&recipe.partition)
                .is_none_or(|p| *i < p.offset || *i >= p.offset + p.size)
        })
        .count();
    if outside > 0 {
        println!("{outside} bytes differ outside the partition");
        differ = true;
    }
    let (tl, tm) = (
        Tree::read(&l).unwrap_or_else(|e| fail("reading the squashfs-tools build", &e)),
        Tree::read(&m).unwrap_or_else(|e| fail("reading the in-memory build", &e)),
    );
    let diff = differences(&tl, &tm, started);
    for line in &diff {
        println!("{line}");
    }
    println!(
        "{} entries; {}",
        tl.entries.len(),
        if diff.is_empty() && !differ {
            "the builders agree"
        } else {
            "THE BUILDERS DIFFER"
        }
    );
    if !diff.is_empty() || differ {
        std::process::exit(1);
    }
}
