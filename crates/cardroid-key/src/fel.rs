//! Access to the flash of an Allwinner chip in FEL mode, behind a trait so the dump, flash and
//! restore logic can be tested without hardware.

use std::fs::OpenOptions;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// What the chip reports about itself and its flash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FelInfo {
    /// SoC id.
    pub chip_id: u32,
    /// Human-readable SoC name.
    pub chip_name: String,
    /// Chip unique id (hex).
    pub unique_id: String,
    /// Flash size in bytes.
    pub flash_size: u64,
}

/// Why a FEL operation failed.
#[derive(Debug, thiserror::Error)]
pub enum FelError {
    /// The underlying tool or device refused or failed.
    #[error("FEL tool failed: {0}")]
    Tool(String),
    /// The tool output could not be understood.
    #[error("cannot parse FEL tool output: {0}")]
    Parse(String),
    /// A local file could not be read or written.
    #[error("FEL IO error: {0}")]
    Io(#[from] io::Error),
}

/// A device reachable over FEL.
pub trait FelBackend {
    /// Identify the chip and the flash.
    fn info(&mut self) -> Result<FelInfo, FelError>;
    /// Read `len` bytes of flash starting at `offset` into the file `out`.
    fn read(&mut self, offset: u64, len: u64, out: &Path) -> Result<(), FelError>;
    /// Write the content of the file `src` to the flash starting at `offset`.
    ///
    /// Erase behaviour: SPI NOR flash is erased in whole sectors before it is written, and a
    /// backend may erase every sector the range touches while rewriting only the given bytes,
    /// leaving the rest of those sectors erased (all `0xFF`). `xfel spinor write` does exactly
    /// that: it rounds the range out to the flash's smallest erase size (4 KiB on most chips,
    /// 32, 64 or 256 KiB on others). Callers therefore write whole 64 KiB-aligned spans
    /// ([`crate::ops::WRITE_ALIGN`]) that carry every byte those sectors must keep.
    fn write(&mut self, offset: u64, src: &Path) -> Result<(), FelError>;
    /// Reset the chip.
    fn reset(&mut self) -> Result<(), FelError>;
}

/// A backend over a plain image file, for tests and dry runs.
#[derive(Debug)]
pub struct FileBackend {
    image: PathBuf,
    info: FelInfo,
    reads: usize,
    flaky_read: Option<usize>,
    fail_read: Option<usize>,
    corrupt_writes: bool,
    erase_size: Option<u64>,
    writes: Vec<(u64, u64)>,
    resets: usize,
}

impl FileBackend {
    /// Serve `image` as the flash of a chip described by `info`.
    pub fn new(image: PathBuf, info: FelInfo) -> Self {
        Self {
            image,
            info,
            reads: 0,
            flaky_read: None,
            fail_read: None,
            corrupt_writes: false,
            erase_size: None,
            writes: Vec::new(),
            resets: 0,
        }
    }

    /// Behave like real flash under `xfel`: before each write, erase (set to `0xFF`) every
    /// whole `n`-byte sector the written range touches. `0` turns it off.
    pub fn erase_size(mut self, n: u64) -> Self {
        self.erase_size = Some(n).filter(|n| *n > 0);
        self
    }

    /// Make the `n`-th read (1-based) return one flipped byte.
    pub fn flaky_read(mut self, n: usize) -> Self {
        self.flaky_read = Some(n);
        self
    }

    /// Make the `n`-th read (1-based) fail.
    pub fn fail_read(mut self, n: usize) -> Self {
        self.fail_read = Some(n);
        self
    }

    /// Make every write store one flipped byte.
    pub fn corrupt_writes(mut self, on: bool) -> Self {
        self.corrupt_writes = on;
        self
    }

    /// The `(offset, length)` of every write so far.
    pub fn writes(&self) -> &[(u64, u64)] {
        &self.writes
    }

    /// How many times the chip was reset.
    pub fn resets(&self) -> usize {
        self.resets
    }

    fn flash_len(&self) -> Result<u64, FelError> {
        Ok(std::fs::metadata(&self.image)?.len())
    }
}

impl FelBackend for FileBackend {
    fn info(&mut self) -> Result<FelInfo, FelError> {
        Ok(self.info.clone())
    }

    fn read(&mut self, offset: u64, len: u64, out: &Path) -> Result<(), FelError> {
        self.reads += 1;
        if self.fail_read == Some(self.reads) {
            return Err(FelError::Tool(format!("read {} failed", self.reads)));
        }
        let end = offset
            .checked_add(len)
            .filter(|e| *e <= self.flash_len().unwrap_or(0));
        if end.is_none() {
            return Err(FelError::Tool("read beyond the end of the flash".into()));
        }
        let size = usize::try_from(len).map_err(|_| FelError::Tool("read too large".into()))?;
        let mut buf = vec![0u8; size];
        let mut f = std::fs::File::open(&self.image)?;
        f.seek(SeekFrom::Start(offset))?;
        f.read_exact(&mut buf)?;
        if self.flaky_read == Some(self.reads)
            && let Some(b) = buf.first_mut()
        {
            *b ^= 0xFF;
        }
        std::fs::write(out, buf)?;
        Ok(())
    }

    fn write(&mut self, offset: u64, src: &Path) -> Result<(), FelError> {
        let mut data = std::fs::read(src)?;
        let len = data.len() as u64;
        let end = offset
            .checked_add(len)
            .filter(|e| *e <= self.flash_len().unwrap_or(0));
        if end.is_none() {
            return Err(FelError::Tool("write beyond the end of the flash".into()));
        }
        if self.corrupt_writes
            && let Some(b) = data.first_mut()
        {
            *b ^= 0xFF;
        }
        let mut f = OpenOptions::new().write(true).open(&self.image)?;
        if let Some(sector) = self.erase_size.filter(|_| len > 0) {
            let start = offset / sector * sector;
            let end = (offset + len)
                .div_ceil(sector)
                .saturating_mul(sector)
                .min(self.flash_len()?);
            let erased = usize::try_from(end - start)
                .map_err(|_| FelError::Tool("erase too large".into()))?;
            f.seek(SeekFrom::Start(start))?;
            f.write_all(&vec![0xFF; erased])?;
        }
        f.seek(SeekFrom::Start(offset))?;
        f.write_all(&data)?;
        self.writes.push((offset, len));
        Ok(())
    }

    fn reset(&mut self) -> Result<(), FelError> {
        self.resets += 1;
        Ok(())
    }
}
