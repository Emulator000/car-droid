//! The `lypack` archive some keys' vendor software keeps libraries in (the smartBox's
//! `app/lylink`, unpacked by the vendor's `lypack d` at every start).
//!
//! The format was observed by comparing archives with what the vendor's tool extracts; no
//! vendor code is copied. An archive is a standard zip whose first 128 bytes are XOR-ed with
//! the repeating key `ya-iepc` and whose last 128 bytes are XOR-ed with the repeating key
//! `aoyutec` (indexed from the start of that span), followed by the ten bytes `lypackfile`.
//! Entries are stored or deflated, without zip encryption.

use crate::error::ImageError;

/// The bytes that end every archive.
pub const MARKER: &[u8] = b"lypackfile";
const HEAD_KEY: &[u8] = b"ya-iepc";
const TAIL_KEY: &[u8] = b"aoyutec";
const SPAN: usize = 128;
/// The largest entry [`extract`] unpacks.
pub const MAX_ENTRY: usize = 64 << 20;

const LOCAL: u32 = 0x0403_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const END: u32 = 0x0605_4b50;

fn bad(reason: impl Into<String>) -> ImageError {
    ImageError::BadArchive(reason.into())
}

/// XORs the head and tail spans; applying it twice gives the input back.
fn xor_spans(zip: &mut [u8]) {
    for (i, b) in zip.iter_mut().take(SPAN).enumerate() {
        *b ^= HEAD_KEY[i % HEAD_KEY.len()];
    }
    let start = zip.len().saturating_sub(SPAN);
    for (i, b) in zip[start..].iter_mut().enumerate() {
        *b ^= TAIL_KEY[i % TAIL_KEY.len()];
    }
}

/// The zip inside an archive.
///
/// # Errors
/// [`ImageError::BadArchive`] when the marker is missing.
pub fn decode(archive: &[u8]) -> Result<Vec<u8>, ImageError> {
    let zip = archive
        .strip_suffix(MARKER)
        .ok_or_else(|| bad("the `lypackfile` marker is missing"))?;
    let mut zip = zip.to_vec();
    xor_spans(&mut zip);
    Ok(zip)
}

/// An archive holding `zip` (the inverse of [`decode`]).
pub fn encode(zip: &[u8]) -> Vec<u8> {
    let mut out = zip.to_vec();
    xor_spans(&mut out);
    out.extend_from_slice(MARKER);
    out
}

fn u16_at(b: &[u8], at: usize) -> Option<usize> {
    let bytes = b.get(at..at.checked_add(2)?)?;
    Some(usize::from(u16::from_le_bytes([bytes[0], bytes[1]])))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    let bytes = b.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn size_at(b: &[u8], at: usize) -> Option<usize> {
    u32_at(b, at).and_then(|v| usize::try_from(v).ok())
}

/// One central directory entry.
struct Entry<'a> {
    name: &'a [u8],
    flags: usize,
    method: usize,
    crc: u32,
    packed: usize,
    size: usize,
    local: usize,
}

fn entries(zip: &[u8]) -> Result<Vec<Entry<'_>>, ImageError> {
    let truncated = || bad("truncated or not a zip");
    let tail_from = zip.len().saturating_sub(22 + 0xffff);
    let end = (tail_from..zip.len().saturating_sub(21))
        .rev()
        .find(|&at| u32_at(zip, at) == Some(END))
        .ok_or_else(|| bad("no end of central directory"))?;
    let count = u16_at(zip, end + 10).ok_or_else(truncated)?;
    let mut at = size_at(zip, end + 16).ok_or_else(truncated)?;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        if u32_at(zip, at) != Some(CENTRAL) {
            return Err(bad("broken central directory"));
        }
        let field = |off: usize| size_at(zip, at + off).ok_or_else(truncated);
        let short = |off: usize| u16_at(zip, at + off).ok_or_else(truncated);
        let (name_len, extra_len, comment_len) = (short(28)?, short(30)?, short(32)?);
        let name = zip.get(at + 46..at + 46 + name_len).ok_or_else(truncated)?;
        out.push(Entry {
            name,
            flags: short(8)?,
            method: short(10)?,
            crc: u32_at(zip, at + 16).ok_or_else(truncated)?,
            packed: field(20)?,
            size: field(24)?,
            local: field(42)?,
        });
        at += 46 + name_len + extra_len + comment_len;
    }
    Ok(out)
}

fn unpack(zip: &[u8], entry: &Entry<'_>, name: &str) -> Result<Vec<u8>, ImageError> {
    let fail = |why: &str| bad(format!("`{name}`: {why}"));
    if entry.flags & 1 != 0 {
        return Err(fail("encrypted entries are not supported"));
    }
    if entry.size > MAX_ENTRY {
        return Err(fail("larger than an entry may be"));
    }
    if u32_at(zip, entry.local) != Some(LOCAL) {
        return Err(fail("no local header where the directory says"));
    }
    let name_len = u16_at(zip, entry.local + 26).ok_or_else(|| fail("truncated"))?;
    let extra_len = u16_at(zip, entry.local + 28).ok_or_else(|| fail("truncated"))?;
    let start = entry.local + 30 + name_len + extra_len;
    let packed = zip
        .get(start..start.saturating_add(entry.packed))
        .ok_or_else(|| fail("data runs past the end"))?;
    let data = match entry.method {
        0 => packed.to_vec(),
        8 => miniz_oxide::inflate::decompress_to_vec_with_limit(packed, entry.size)
            .map_err(|_| fail("deflate data is damaged"))?,
        _ => return Err(fail("unsupported compression method")),
    };
    if data.len() != entry.size {
        return Err(fail("size differs from the directory"));
    }
    if crc32fast::hash(&data) != entry.crc {
        return Err(fail("CRC mismatch"));
    }
    Ok(data)
}

/// The entries called `names`, in that order, unpacked and checked against their CRC.
///
/// # Errors
/// [`ImageError::BadArchive`] naming what failed: a missing marker or entry, a damaged zip or
/// entry, or an unsupported one.
pub fn extract(archive: &[u8], names: &[&str]) -> Result<Vec<(String, Vec<u8>)>, ImageError> {
    let zip = decode(archive)?;
    let all = entries(&zip)?;
    names
        .iter()
        .map(|&name| {
            let entry = all
                .iter()
                .find(|e| e.name == name.as_bytes())
                .ok_or_else(|| bad(format!("no entry `{name}`")))?;
            Ok((name.to_owned(), unpack(&zip, entry, name)?))
        })
        .collect()
}
