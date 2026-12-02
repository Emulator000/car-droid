//! Dump, verify, flash and restore, with the safety checks that keep a device from being
//! written without a verified backup of that same device.
//!
//! `flash` plans against what is on the key, read in full just before (also a second
//! identity check, through the bootloader bytes), and writes whole 64 KiB-aligned spans so
//! that the flash's sector erases never touch bytes the plan did not mean to change. Once a
//! write has started, every error says that the key is partly written and how to restore it.

use std::io;
use std::path::{Path, PathBuf};

use crate::fel::{FelBackend, FelError, FelInfo};
use crate::layout::{FlashLayout, LayoutError};
use crate::manifest::{BackupManifest, ManifestError, sha256_file};

/// Identical full reads required before a dump counts as a backup.
const REQUIRED_READS: u8 = 3;
const IMAGE_NAME: &str = "flash.bin";
/// Alignment and granularity of every flash write: a write covers whole 64 KiB blocks, so
/// the sector erases `xfel` performs around it stay inside it (see [`FelBackend::write`]).
pub const WRITE_ALIGN: u64 = 64 * 1024;

/// Why an operation was refused or failed.
#[derive(Debug, thiserror::Error)]
pub enum OpsError {
    /// The full reads of the flash did not all hash the same.
    #[error("the three flash reads differ; check the cable and try again")]
    ReadsDiffer,
    /// The connected chip is not the one the backup belongs to.
    #[error("backup belongs to chip {expected}, but the connected chip is {found}")]
    UniqueIdMismatch {
        /// Unique id in the manifest.
        expected: String,
        /// Unique id of the connected chip.
        found: String,
    },
    /// The chip's unique id is all zeros or all ones (eFuses never programmed), so it
    /// cannot tell keys apart and a backup cannot be bound to this key.
    #[error(
        "the chip reports an unprogrammed unique id (all zeros or all ones): it cannot tell \
         keys apart, so no backup can be bound to this key"
    )]
    DegenerateUniqueId,
    /// The key's bytes before the first partition differ from the backup's.
    #[error("this key's bootloader differs from the backup's: is it the same key?")]
    BootloaderMismatch,
    /// The backup is missing, altered or was not confirmed by three reads.
    #[error("the backup is not valid or was altered")]
    BackupCorrupt,
    /// A size differs from what was expected.
    #[error("size mismatch: expected {expected} bytes, found {found}")]
    SizeMismatch {
        /// Expected size.
        expected: u64,
        /// Size found.
        found: u64,
    },
    /// The new image changes bytes that belong to no partition.
    #[error(
        "the new image changes offset {offset:#x}, which is outside every partition, \
         compared with what is on the key"
    )]
    OutsidePartitions {
        /// First offending offset.
        offset: u64,
    },
    /// Partitions changed on the key since the backup while the new image keeps the
    /// backup's content there.
    #[error(
        "{} changed on the key since the backup (runtime data such as pairing, or an earlier \
         flash) while the new image keeps the backup's content there: pass --revert-drifted to \
         write the new image's content, --keep-drifted to leave what is on the key, or run \
         `cardroid-key restore` to go back to the backup",
        names.join(", ")
    )]
    Drifted {
        /// The drifted partitions, in flash order.
        names: Vec<String>,
    },
    /// What was read back after a write differs from what was written.
    #[error("read-back of `{name}` does not match what was written")]
    ReadBackMismatch {
        /// Partitions (or `flash`) that failed verification.
        name: String,
    },
    /// The device backend failed.
    #[error(transparent)]
    Fel(#[from] FelError),
    /// The partition layout could not be determined.
    #[error(transparent)]
    Layout(#[from] LayoutError),
    /// A local file operation failed.
    #[error("IO error: {0}")]
    Io(#[from] io::Error),
    /// A failure with the step that was running when it happened.
    #[error("{step} failed: {source}")]
    Step {
        /// What was being done, e.g. `read 2 of 3`.
        step: String,
        /// The underlying failure.
        source: Box<OpsError>,
    },
    /// A failure after the first write had started: the key holds a mix of old and new.
    #[error(
        "{source}; the key is partly written: run `cardroid-key restore --backup {}` to write the \
         backup back",
        backup.display()
    )]
    PartlyWritten {
        /// The backup to restore.
        backup: PathBuf,
        /// The underlying failure.
        source: Box<OpsError>,
    },
}

/// Name the step that was running when a result turned into an error.
trait StepContext<T> {
    fn step(self, step: impl FnOnce() -> String) -> Result<T, OpsError>;
}

