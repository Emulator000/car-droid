//! A [`FelBackend`] that drives the external `xfel` program (MIT, <https://github.com/xboot/xfel>).

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::fel::{FelBackend, FelError, FelInfo};

/// Where [`XfelBackend::locate`] looks last, relative to the working directory.
const LOCAL_XFEL: &str = "local/tools/xfel/xfel";

/// Talks to a chip in FEL mode through the `xfel` command line tool.
#[derive(Debug, Clone)]
pub struct XfelBackend {
    bin: PathBuf,
}

impl XfelBackend {
    /// Use the `xfel` executable at `bin`.
    pub fn new(bin: PathBuf) -> Self {
        Self { bin }
    }

    /// Find `xfel` (`xfel.exe` on Windows): `$CARDROID_XFEL`, then beside this program (a
    /// release bundle), then `PATH`, then `local/tools/xfel/xfel`.
    pub fn locate() -> Option<PathBuf> {
        if let Some(p) = std::env::var_os("CARDROID_XFEL").filter(|p| !p.is_empty()) {
            return Some(PathBuf::from(p));
        }
        let name = format!("xfel{}", std::env::consts::EXE_SUFFIX);
        let beside = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|d| d.join(&name)))
            .filter(|p| p.is_file());
        if beside.is_some() {
            return beside;
        }
        if let Some(path) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path) {
                let candidate = dir.join(&name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
        let local = PathBuf::from(format!("{LOCAL_XFEL}{}", std::env::consts::EXE_SUFFIX));
        local.is_file().then_some(local)
    }

    fn run(&self, args: &[&std::ffi::OsStr]) -> Result<String, FelError> {
        let mut cmd = Command::new(&self.bin);
        // A window program (the flasher) starting a console program on Windows would flash a
        // console window at every scan: CREATE_NO_WINDOW.
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
        let out = cmd
            .args(args)
            .output()
            .map_err(|e| FelError::Tool(format!("cannot run {}: {e}", self.bin.display())))?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        check_output(&stdout, &stderr, out.status.success()).map_err(|e| match e {
            FelError::Tool(m) => FelError::Tool(format!("xfel {}: {m}", out.status)),
            other => other,
        })?;
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    fn run_str(&self, args: &[&str]) -> Result<String, FelError> {
        let os: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_ref()).collect();
        self.run(&os)
    }
}

impl FelBackend for XfelBackend {
    fn info(&mut self) -> Result<FelInfo, FelError> {
        let (chip_id, chip_name) = parse_version(&self.run_str(&["version"])?)?;
        let unique_id = parse_sid(&self.run_str(&["sid"])?)?;
        let flash_size = parse_spinor(&self.run_str(&["spinor"])?)?;
        Ok(FelInfo {
            chip_id,
            chip_name,
            unique_id,
            flash_size,
        })
    }

    fn read(&mut self, offset: u64, len: u64, out: &Path) -> Result<(), FelError> {
        match std::fs::remove_file(out) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
        let (offset_s, len_s) = (offset.to_string(), len.to_string());
        self.run(&[
            "spinor".as_ref(),
            "read".as_ref(),
            offset_s.as_ref(),
            len_s.as_ref(),
            out.as_os_str(),
        ])?;
        match std::fs::metadata(out) {
            Ok(m) if m.len() == len => Ok(()),
            Ok(m) => Err(FelError::Tool(format!(
                "xfel produced a short output file ({} of {len} bytes)",
                m.len()
            ))),
            Err(_) => Err(FelError::Tool("xfel produced no output file".into())),
        }
    }

    fn write(&mut self, offset: u64, src: &Path) -> Result<(), FelError> {
        let offset = offset.to_string();
        self.run(&[
            "spinor".as_ref(),
            "write".as_ref(),
            offset.as_ref(),
            src.as_os_str(),
        ])
        .map(|_| ())
    }

    fn reset(&mut self) -> Result<(), FelError> {
        self.run_str(&["reset"]).map(|_| ())
    }
}

/// Classify what xfel printed. xfel exits 0 even when a spinor command fails, so any line
/// starting with `Can't` or `ERROR` (stdout or stderr) is a failure, as is a non-zero exit.
pub fn check_output(stdout: &str, stderr: &str, status_ok: bool) -> Result<(), FelError> {
    let bad = stdout
        .lines()
        .chain(stderr.lines())
        .map(str::trim)
        .find(|l| l.starts_with("Can't") || l.starts_with("ERROR"));
    if let Some(line) = bad {
        return Err(FelError::Tool(line.to_string()));
    }
    if !status_ok {
        let msg = if stderr.trim().is_empty() {
            stdout
        } else {
            stderr
        };
        return Err(FelError::Tool(msg.trim().to_string()));
    }
    Ok(())
}

fn parse_err(what: &str, out: &str) -> FelError {
    let shown: String = out.trim().chars().take(120).collect();
    FelError::Parse(format!("no {what} in xfel output: {shown:?}"))
}

/// `AWUSBFEX ID=0x00188600(V851/V853) dflag=0x44 ...` becomes `(0x00188600, "V851/V853")`.
pub fn parse_version(out: &str) -> Result<(u32, String), FelError> {
    let err = || parse_err("chip id", out);
    let rest = out.split_once("ID=0x").ok_or_else(err)?.1;
    let (hex, rest) = rest.split_once('(').ok_or_else(err)?;
    let id = u32::from_str_radix(hex, 16).map_err(|_| err())?;
    let name = rest.split_once(')').ok_or_else(err)?.0.trim();
    if name.is_empty() {
        return Err(err());
    }
    Ok((id, name.to_string()))
}

/// The 32 hex digits `xfel sid` prints, lowercased.
pub fn parse_sid(out: &str) -> Result<String, FelError> {
    out.split_whitespace()
        .find(|t| t.len() == 32 && t.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase)
        .ok_or_else(|| parse_err("32-digit sid", out))
}

/// `Found spi nor flash 'SFDP' with 16777216 bytes` becomes `16777216`.
pub fn parse_spinor(out: &str) -> Result<u64, FelError> {
    out.lines()
        .filter(|l| l.contains("Found spi nor flash"))
        .find_map(|l| {
            let rest = l.rsplit_once(" with ")?.1;
            rest.strip_suffix(" bytes")?.trim().parse::<u64>().ok()
        })
        .filter(|n| *n > 0)
        .ok_or_else(|| parse_err("spi nor flash size", out))
}
