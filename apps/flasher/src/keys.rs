// SPDX-License-Identifier: GPL-3.0-or-later
//! A key's own files, made once per chip and kept across reflashes: the pairing token (the
//! side channel's secret, 32 random bytes) and the head-unit certificate pair the agent shows the
//! vendor service. They live in `<root>/<chip unique id>/` on this computer, never in a payload
//! that is shipped, so no two keys share a secret (what `contrib/key/build.sh` keeps in
//! `local/key/<profile>/`).

use std::io::Write;
use std::path::{Path, PathBuf};

use crate::wizard::WizardError;

/// The files a recipe puts from the key's own folder.
pub const PER_KEY: [&str; 3] = ["pairing.token", "hu_cert.pem", "hu_key.pem"];

fn io(what: &Path, e: std::io::Error) -> WizardError {
    WizardError::Io(what.display().to_string(), e)
}

/// Writes `bytes` to a new file readable by this user only.
fn write_private(path: &Path, bytes: &[u8]) -> Result<(), WizardError> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path).map_err(|e| io(path, e))?;
    file.write_all(bytes).map_err(|e| io(path, e))
}

/// The folder of the key with chip `unique_id` under `root`, its files made when missing.
///
/// # Errors
/// [`WizardError::Io`] when the folder or a file cannot be written; [`WizardError::Vendor`] is
/// never returned. A unique id that is not plain hex is refused.
pub fn key_files(root: &Path, unique_id: &str) -> Result<PathBuf, WizardError> {
    if unique_id.is_empty() || !unique_id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(WizardError::Io(
            unique_id.into(),
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "not a chip id"),
        ));
    }
    let dir = root.join(unique_id);
    std::fs::create_dir_all(&dir).map_err(|e| io(&dir, e))?;
    let token = dir.join("pairing.token");
    if std::fs::File::open(&token).is_err() {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes)
            .map_err(|e| io(&token, std::io::Error::other(e.to_string())))?;
        write_private(&token, &bytes)?;
    }
    let (cert, key) = (dir.join("hu_cert.pem"), dir.join("hu_key.pem"));
    if std::fs::File::open(&cert).is_err() || std::fs::File::open(&key).is_err() {
        let _ = std::fs::remove_file(&cert);
        let _ = std::fs::remove_file(&key);
        let ck = rcgen::generate_simple_self_signed(vec!["cardroid-head-unit".to_owned()])
            .map_err(|e| io(&cert, std::io::Error::other(e.to_string())))?;
        write_private(&key, ck.signing_key.serialize_pem().as_bytes())?;
        write_private(&cert, ck.cert.pem().as_bytes())?;
    }
    Ok(dir)
}

/// A copy of `payload` in `stage` with the key's own files from `key_dir` beside it: what the
/// recipe reads from.
pub fn stage(payload: &Path, key_dir: &Path, stage: &Path) -> Result<(), WizardError> {
    let _ = std::fs::remove_dir_all(stage);
    copy_tree(payload, stage)?;
    for name in PER_KEY {
        let (from, to) = (key_dir.join(name), stage.join(name));
        let _ = std::fs::remove_file(&to);
        std::fs::copy(&from, &to).map_err(|e| io(&from, e))?;
    }
    Ok(())
}

fn copy_tree(from: &Path, to: &Path) -> Result<(), WizardError> {
    std::fs::create_dir_all(to).map_err(|e| io(to, e))?;
    for entry in std::fs::read_dir(from).map_err(|e| io(from, e))?.flatten() {
        let (src, dst) = (entry.path(), to.join(entry.file_name()));
        // Folders are read as folders (opening, never asking the file system by name).
        if std::fs::read_dir(&src).is_ok() {
            copy_tree(&src, &dst)?;
        } else {
            std::fs::copy(&src, &dst).map_err(|e| io(&src, e))?;
        }
    }
    Ok(())
}