impl<T, E: Into<OpsError>> StepContext<T> for Result<T, E> {
    fn step(self, step: impl FnOnce() -> String) -> Result<T, OpsError> {
        self.map_err(|e| OpsError::Step {
            step: step(),
            source: Box::new(e.into()),
        })
    }
}

fn partly_written(e: OpsError, backup_dir: &Path) -> OpsError {
    OpsError::PartlyWritten {
        backup: backup_dir.to_path_buf(),
        source: Box::new(e),
    }
}

/// A partition whose content differs between two images.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartitionChange {
    /// Partition name.
    pub name: String,
    /// Start offset in bytes.
    pub offset: u64,
    /// Size in bytes.
    pub size: u64,
}

/// What `flash` does with partitions that changed on the key since the backup while the new
/// image keeps the backup's content there ("drifted": runtime data such as pairing, or an
/// earlier flash).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DriftPolicy {
    /// Refuse to flash and name them.
    #[default]
    Refuse,
    /// Write the new image's content there (`--revert-drifted`).
    Revert,
    /// Leave what is on the key there (`--keep-drifted`).
    Keep,
}

/// One flash write: a 64 KiB-aligned range. Inside the partitions it names it carries the
/// new image; every other byte keeps what is on the key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    /// Start offset in bytes.
    pub offset: u64,
    /// Size in bytes.
    pub size: u64,
    /// The partitions written inside it, in flash order.
    pub partitions: Vec<String>,
}

/// What `flash` writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlashPlan {
    /// Partitions whose content on the key differs from the new image and that are written,
    /// in flash order.
    pub partitions: Vec<PartitionChange>,
    /// Partitions that changed on the key since the backup while the new image keeps the
    /// backup's content there.
    pub drifted: Vec<PartitionChange>,
    /// What happens to `drifted`: written ([`DriftPolicy::Revert`]) or left alone.
    pub drift: DriftPolicy,
    /// The writes, widened to whole 64 KiB blocks; empty when there is nothing to write.
    pub spans: Vec<Span>,
}

/// What `restore` noticed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestoreReport {
    /// Before the restore, the key's bytes before the first partition (its bootloader)
    /// differed from the backup's: perhaps not the key the backup came from. Restore writes
    /// anyway, being the way back. `false` when the backup's layout cannot be found.
    pub bootloader_differs: bool,
}

/// A scratch directory removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn create(parent: &Path, name: &str) -> io::Result<Self> {
        std::fs::create_dir_all(parent)?;
        let path = parent.join(format!(".{name}-{}.tmp", std::process::id()));
        if path.exists() {
            std::fs::remove_dir_all(&path)?;
        }
        std::fs::create_dir(&path)?;
        Ok(Self(path))
    }

    /// A scratch directory next to the backup directory.
    fn beside(backup_dir: &Path, name: &str) -> Result<Self, OpsError> {
        let parent = backup_dir
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        Scratch::create(parent, name).step(|| "creating temporary directory".into())
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn plain_component(s: &str) -> io::Result<()> {
    let ok = !s.is_empty()
        && !s.starts_with('.')
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if ok {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("`{s}` cannot be used in a directory name"),
        ))
    }
}

fn manifest_error(e: ManifestError) -> OpsError {
    match e {
        ManifestError::Io(e) => OpsError::Io(e),
        _ => OpsError::BackupCorrupt,
    }
}

/// All zeros or all ones (or empty): eFuses never programmed, the same on every such chip.
fn degenerate(unique_id: &str) -> bool {
    unique_id.chars().all(|c| c == '0') || unique_id.chars().all(|c| c.eq_ignore_ascii_case(&'f'))
}

/// Identify the chip; refuse one whose unique id cannot bind a backup.
fn identify(be: &mut dyn FelBackend) -> Result<FelInfo, OpsError> {
    let info = be.info().step(|| "identifying the chip".into())?;
    if degenerate(&info.unique_id) {
        return Err(OpsError::DegenerateUniqueId);
    }
    Ok(info)
}

/// Read the whole flash three times, require identical SHA-256, and store the result as
/// `<backup_root>/<date>-<label>/` with `flash.bin`, `flash.bin.sha256` and `manifest.toml`.
/// Nothing is left behind when any step fails.
pub fn dump(
    be: &mut dyn FelBackend,
    backup_root: &Path,
    label: &str,
    date: &str,
) -> Result<(PathBuf, BackupManifest), OpsError> {
    plain_component(label)?;
    plain_component(date)?;
    let final_dir = backup_root.join(format!("{date}-{label}"));
    if final_dir.exists() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("{} already exists", final_dir.display()),
        )
        .into());
    }
    let scratch =
        Scratch::create(backup_root, "dump").step(|| "creating temporary directory".into())?;
    let manifest = dump_into(be, scratch.path(), label, date)?;
    std::fs::rename(scratch.path(), &final_dir).step(|| "renaming backup directory".into())?;
    Ok((final_dir, manifest))
}

