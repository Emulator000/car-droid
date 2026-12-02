//! Saving a session: the H.264 stream and a message log (into the git-ignored `captures/`).

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::time::Instant;

/// An open capture.
#[derive(Debug)]
pub struct Capture {
    video: BufWriter<File>,
    log: BufWriter<File>,
    started: Instant,
}

impl Capture {
    /// Creates `dir` with `video.h264` and `messages.log`.
    ///
    /// # Errors
    /// I/O errors.
    pub fn create(dir: &Path) -> std::io::Result<Capture> {
        std::fs::create_dir_all(dir)?;
        Ok(Capture {
            video: BufWriter::new(File::create(dir.join("video.h264"))?),
            log: BufWriter::new(File::create(dir.join("messages.log"))?),
            started: Instant::now(),
        })
    }

    /// Appends Annex B video (access unit or codec configuration).
    pub fn video(&mut self, data: &[u8]) {
        if let Err(e) = self.video.write_all(data) {
            tracing::warn!(error = %e, "capture write failed");
        }
    }

    /// Logs one message: `<` from the phone, `>` from the head unit, with its number last (the
    /// name alone does not tell apart the messages of a status channel).
    pub fn message(&mut self, outgoing: bool, channel: u8, id: u16, name: &str, len: usize) {
        let t = self.started.elapsed().as_secs_f64();
        let dir = if outgoing { '>' } else { '<' };
        if let Err(e) = writeln!(
            self.log,
            "{t:10.3} {dir} ch {channel} {name} {len} id=0x{id:04x}"
        ) {
            tracing::warn!(error = %e, "capture write failed");
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.video.flush();
        let _ = self.log.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_writes_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session");
        let mut c = Capture::create(&path).unwrap();
        c.video(&[0, 0, 0, 1, 0x67]);
        c.video(&[0, 0, 0, 1, 0x65, 0xAA]);
        c.message(false, 0, 0x0005, "SERVICE_DISCOVERY_REQUEST", 12);
        c.message(true, 2, 0x8004, "MEDIA_ACK", 4);
        drop(c);
        assert_eq!(
            std::fs::read(path.join("video.h264")).unwrap(),
            [0, 0, 0, 1, 0x67, 0, 0, 0, 1, 0x65, 0xAA]
        );
        let log = std::fs::read_to_string(path.join("messages.log")).unwrap();
        let lines: Vec<&str> = log.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(
            lines[0].contains("< ch 0 SERVICE_DISCOVERY_REQUEST 12"),
            "{}",
            lines[0]
        );
        assert!(lines[1].contains("> ch 2 MEDIA_ACK 4"), "{}", lines[1]);
        // The number too: messages the emulator has no name for are told apart by it.
        assert!(lines[0].ends_with(" id=0x0005"), "{}", lines[0]);
        assert!(lines[1].ends_with(" id=0x8004"), "{}", lines[1]);
    }
}
