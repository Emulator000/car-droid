//! Partition layout of a raw SPI NOR flash image, recovered from the `mtdparts=` string the
//! bootloader carries and anchored on the Android boot image magic.

const MTDPARTS: &[u8] = b"mtdparts=";
/// What precedes `mtdparts=` in Allwinner's variable, whose last partition is implicit.
const SUNXI_PREFIX: &[u8] = b"sunxi_";
const ANDROID_MAGIC: &[u8] = b"ANDROID!";
const ALIGN: usize = 4096;

/// Why a layout could not be built.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum LayoutError {
    /// The image carries no `mtdparts=` string.
    #[error("no mtdparts partition string found in the image")]
    NoPartitionString,
    /// The partition string is malformed.
    #[error("malformed partition string: {0}")]
    BadPartitionString(String),
    /// No offset gives a layout whose partitions start with known magics.
    #[error("cannot determine the base offset of the first partition")]
    NoBaseOffset,
    /// A partition does not fit in the flash.
    #[error("partition `{0}` does not fit in the flash")]
    Overflow(String),
}

/// One named region of the flash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Partition {
    /// Partition name from the partition string.
    pub name: String,
    /// Start offset in bytes.
    pub offset: u64,
    /// Size in bytes.
    pub size: u64,
}

/// All partitions of a flash, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlashLayout {
    /// Total flash size in bytes.
    pub flash_size: u64,
    /// Partitions in flash order.
    pub partitions: Vec<Partition>,
}

fn bad(msg: impl Into<String>) -> LayoutError {
    LayoutError::BadPartitionString(msg.into())
}

fn parse_size(s: &str) -> Result<Option<u64>, LayoutError> {
    if s == "-" {
        return Ok(None);
    }
    let (digits, mult) = match s.chars().last() {
        Some('K' | 'k') => (&s[..s.len() - 1], 1024),
        Some('M' | 'm') => (&s[..s.len() - 1], 1024 * 1024),
        _ => (s, 1),
    };
    let n: u64 = digits.parse().map_err(|_| bad(format!("bad size `{s}`")))?;
    let bytes = n
        .checked_mul(mult)
        .ok_or_else(|| bad(format!("size `{s}` too large")))?;
    Ok(if bytes == 0 { None } else { Some(bytes) })
}

/// Parse `spi0.0:2048K(boot),...,0K(UDISK)` into `(name, size)` pairs. A size of `None`
/// means "the rest of the flash" (`0K` or `-`). A leading `mtdparts=` is tolerated.
pub fn parse_partition_string(spec: &str) -> Result<Vec<(String, Option<u64>)>, LayoutError> {
    let spec = spec.strip_prefix("mtdparts=").unwrap_or(spec);
    let list = spec.split_once(':').map_or(spec, |(_, rest)| rest);
    let mut out = Vec::new();
    for entry in list.split(',') {
        let (size, rest) = entry
            .split_once('(')
            .ok_or_else(|| bad(format!("entry `{entry}` has no `(name)`")))?;
        let name = rest
            .strip_suffix(')')
            .ok_or_else(|| bad(format!("entry `{entry}` has no closing `)`")))?;
        if name.is_empty() {
            return Err(bad("empty partition name"));
        }
        out.push((name.to_string(), parse_size(size)?));
    }
    Ok(out)
}

impl FlashLayout {
    /// Lay the partitions of `spec` out one after the other starting at `base`.
    pub fn from_spec(spec: &str, base: u64, flash_size: u64) -> Result<Self, LayoutError> {
        let mut offset = base;
        let mut partitions = Vec::new();
        for (name, size) in parse_partition_string(spec)? {
            let size = match size {
                Some(s) => s,
                None => flash_size
                    .checked_sub(offset)
                    .ok_or_else(|| LayoutError::Overflow(name.clone()))?,
            };
            let end = offset
                .checked_add(size)
                .filter(|e| *e <= flash_size)
                .ok_or_else(|| LayoutError::Overflow(name.clone()))?;
            partitions.push(Partition { name, offset, size });
            offset = end;
        }
        Ok(Self {
            flash_size,
            partitions,
        })
    }

