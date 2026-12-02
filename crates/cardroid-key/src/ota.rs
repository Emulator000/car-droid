//! Reader for the vendor's SWUpdate OTA packages (`update.img`).
//!
//! Layout: a first line `<32 hex md5>  <name>\n`, then a cpio archive (`070701` newc or
//! `070702` newc with checksum) whose MD5 is the one on the first line. In `070702` the
//! per-file check field is the 32-bit wrapping sum of the file's bytes. Names and data are
//! padded to 4 bytes relative to the start of the cpio part, not of the file.

use std::path::Path;

use md5::{Digest, Md5};

use crate::error::ImageError;

const HEADER: usize = 110;

/// A file extracted from an OTA package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtaEntry {
    /// Base name the file was written under.
    pub name: String,
    /// Size in bytes.
    pub size: u64,
}

fn bad(msg: impl Into<String>) -> ImageError {
    ImageError::BadOta(msg.into())
}

fn field(header: &[u8], index: usize) -> Result<u32, ImageError> {
    let at = 6 + index * 8;
    let text = std::str::from_utf8(&header[at..at + 8]).map_err(|_| bad("non-ASCII header"))?;
    u32::from_str_radix(text, 16).map_err(|_| bad(format!("bad hex field `{text}`")))
}

fn align4(n: usize) -> Result<usize, ImageError> {
    n.checked_add(3)
        .map(|v| v & !3)
        .ok_or_else(|| bad("offset overflow"))
}

/// Check the MD5 and parse the cpio archive of `update_img`, writing every regular file to
/// `out` under its base name (nothing is ever written outside `out`).
pub fn unpack_ota(update_img: &[u8], out: &Path) -> Result<Vec<OtaEntry>, ImageError> {
    let nl = update_img
        .iter()
        .position(|b| *b == b'\n')
        .ok_or_else(|| bad("no checksum line"))?;
    let first = std::str::from_utf8(&update_img[..nl]).map_err(|_| bad("bad checksum line"))?;
    let want = first
        .split_whitespace()
        .next()
        .filter(|h| h.len() == 32 && h.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| bad("first line does not start with a 32-digit MD5"))?;
    let cpio = &update_img[nl + 1..];
    let got = hex::encode(Md5::digest(cpio));
    if !got.eq_ignore_ascii_case(want) {
        return Err(bad(format!(
            "MD5 mismatch: header says {want}, data is {got}"
        )));
    }

    std::fs::create_dir_all(out)
        .map_err(|e| ImageError::io(format!("creating {}", out.display()), e))?;
    let mut entries: Vec<OtaEntry> = Vec::new();
    let mut pos = 0usize;
    loop {
        let header = cpio
            .get(
                pos..pos
                    .checked_add(HEADER)
                    .ok_or_else(|| bad("offset overflow"))?,
            )
            .ok_or_else(|| bad("truncated header"))?;
        let with_sum = match &header[..6] {
            b"070701" => false,
            b"070702" => true,
            _ => return Err(bad(format!("bad cpio magic at offset {pos}"))),
        };
        let mode = field(header, 1)?;
        let size = field(header, 6)? as usize;
        let name_len = field(header, 11)? as usize;
        let check = field(header, 12)?;
        let name_start = pos + HEADER;
        let name_end = name_start
            .checked_add(name_len)
            .ok_or_else(|| bad("offset overflow"))?;
        let raw_name = cpio
            .get(name_start..name_end)
            .ok_or_else(|| bad("truncated name"))?;
        let name = std::str::from_utf8(raw_name.strip_suffix(&[0]).unwrap_or(raw_name))
            .map_err(|_| bad("non-UTF-8 entry name"))?;
        if name == "TRAILER!!!" {
            break;
        }
        let data_start = align4(name_end)?;
        let data_end = data_start
            .checked_add(size)
            .ok_or_else(|| bad("offset overflow"))?;
        let data = cpio
            .get(data_start..data_end)
            .ok_or_else(|| bad(format!("truncated data of `{name}`")))?;
        pos = align4(data_end)?;

        if mode & 0o170000 != 0o100000 {
            continue; // directories, links and nodes carry no firmware payload
        }
        if with_sum {
            let sum = data
                .iter()
                .fold(0u32, |acc, b| acc.wrapping_add(u32::from(*b)));
            if sum != check {
                return Err(bad(format!(
                    "checksum mismatch in `{name}`: header {check:#010x}, data {sum:#010x}"
                )));
            }
        }
        let base = name.rsplit('/').next().unwrap_or("");
        if base.is_empty() || base == "." || base == ".." {
            return Err(bad(format!("unusable entry name `{name}`")));
        }
        if entries.iter().any(|e| e.name == base) {
            return Err(bad(format!("two entries share the base name `{base}`")));
        }
        let target = out.join(base);
        if std::fs::symlink_metadata(&target).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(bad(format!("{} is a symlink", target.display())));
        }
        std::fs::write(&target, data)
            .map_err(|e| ImageError::io(format!("writing {}", target.display()), e))?;
        entries.push(OtaEntry {
            name: base.into(),
            size: size as u64,
        });
    }
    Ok(entries)
}