fn dump_into(
    be: &mut dyn FelBackend,
    dir: &Path,
    label: &str,
    date: &str,
) -> Result<BackupManifest, OpsError> {
    let info = identify(be)?;
    let mut hashes = Vec::new();
    for i in 1..=REQUIRED_READS {
        let path = dir.join(if i == 1 {
            IMAGE_NAME.to_string()
        } else {
            format!("read{i}.bin")
        });
        let what = || format!("read {i} of {REQUIRED_READS}");
        be.read(0, info.flash_size, &path).step(what)?;
        let found = std::fs::metadata(&path).step(what)?.len();
        if found != info.flash_size {
            return Err(OpsError::SizeMismatch {
                expected: info.flash_size,
                found,
            });
        }
        hashes.push(sha256_file(&path).step(|| format!("hashing read {i}"))?);
    }
    if hashes.iter().any(|h| *h != hashes[0]) {
        return Err(OpsError::ReadsDiffer);
    }
    for i in 2..=REQUIRED_READS {
        std::fs::remove_file(dir.join(format!("read{i}.bin")))
            .step(|| "removing temporary read".into())?;
    }
    let manifest = BackupManifest {
        tool_version: env!("CARGO_PKG_VERSION").to_string(),
        label: label.to_string(),
        created: date.to_string(),
        chip_id: info.chip_id,
        chip_name: info.chip_name,
        unique_id: info.unique_id,
        flash_size: info.flash_size,
        image: IMAGE_NAME.to_string(),
        sha256: hashes.swap_remove(0),
        reads: REQUIRED_READS,
    };
    manifest
        .write(dir)
        .map_err(manifest_error)
        .step(|| "writing manifest".into())?;
    Ok(manifest)
}

/// Check that `dir` holds an intact backup confirmed by at least three reads.
pub fn verify_backup(dir: &Path) -> Result<BackupManifest, OpsError> {
    let manifest = BackupManifest::load(dir).map_err(manifest_error)?;
    if manifest.reads < REQUIRED_READS {
        return Err(OpsError::BackupCorrupt);
    }
    manifest.verify(dir).map_err(manifest_error)?;
    Ok(manifest)
}

/// The bytes of `image` between `offset` and `offset + size`, if they lie inside it.
fn region(image: &[u8], offset: u64, size: u64) -> Option<&[u8]> {
    let start = usize::try_from(offset).ok()?;
    let end = usize::try_from(offset.checked_add(size)?).ok()?;
    image.get(start..end)
}

fn region_mut(image: &mut [u8], offset: u64, size: u64) -> Option<&mut [u8]> {
    let start = usize::try_from(offset).ok()?;
    let end = usize::try_from(offset.checked_add(size)?).ok()?;
    image.get_mut(start..end)
}

/// The writes for `partitions` (in flash order): each widened to whole [`WRITE_ALIGN`]
/// blocks and clamped to the flash; overlapping or touching ones merged.
pub fn write_spans(partitions: &[PartitionChange], flash_size: u64) -> Vec<Span> {
    let mut spans: Vec<Span> = Vec::new();
    for p in partitions {
        let start = p.offset / WRITE_ALIGN * WRITE_ALIGN;
        let end = p
            .offset
            .saturating_add(p.size)
            .div_ceil(WRITE_ALIGN)
            .saturating_mul(WRITE_ALIGN)
            .min(flash_size);
        if end <= start {
            continue;
        }
        match spans.last_mut() {
            Some(last) if start <= last.offset + last.size => {
                last.size = end.max(last.offset + last.size) - last.offset;
                last.partitions.push(p.name.clone());
            }
            _ => spans.push(Span {
                offset: start,
                size: end - start,
                partitions: vec![p.name.clone()],
            }),
        }
    }
    spans
}

