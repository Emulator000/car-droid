// SPDX-License-Identifier: GPL-3.0-or-later
//! The key's log for the companion's debug page: what the key kept (its black box) and the lines
//! it logs now, sent over the side channel only while the companion asks
//! ([`crate::side::ControlCode::KeyLogOn`]). Nobody asking costs nothing: the log layer checks
//! [`KeyLog::listened`] before it formats a line.

use std::fmt;
use std::sync::Arc;

use tokio::sync::broadcast;

/// The most text in one [`crate::side::SideMsg::KeyLog`].
pub const KEY_LOG_CHUNK: usize = 16 * 1024;

/// Lines waiting for a slow companion; older ones are skipped (and said so).
const LIVE_LINES: usize = 1024;

/// The key's log: its kept lines on request and its lines as they come.
#[derive(Clone)]
pub struct KeyLog {
    kept: Arc<dyn Fn() -> String + Send + Sync>,
    live: broadcast::Sender<String>,
}

impl fmt::Debug for KeyLog {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyLog")
            .field("listeners", &self.live.receiver_count())
            .finish()
    }
}

impl KeyLog {
    /// `kept` gives what the key kept so far (its black box), read when a companion asks.
    pub fn new(kept: impl Fn() -> String + Send + Sync + 'static) -> KeyLog {
        let (live, _) = broadcast::channel(LIVE_LINES);
        KeyLog {
            kept: Arc::new(kept),
            live,
        }
    }

    /// A companion listens: lines are worth formatting.
    pub fn listened(&self) -> bool {
        self.live.receiver_count() > 0
    }

    /// A line of the log, without its newline; dropped when nobody listens.
    pub fn line(&self, line: String) {
        let _ = self.live.send(line);
    }

    pub(crate) fn kept(&self) -> String {
        (self.kept)()
    }

    /// The lines from now on (the driver, for a companion that asks).
    pub fn subscribe(&self) -> broadcast::Receiver<String> {
        self.live.subscribe()
    }
}

/// `text` in pieces of at most [`KEY_LOG_CHUNK`] bytes, cut after a newline where one is near.
pub fn chunks(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        if rest.len() <= KEY_LOG_CHUNK {
            out.push(rest.to_owned());
            break;
        }
        let mut end = KEY_LOG_CHUNK;
        while !rest.is_char_boundary(end) {
            end -= 1;
        }
        if let Some(nl) = rest[..end].rfind('\n') {
            end = nl + 1;
        }
        out.push(rest[..end].to_owned());
        rest = &rest[end..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_log_goes_in_pieces_cut_at_line_ends() {
        let line = format!("{}\n", "x".repeat(99));
        let text = line.repeat(400); // 40 000 bytes
        let pieces = chunks(&text);
        assert!(pieces.len() >= 3);
        assert!(
            pieces
                .iter()
                .all(|p| p.len() <= KEY_LOG_CHUNK && p.ends_with('\n'))
        );
        assert_eq!(pieces.concat(), text);
        assert!(chunks("").is_empty());
        assert_eq!(chunks("short\n"), vec!["short\n".to_owned()]);
    }

    #[test]
    fn a_line_with_no_end_in_sight_is_still_cut() {
        let text = "é".repeat(KEY_LOG_CHUNK); // two bytes each: no newline, a char boundary
        let pieces = chunks(&text);
        assert!(pieces.iter().all(|p| p.len() <= KEY_LOG_CHUNK));
        assert_eq!(pieces.concat(), text);
    }
}