    /// Recover the layout of a raw flash image from its `mtdparts=` string, trying every
    /// 4 KiB-aligned `ANDROID!` in the first quarter as the base and keeping the layout
    /// with the most partitions that start with a known magic (at least two).
    pub fn discover(image: &[u8]) -> Result<Self, LayoutError> {
        let flash_size = image.len() as u64;
        let mut error = LayoutError::NoPartitionString;
        let mut from = 0;
        while let Some(rel) = image[from..]
            .windows(MTDPARTS.len())
            .position(|w| w == MTDPARTS)
        {
            let start = from + rel + MTDPARTS.len();
            from = start;
            let tail = &image[start..];
            let end = tail
                .iter()
                .position(|b| !b.is_ascii_graphic())
                .unwrap_or(tail.len());
            let Ok(spec) = std::str::from_utf8(&tail[..end]) else {
                continue;
            };
            let sunxi = image[..start - MTDPARTS.len()].ends_with(SUNXI_PREFIX);
            match Self::discover_with(image, spec, flash_size) {
                Ok(mut layout) => {
                    if sunxi {
                        layout.add_sunxi_udisk();
                    }
                    return Ok(layout);
                }
                Err(e @ LayoutError::BadPartitionString(_)) => {
                    if error == LayoutError::NoPartitionString
                        || matches!(error, LayoutError::BadPartitionString(_))
                    {
                        error = e;
                    }
                }
                Err(e) => error = e,
            }
        }
        Err(error)
    }

    /// Allwinner's `sunxi_mtdparts` leaves out its last partition, UDISK (the user storage),
    /// which the kernel adds over the rest of the flash: add it when the string stops short.
    fn add_sunxi_udisk(&mut self) {
        let end = self
            .partitions
            .last()
            .map_or(0, |p| p.offset.saturating_add(p.size));
        if end < self.flash_size && self.get("UDISK").is_none() {
            self.partitions.push(Partition {
                name: "UDISK".into(),
                offset: end,
                size: self.flash_size - end,
            });
        }
    }

    /// Search the base offset for one candidate partition string.
    fn discover_with(image: &[u8], spec: &str, flash_size: u64) -> Result<Self, LayoutError> {
        parse_partition_string(spec)?;
        let mut best: Option<(usize, Self)> = None;
        for off in (0..image.len() / 4).step_by(ALIGN) {
            if !image[off..].starts_with(ANDROID_MAGIC) {
                continue;
            }
            let Ok(layout) = Self::from_spec(spec, off as u64, flash_size) else {
                continue;
            };
            let score = layout
                .partitions
                .iter()
                .filter(|p| {
                    layout
                        .slice(image, &p.name)
                        .is_some_and(|b| known_magic(b).is_some())
                })
                .count();
            if best.as_ref().is_none_or(|(s, _)| score > *s) {
                best = Some((score, layout));
            }
        }
        match best {
            Some((score, layout)) if score >= 2 => Ok(layout),
            _ => Err(LayoutError::NoBaseOffset),
        }
    }

    /// Look a partition up by name.
    pub fn get(&self, name: &str) -> Option<&Partition> {
        self.partitions.iter().find(|p| p.name == name)
    }

    /// The bytes of a partition within `image`, if it exists and lies inside the image.
    pub fn slice<'a>(&self, image: &'a [u8], name: &str) -> Option<&'a [u8]> {
        let p = self.get(name)?;
        let start = usize::try_from(p.offset).ok()?;
        let end = usize::try_from(p.offset.checked_add(p.size)?).ok()?;
        image.get(start..end)
    }
}

/// Name the content type of a partition from its first bytes.
pub fn known_magic(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(ANDROID_MAGIC) {
        Some("android-boot")
    } else if bytes.starts_with(b"hsqs") {
        Some("squashfs")
    } else if bytes.starts_with(&[0x85, 0x19]) || bytes.starts_with(&[0x19, 0x85]) {
        Some("jffs2")
    } else {
        None
    }
}