/// Plan a flash of `new` onto a key that holds `device`, whose verified backup is `backup`.
///
/// A partition is written when the new image differs from the key there. One whose new
/// content equals the backup's while the key's differs from the backup is "drifted" and
/// handled by `drift`. Bytes outside every partition must be the same in `new` and on the
/// key.
pub fn plan_flash(
    backup: &[u8],
    device: &[u8],
    new: &[u8],
    layout: &FlashLayout,
    drift: DriftPolicy,
) -> Result<FlashPlan, OpsError> {
    for other in [device, new] {
        if other.len() != backup.len() {
            return Err(OpsError::SizeMismatch {
                expected: backup.len() as u64,
                found: other.len() as u64,
            });
        }
    }
    for (i, p) in layout.partitions.iter().enumerate() {
        if layout.partitions[..i].iter().any(|q| q.name == p.name) {
            return Err(LayoutError::BadPartitionString(format!(
                "duplicate partition name `{}`",
                p.name
            ))
            .into());
        }
    }
    let first_diff =
        |from: usize, to: usize| (from..to.min(new.len())).find(|&i| new[i] != device[i]);
    let mut partitions = Vec::new();
    let mut drifted = Vec::new();
    let mut cursor = 0usize;
    for p in &layout.partitions {
        let (Some(b), Some(d), Some(n)) = (
            region(backup, p.offset, p.size),
            region(device, p.offset, p.size),
            region(new, p.offset, p.size),
        ) else {
            return Err(LayoutError::Overflow(p.name.clone()).into());
        };
        let start = usize::try_from(p.offset).unwrap_or(usize::MAX);
        if let Some(i) = first_diff(cursor, start) {
            return Err(OpsError::OutsidePartitions { offset: i as u64 });
        }
        if n != d {
            let change = PartitionChange {
                name: p.name.clone(),
                offset: p.offset,
                size: p.size,
            };
            if n == b {
                drifted.push(change.clone());
                if drift == DriftPolicy::Revert {
                    partitions.push(change);
                }
            } else {
                partitions.push(change);
            }
        }
        cursor = cursor.max(start.saturating_add(n.len()));
    }
    if let Some(i) = first_diff(cursor, new.len()) {
        return Err(OpsError::OutsidePartitions { offset: i as u64 });
    }
    if drift == DriftPolicy::Refuse && !drifted.is_empty() {
        return Err(OpsError::Drifted {
            names: drifted.into_iter().map(|c| c.name).collect(),
        });
    }
    let spans = write_spans(&partitions, new.len() as u64);
    Ok(FlashPlan {
        partitions,
        drifted,
        drift,
        spans,
    })
}

/// Verify the backup, then require that the connected chip is the one it came from.
fn check_device(
    be: &mut dyn FelBackend,
    backup_dir: &Path,
) -> Result<(BackupManifest, FelInfo), OpsError> {
    let manifest = verify_backup(backup_dir)?;
    let info = identify(be)?;
    if degenerate(&manifest.unique_id) {
        return Err(OpsError::DegenerateUniqueId);
    }
    if info.unique_id != manifest.unique_id {
        return Err(OpsError::UniqueIdMismatch {
            expected: manifest.unique_id,
            found: info.unique_id,
        });
    }
    if info.flash_size != manifest.flash_size {
        return Err(OpsError::SizeMismatch {
            expected: manifest.flash_size,
            found: info.flash_size,
        });
    }
    Ok((manifest, info))
}

/// Length of the bootloader area: the bytes before the first partition.
fn bootloader_len(layout: &FlashLayout) -> u64 {
    layout
        .partitions
        .iter()
        .map(|p| p.offset)
        .min()
        .unwrap_or(0)
}

/// One full read of the key into `dir`.
fn read_flash(be: &mut dyn FelBackend, dir: &Path, size: u64) -> Result<Vec<u8>, OpsError> {
    let path = dir.join("device.bin");
    be.read(0, size, &path).step(|| "reading the key".into())?;
    let bytes = std::fs::read(&path).step(|| "reading the key".into())?;
    if bytes.len() as u64 != size {
        return Err(OpsError::SizeMismatch {
            expected: size,
            found: bytes.len() as u64,
        });
    }
    Ok(bytes)
}

/// Writes one span of `target` and reads it back whole. `started` turns true just before
/// the write is attempted.
fn write_span(
    be: &mut dyn FelBackend,
    dir: &Path,
    index: usize,
    span: &Span,
    target: &[u8],
    started: &mut bool,
) -> Result<(), OpsError> {
    let what = span.partitions.join(", ");
    let bytes = region(target, span.offset, span.size)
        .ok_or_else(|| LayoutError::Overflow(what.clone()))?;
    let src = dir.join(format!("write{index}.bin"));
    let back = dir.join(format!("back{index}.bin"));
    std::fs::write(&src, bytes).step(|| format!("preparing the write of {what}"))?;
    *started = true;
    be.write(span.offset, &src)
        .step(|| format!("writing {what}"))?;
    be.read(span.offset, span.size, &back)
        .step(|| format!("reading back {what}"))?;
    let read_back = std::fs::read(&back).step(|| format!("reading back {what}"))?;
    if read_back != bytes {
        return Err(OpsError::ReadBackMismatch { name: what });
    }
    Ok(())
}

