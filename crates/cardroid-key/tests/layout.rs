use cardroid_key::{FlashLayout, LayoutError, known_magic, parse_partition_string};

const FLASH: usize = 16 * 1024 * 1024;
const SPEC: &str =
    "spi0.0:2048K(boot),2048K(recovery),3584K(rootfs),256K(env),6912K(customer),64K(private)";

fn image(base: usize, spec: &str, magics: &[(usize, &[u8])]) -> Vec<u8> {
    let mut img = vec![0xFF; FLASH];
    let s = format!("console=ttyS0 mtdparts={spec} root=/dev/mtdblock2\0");
    img[0x1000..0x1000 + s.len()].copy_from_slice(s.as_bytes());
    img[base..base + 8].copy_from_slice(b"ANDROID!");
    for (off, m) in magics {
        img[*off..*off + m.len()].copy_from_slice(m);
    }
    img
}

#[test]
fn parses_sunxi_partition_string() {
    let parts =
        parse_partition_string("spi0.0:2048K(boot),1M(recovery),4096(x),0K(UDISK)").unwrap();
    assert_eq!(
        parts,
        vec![
            ("boot".to_string(), Some(2048 * 1024)),
            ("recovery".to_string(), Some(1024 * 1024)),
            ("x".to_string(), Some(4096)),
            ("UDISK".to_string(), None),
        ]
    );
    assert!(matches!(
        parse_partition_string("spi0.0:12Q(boot)"),
        Err(LayoutError::BadPartitionString(_))
    ));
    assert!(parse_partition_string("spi0.0:").is_err());
}

#[test]
fn rest_of_flash_partition() {
    let l = FlashLayout::from_spec("spi0.0:1M(a),-(rest)", 0x80000, FLASH as u64).unwrap();
    assert_eq!(l.get("a").unwrap().offset, 0x80000);
    let rest = l.get("rest").unwrap();
    assert_eq!(rest.offset, 0x80000 + 1024 * 1024);
    assert_eq!(rest.offset + rest.size, FLASH as u64);
}

#[test]
fn discovers_base_from_magics() {
    let base = 0x80000;
    let mut img = image(base, SPEC, &[]);
    let l0 = FlashLayout::from_spec(SPEC, base as u64, FLASH as u64).unwrap();
    let rootfs = l0.get("rootfs").unwrap().offset as usize;
    let recovery = l0.get("recovery").unwrap().offset as usize;
    img[rootfs..rootfs + 4].copy_from_slice(b"hsqs");
    img[recovery..recovery + 8].copy_from_slice(b"ANDROID!");
    let l = FlashLayout::discover(&img).unwrap();
    assert_eq!(l, l0);
    assert_eq!(l.get("boot").unwrap().offset, base as u64);
    assert_eq!(
        known_magic(l.slice(&img, "rootfs").unwrap()),
        Some("squashfs")
    );
    assert_eq!(
        known_magic(l.slice(&img, "boot").unwrap()),
        Some("android-boot")
    );
    assert!(l.slice(&img, "nope").is_none());
    assert_eq!(known_magic(&[0x85, 0x19]), Some("jffs2"));
    assert_eq!(known_magic(&[0x19, 0x85]), Some("jffs2"));
    assert_eq!(known_magic(b"zzzz"), None);
}

#[test]
fn rejects_image_without_partition_string() {
    let img = vec![0xFF; FLASH];
    assert!(matches!(
        FlashLayout::discover(&img),
        Err(LayoutError::NoPartitionString)
    ));
}

#[test]
fn rejects_layout_without_two_magics() {
    let img = image(0x80000, SPEC, &[]);
    assert!(matches!(
        FlashLayout::discover(&img),
        Err(LayoutError::NoBaseOffset)
    ));
}

#[test]
fn partition_past_flash_end_is_overflow() {
    let r = FlashLayout::from_spec("spi0.0:8M(a),8M(b)", 0x80000, FLASH as u64);
    assert!(matches!(r, Err(LayoutError::Overflow(n)) if n == "b"));
}

