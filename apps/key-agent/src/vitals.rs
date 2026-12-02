// SPDX-License-Identifier: GPL-3.0-or-later
//! The key's vital signs for the black box: its load, the memory left, its temperature and its
//! Wi-Fi traffic. A key that stops right after the mirror starts leaves nothing else in the box
//! after that moment; a line a second from then on shows when it stopped and in which state.
//!
//! Files are read by opening them (never asked about by name: see AGENTS.md); a value the key
//! does not offer is left out of the line.

use std::fmt::Write as _;
use std::fs;
use std::time::Instant;

/// The 1-minute load average from `/proc/loadavg`.
pub fn parse_load(loadavg: &str) -> Option<f32> {
    loadavg.split_whitespace().next()?.parse().ok()
}

/// `MemAvailable` in kB from `/proc/meminfo`.
pub fn parse_mem_available_kb(meminfo: &str) -> Option<u64> {
    meminfo
        .lines()
        .find_map(|l| l.strip_prefix("MemAvailable:"))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

/// A thermal zone's `temp` (millidegrees) in degrees.
pub fn parse_temp_c(temp: &str) -> Option<f32> {
    temp.trim().parse::<i64>().ok().map(|m| m as f32 / 1000.0)
}

/// Bytes received and sent by the Wi-Fi interfaces (`wlan*`, `p2p*`) from `/proc/net/dev`.
pub fn parse_wifi_bytes(net_dev: &str) -> Option<(u64, u64)> {
    let mut total: Option<(u64, u64)> = None;
    for line in net_dev.lines() {
        let Some((name, counters)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim();
        if !(name.starts_with("wlan") || name.starts_with("p2p")) {
            continue;
        }
        let fields: Vec<u64> = counters
            .split_whitespace()
            .filter_map(|f| f.parse().ok())
            .collect();
        // Receive: bytes packets errs drop fifo frame compressed multicast; then transmit.
        if let (Some(rx), Some(tx)) = (fields.first(), fields.get(8)) {
            let (r, t) = total.unwrap_or((0, 0));
            total = Some((r + rx, t + tx));
        }
    }
    total
}

/// Reads the vital signs and gives one line, with the Wi-Fi traffic since the last line.
#[derive(Debug, Default)]
pub struct Vitals {
    last_wifi: Option<((u64, u64), Instant)>,
}

impl Vitals {
    pub fn line(&mut self) -> String {
        let read = |path: &str| fs::read_to_string(path).ok();
        self.line_from(
            read("/proc/loadavg").as_deref(),
            read("/proc/meminfo").as_deref(),
            read("/sys/class/thermal/thermal_zone0/temp").as_deref(),
            read("/proc/net/dev").as_deref(),
            Instant::now(),
        )
    }

    /// [`Vitals::line`] from the files' contents (`None`: not readable).
    pub fn line_from(
        &mut self,
        loadavg: Option<&str>,
        meminfo: Option<&str>,
        temp: Option<&str>,
        net_dev: Option<&str>,
        now: Instant,
    ) -> String {
        let mut line = String::from("vitals:");
        if let Some(load) = loadavg.and_then(parse_load) {
            let _ = write!(line, " load={load:.2}");
        }
        if let Some(kb) = meminfo.and_then(parse_mem_available_kb) {
            let _ = write!(line, " mem_free_kb={kb}");
        }
        if let Some(c) = temp.and_then(parse_temp_c) {
            let _ = write!(line, " temp_c={c:.1}");
        }
        if let Some(bytes) = net_dev.and_then(parse_wifi_bytes) {
            if let Some(((rx0, tx0), then)) = self.last_wifi {
                let s = now.duration_since(then).as_secs_f64().max(0.001);
                let rate = |a: u64, b: u64| (a.saturating_sub(b) as f64 / 1024.0 / s).round();
                let _ = write!(
                    line,
                    " wifi_in_kb_s={} wifi_out_kb_s={}",
                    rate(bytes.0, rx0),
                    rate(bytes.1, tx0)
                );
            }
            self.last_wifi = Some((bytes, now));
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const NET_DEV: &str = "Inter-|   Receive                                                |  Transmit
 face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed
    lo:    1000      10    0    0    0     0          0         0     1000      10    0    0    0     0       0          0
 wlan0: 2048000    3000    0    0    0     0          0         0   512000    2000    0    0    0     0       0          0
p2p-wlan0-0: 1024000    1000    0    0    0     0          0         0   102400    500    0    0    0     0       0          0
";

    #[test]
    fn the_files_of_a_key_read_as_expected() {
        assert_eq!(parse_load("0.52 0.40 0.31 1/123 4567\n"), Some(0.52));
        assert_eq!(
            parse_mem_available_kb(
                "MemTotal:  60000 kB\nMemFree:  9000 kB\nMemAvailable:   21456 kB\n"
            ),
            Some(21456)
        );
        assert_eq!(parse_temp_c("48250\n"), Some(48.25));
        // Both Wi-Fi interfaces (the phone's link may be either), the loopback left out.
        assert_eq!(parse_wifi_bytes(NET_DEV), Some((3_072_000, 614_400)));
        assert_eq!(parse_load(""), None);
        assert_eq!(parse_mem_available_kb("MemTotal: 1 kB\n"), None);
        assert_eq!(parse_wifi_bytes("lo: 1 2 3 4 5 6 7 8 9 10\n"), None);
    }

    #[test]
    fn a_line_has_what_the_key_offers_and_the_wifi_rate_from_the_second_on() {
        let mut v = Vitals::default();
        let t0 = Instant::now();
        let first = v.line_from(
            Some("0.52 0.40 0.31 1/123 4567"),
            Some("MemAvailable:   21456 kB\n"),
            None,
            Some(NET_DEV),
            t0,
        );
        assert_eq!(first, "vitals: load=0.52 mem_free_kb=21456");
        let later = NET_DEV.replace("2048000", "3072000");
        let second = v.line_from(
            None,
            None,
            Some("50000"),
            Some(&later),
            t0 + Duration::from_secs(2),
        );
        assert_eq!(
            second,
            "vitals: temp_c=50.0 wifi_in_kb_s=500 wifi_out_kb_s=0"
        );
    }
}