/// Write the partitions of `new_image` that differ from what is on the key, reading each
/// write back.
///
/// The key is read in full first: the plan is made against it ([`plan_flash`]) and its
/// bootloader must match the backup's. `confirm` sees the plan before the first write and
/// decides whether to go on (a dry run answers `false`); it is not called when there is
/// nothing to write. Returns the plan either way.
pub fn flash(
    be: &mut dyn FelBackend,
    backup_dir: &Path,
    new_image: &Path,
    drift: DriftPolicy,
    confirm: &mut dyn FnMut(&FlashPlan) -> bool,
) -> Result<FlashPlan, OpsError> {
    let (manifest, info) = check_device(be, backup_dir)?;
    let backup = std::fs::read(backup_dir.join(&manifest.image))?;
    let new = std::fs::read(new_image)?;
    if new.len() as u64 != info.flash_size {
        return Err(OpsError::SizeMismatch {
            expected: info.flash_size,
            found: new.len() as u64,
        });
    }
    let layout = FlashLayout::discover(&backup)?;
    let scratch = Scratch::beside(backup_dir, "flash")?;
    let device = read_flash(be, scratch.path(), info.flash_size)?;
    let boot = usize::try_from(bootloader_len(&layout))
        .unwrap_or(usize::MAX)
        .min(backup.len());
    if backup[..boot] != device[..boot] {
        return Err(OpsError::BootloaderMismatch);
    }
    let plan = plan_flash(&backup, &device, &new, &layout, drift)?;
    if plan.spans.is_empty() || !confirm(&plan) {
        return Ok(plan);
    }
    // What the key must hold afterwards: the new image in the written partitions, the
    // key's own bytes everywhere else.
    let mut target = device;
    for p in &plan.partitions {
        let (Some(dst), Some(src)) = (
            region_mut(&mut target, p.offset, p.size),
            region(&new, p.offset, p.size),
        ) else {
            return Err(LayoutError::Overflow(p.name.clone()).into());
        };
        dst.copy_from_slice(src);
    }
    let mut started = false;
    for (i, span) in plan.spans.iter().enumerate() {
        if let Err(e) = write_span(be, scratch.path(), i, span, &target, &mut started) {
            return Err(if started {
                partly_written(e, backup_dir)
            } else {
                e
            });
        }
    }
    Ok(plan)
}

/// Write the whole backup image back to the device and verify it by hash.
///
/// Every check happens before the first write. A bootloader that differs from the backup's
/// is only reported ([`RestoreReport`]): restore is the way back.
pub fn restore(be: &mut dyn FelBackend, backup_dir: &Path) -> Result<RestoreReport, OpsError> {
    let (manifest, info) = check_device(be, backup_dir)?;
    let image = backup_dir.join(&manifest.image);
    let scratch = Scratch::beside(backup_dir, "restore")?;
    let backup = std::fs::read(&image)?;
    let boot = FlashLayout::discover(&backup)
        .map(|layout| bootloader_len(&layout))
        .unwrap_or(0)
        .min(backup.len() as u64);
    let mut bootloader_differs = false;
    if boot > 0 {
        let path = scratch.path().join("bootloader.bin");
        be.read(0, boot, &path)
            .step(|| "reading the key's bootloader".into())?;
        let found = std::fs::read(&path).step(|| "reading the key's bootloader".into())?;
        bootloader_differs = region(&backup, 0, boot) != Some(found.as_slice());
    }
    let mut write_and_check = || {
        be.write(0, &image)
            .step(|| "writing the flash image".into())?;
        let back = scratch.path().join("back.bin");
        be.read(0, info.flash_size, &back)
            .step(|| "reading back the flash".into())?;
        let hash = sha256_file(&back).step(|| "hashing the read-back".into())?;
        if !hash.eq_ignore_ascii_case(&manifest.sha256) {
            return Err(OpsError::ReadBackMismatch {
                name: "flash".into(),
            });
        }
        Ok(())
    };
    write_and_check().map_err(|e| partly_written(e, backup_dir))?;
    Ok(RestoreReport { bootloader_differs })
}