const SPEC3: &str = "spi0.0:1M(a),1M(b),1M(c)";

fn put(img: &mut [u8], off: usize, bytes: &[u8]) {
    img[off..off + bytes.len()].copy_from_slice(bytes);
}

fn blank_with(text: &[u8], at: usize) -> Vec<u8> {
    let mut img = vec![0xFF; FLASH];
    put(&mut img, at, text);
    img
}

#[test]
fn skips_unparsable_mtdparts_before_the_real_one() {
    let mut img = blank_with(b"mtdparts=%s\0", 0x800);
    put(&mut img, 0x1000, format!("mtdparts={SPEC3}\0").as_bytes());
    put(&mut img, 0x100000, b"ANDROID!");
    put(&mut img, 0x200000, b"hsqs");
    let l = FlashLayout::discover(&img).unwrap();
    assert_eq!(l.get("a").unwrap().offset, 0x100000);
}

#[test]
fn partition_string_ends_at_erased_flash() {
    let mut img = blank_with(format!("mtdparts={SPEC3}").as_bytes(), 0x1000);
    put(&mut img, 0x100000, b"ANDROID!");
    put(&mut img, 0x200000, b"hsqs");
    let l = FlashLayout::discover(&img).unwrap();
    assert_eq!(l.partitions.len(), 3);
    assert_eq!(l.get("c").unwrap().offset, 0x300000);
}

#[test]
fn best_scoring_base_wins() {
    let mut img = blank_with(format!("mtdparts={SPEC3}\0").as_bytes(), 0x1000);
    // Base 0x100000 scores 1; base 0x180000 scores 3.
    put(&mut img, 0x100000, b"ANDROID!");
    put(&mut img, 0x180000, b"ANDROID!");
    put(&mut img, 0x280000, b"hsqs");
    put(&mut img, 0x380000, &[0x85, 0x19]);
    let l = FlashLayout::discover(&img).unwrap();
    assert_eq!(l.get("a").unwrap().offset, 0x180000);
}

#[test]
fn tie_prefers_lowest_base() {
    let mut img = blank_with(format!("mtdparts={SPEC3}\0").as_bytes(), 0x1000);
    // Both bases score 2.
    put(&mut img, 0x100000, b"ANDROID!");
    put(&mut img, 0x180000, b"ANDROID!");
    put(&mut img, 0x200000, b"hsqs");
    put(&mut img, 0x280000, b"hsqs");
    let l = FlashLayout::discover(&img).unwrap();
    assert_eq!(l.get("a").unwrap().offset, 0x100000);
}

/// Allwinner's `sunxi_mtdparts` leaves out the last partition, UDISK, which the kernel adds
/// over the rest of the flash.
#[test]
fn sunxi_string_gets_the_implicit_udisk() {
    let base = 0x80000;
    let mut img = image(base, SPEC, &[]);
    let at = img.windows(9).position(|w| w == b"mtdparts=").unwrap();
    img.copy_within(at..at + 200, at + 6);
    img[at..at + 6].copy_from_slice(b"sunxi_");
    let plain = FlashLayout::from_spec(SPEC, base as u64, FLASH as u64).unwrap();
    for name in ["rootfs", "customer"] {
        let off = plain.get(name).unwrap().offset as usize;
        img[off..off + 4].copy_from_slice(b"hsqs");
    }
    let l = FlashLayout::discover(&img).unwrap();
    let last = plain.partitions.last().unwrap();
    let rest = last.offset + last.size;
    assert_eq!(l.partitions.len(), plain.partitions.len() + 1);
    let udisk = l.get("UDISK").expect("the implicit UDISK partition");
    assert_eq!((udisk.offset, udisk.size), (rest, FLASH as u64 - rest));

    // A plain `mtdparts` string is taken as it is.
    let mut plain_img = image(base, SPEC, &[]);
    let off = plain.get("rootfs").unwrap().offset as usize;
    plain_img[off..off + 4].copy_from_slice(b"hsqs");
    assert!(
        FlashLayout::discover(&plain_img)
            .unwrap()
            .get("UDISK")
            .is_none()
    );
}
