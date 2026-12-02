//! Watches for the selected USB phone and hands its accessory stream to the agent.
//!
//! The selector is the consent: only the device it names is ever switched to accessory mode.
//! The sequence is the emulator's: probe, switch, wait for the accessory to appear, settle,
//! open. The device is never reset.

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use cardroid_keyagent::BoxIo;
use cardroid_usb::aoa::{AoaIdentity, probe_aoa, switch_to_accessory, wait_for_accessory};
use cardroid_usb::candidate::{DeviceSummary, is_accessory};
use cardroid_usb::selector::DeviceSelector;
use cardroid_usb::transport::open_accessory;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::{mpsc, oneshot};

/// How often the bus is looked at while the phone is absent.
const POLL: Duration = Duration::from_secs(1);
/// Let a freshly switched accessory settle before opening it.
const SETTLE: Duration = Duration::from_millis(300);
/// How long the accessory may take to show up after the switch.
const SWITCH_TIMEOUT: Duration = Duration::from_secs(5);

/// A stream that tells when it is dropped.
struct Guarded<T> {
    inner: T,
    _gone: oneshot::Sender<()>,
}

impl<T: AsyncRead + Unpin> AsyncRead for Guarded<T> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl<T: AsyncWrite + Unpin> AsyncWrite for Guarded<T> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

/// Longest wait between attempts on a device that keeps failing.
const MAX_BACKOFF: Duration = Duration::from_secs(30);

/// The wait after a failed attempt: 1 s the first time, then doubled, capped at 30 s.
pub fn next_delay(previous: Option<Duration>) -> Duration {
    match previous {
        None => Duration::from_secs(1),
        Some(d) => (d * 2).min(MAX_BACKOFF),
    }
}

/// What the watcher knows about one USB path.
#[derive(Debug, Default, Clone)]
struct PathState {
    /// The last wait imposed after a failure.
    delay: Option<Duration>,
    not_before: Option<Instant>,
    /// The device answered "no accessory mode": not probed again until it re-enumerates.
    unsupported: bool,
}

/// State shared by the watchers of every car connection, so what was learned about the
/// phone (where it is, which paths fail) outlives one session.
#[derive(Debug, Default)]
pub struct WatchState {
    /// Path of the selected phone: after the switch it enumerates as an accessory there.
    remembered: Option<String>,
    paths: HashMap<String, PathState>,
}

impl WatchState {
    /// Remembers where the selected phone is.
    pub fn remember(&mut self, path: &str) {
        self.remembered = Some(path.to_owned());
    }

    /// Where the selected phone was last seen.
    pub fn remembered(&self) -> Option<&str> {
        self.remembered.as_deref()
    }

    /// Forgets the failures of paths that are no longer on the bus: a device that comes back
    /// gets a fresh start.
    fn retain_present(&mut self, present: &[DeviceSummary]) {
        let paths: Vec<String> = present.iter().map(DeviceSummary::path).collect();
        self.paths.retain(|p, _| paths.contains(p));
    }

    /// True when an attempt on `path` is allowed at `now`.
    fn may_try(&self, path: &str, now: Instant) -> bool {
        self.paths
            .get(path)
            .is_none_or(|s| !s.unsupported && s.not_before.is_none_or(|t| now >= t))
    }

    fn failed(&mut self, path: &str, now: Instant, unsupported: bool) {
        let s = self.paths.entry(path.to_owned()).or_default();
        let delay = next_delay(s.delay);
        s.delay = Some(delay);
        s.not_before = Some(now + delay);
        s.unsupported |= unsupported;
    }

    fn succeeded(&mut self, path: &str) {
        self.paths.remove(path);
    }
}

/// What the selector finds on the bus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pick {
    /// This device.
    Device(DeviceSummary),
    /// Several devices match and none is the remembered one: switch nothing.
    Ambiguous(Vec<String>),
    /// Nothing matches.
    Nothing,
}

/// Chooses the device to use. The accessory at the remembered path wins (the selected phone
/// after its switch no longer matches a `vid:pid` selector); otherwise exactly one device
/// must match the selector.
pub fn pick(
    devices: &[DeviceSummary],
    selector: &DeviceSelector,
    remembered: Option<&str>,
) -> Pick {
    if let Some(r) = remembered
        && let Some(d) = devices
            .iter()
            .find(|d| is_accessory(d.vid, d.pid) && d.path() == r)
    {
        return Pick::Device(d.clone());
    }
    let mut matching = devices.iter().filter(|d| selector.matches(d));
    match (matching.next(), matching.next()) {
        (None, _) => Pick::Nothing,
        (Some(d), None) => Pick::Device(d.clone()),
        (Some(first), Some(second)) => {
            let mut paths = vec![first.path(), second.path()];
            paths.extend(matching.map(DeviceSummary::path));
            paths.sort();
            Pick::Ambiguous(paths)
        }
    }
}

/// Why a phone could not be opened.
enum OpenError {
    /// The device does not speak accessory mode.
    Unsupported,
    Failed(String),
}

/// Watches for the selected device and sends each opened accessory stream into `phones`;
/// after a stream is dropped it watches again. Returns when `phones` is closed.
pub async fn watch(
    selector: DeviceSelector,
    phones: mpsc::Sender<BoxIo>,
    state: Arc<Mutex<WatchState>>,
) {
    // Log once per change, not at every poll.
    let mut announced_waiting = false;
    let mut announced_ambiguous: Option<Vec<String>> = None;
    loop {
        if phones.is_closed() {
            return;
        }
        let devices = list().await;
        let (chosen, allowed) = {
            let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
            st.retain_present(&devices);
            let chosen = pick(&devices, &selector, st.remembered());
            let allowed = match &chosen {
                Pick::Device(d) => st.may_try(&d.path(), Instant::now()),
                _ => false,
            };
            (chosen, allowed)
        };
        match chosen {
            Pick::Nothing => {
                if !announced_waiting {
                    tracing::info!("waiting for the selected USB phone");
                    announced_waiting = true;
                }
                announced_ambiguous = None;
            }
            Pick::Ambiguous(paths) => {
                if announced_ambiguous.as_ref() != Some(&paths) {
                    tracing::warn!(
                        paths = %paths.join(", "),
                        "the selector matches several USB devices, so none is switched; \
                         name one with usb:<path>"
                    );
                    announced_ambiguous = Some(paths);
                }
                announced_waiting = false;
            }
            Pick::Device(device) => {
                announced_waiting = false;
                announced_ambiguous = None;
                if allowed {
                    let path = device.path();
                    state
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .remember(&path);
                    match open(&device).await {
                        Ok(io) => {
                            state
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .succeeded(&path);
                            let (gone_tx, gone_rx) = oneshot::channel();
                            let io: BoxIo = Box::new(Guarded {
                                inner: io,
                                _gone: gone_tx,
                            });
                            tracing::info!(device = %device.label(), "phone connected over USB");
                            if phones.send(io).await.is_err() {
                                return;
                            }
                            // Resolves with an error when the stream is dropped.
                            let _ = gone_rx.await;
                            tracing::info!(device = %device.label(), "phone stream ended");
                        }
                        Err(e) => {
                            let unsupported = matches!(e, OpenError::Unsupported);
                            let reason = match e {
                                OpenError::Unsupported => {
                                    "does not support accessory mode; not probed again until it is replugged".to_owned()
                                }
                                OpenError::Failed(r) => r,
                            };
                            tracing::warn!(device = %device.label(), %reason, "cannot open the phone");
                            state.lock().unwrap_or_else(|e| e.into_inner()).failed(
                                &path,
                                Instant::now(),
                                unsupported,
                            );
                        }
                    }
                }
            }
        }
        tokio::time::sleep(POLL).await;
    }
}

async fn list() -> Vec<DeviceSummary> {
    match nusb::list_devices().await {
        Ok(l) => l.map(|i| DeviceSummary::from_info(&i)).collect(),
        Err(_) => Vec::new(),
    }
}

async fn open(device: &DeviceSummary) -> Result<cardroid_usb::transport::AccessoryIo, OpenError> {
    let fail = |e: cardroid_usb::UsbError| OpenError::Failed(e.to_string());
    let info = nusb::list_devices()
        .await
        .map_err(|e| OpenError::Failed(e.to_string()))?
        .find(|i| DeviceSummary::from_info(i).path() == device.path())
        .ok_or_else(|| OpenError::Failed("device is gone".into()))?;
    let accessory = if is_accessory(info.vendor_id(), info.product_id()) {
        info
    } else {
        let version = probe_aoa(&info).await.map_err(fail)?;
        if version == 0 {
            return Err(OpenError::Unsupported);
        }
        tracing::info!(device = %device.label(), "switching the selected device to accessory mode");
        switch_to_accessory(&info, &AoaIdentity::default())
            .await
            .map_err(fail)?;
        let acc = wait_for_accessory(device, SWITCH_TIMEOUT)
            .await
            .map_err(fail)?;
        tokio::time::sleep(SETTLE).await;
        acc
    };
    open_accessory(&accessory).await.map_err(fail)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(bus: u8, ports: &[u8], vid: u16, pid: u16) -> DeviceSummary {
        DeviceSummary {
            bus,
            ports: ports.to_vec(),
            vid,
            pid,
            manufacturer: None,
            product: None,
            serial: None,
            interfaces: Vec::new(),
        }
    }

    fn vidpid() -> DeviceSelector {
        DeviceSelector::VidPid(0x04e8, 0x6860)
    }

    #[test]
    fn remembered_accessory_path_is_found_again() {
        let accessory = dev(3, &[5], 0x18d1, 0x2d00);
        let others = [dev(1, &[2], 0x1234, 0x5678), accessory.clone()];
        assert_eq!(pick(&others, &vidpid(), None), Pick::Nothing);
        assert_eq!(
            pick(&others, &vidpid(), Some("3-5")),
            Pick::Device(accessory)
        );
        // Another accessory on a different path is not the selected phone.
        assert_eq!(pick(&others, &vidpid(), Some("9-9")), Pick::Nothing);
    }

    #[test]
    fn selector_match_is_remembered() {
        let phone = dev(3, &[5], 0x04e8, 0x6860);
        let Pick::Device(found) = pick(std::slice::from_ref(&phone), &vidpid(), None) else {
            panic!("the phone matches");
        };
        let mut state = WatchState::default();
        state.remember(&found.path());
        assert_eq!(state.remembered(), Some("3-5"));
        // After the switch (and for the next car connection) it is an accessory.
        let after = [dev(3, &[5], 0x18d1, 0x2d01)];
        assert!(matches!(
            pick(&after, &vidpid(), state.remembered()),
            Pick::Device(_)
        ));
    }

    #[test]
    fn ambiguous_selector_picks_nothing() {
        let two = [dev(3, &[5], 0x04e8, 0x6860), dev(1, &[2], 0x04e8, 0x6860)];
        assert_eq!(
            pick(&two, &vidpid(), None),
            Pick::Ambiguous(vec!["1-2".into(), "3-5".into()])
        );
        // The remembered accessory settles it.
        let with_accessory = [two[0].clone(), dev(1, &[2], 0x18d1, 0x2d00)];
        assert!(matches!(
            pick(&with_accessory, &vidpid(), Some("1-2")),
            Pick::Device(_)
        ));
    }

    #[test]
    fn backoff_doubles_and_caps() {
        let mut d = next_delay(None);
        let mut seen = vec![d.as_secs()];
        for _ in 0..7 {
            d = next_delay(Some(d));
            seen.push(d.as_secs());
        }
        assert_eq!(seen, [1, 2, 4, 8, 16, 30, 30, 30]);
    }

    #[test]
    fn failures_back_off_and_reset_when_the_device_leaves() {
        let mut st = WatchState::default();
        let t0 = Instant::now();
        let phone = dev(3, &[5], 0x04e8, 0x6860);
        st.failed("3-5", t0, false);
        assert!(!st.may_try("3-5", t0));
        assert!(st.may_try("3-5", t0 + Duration::from_secs(1)));
        st.failed("3-5", t0, true);
        assert!(!st.may_try("3-5", t0 + Duration::from_secs(3600)));
        st.retain_present(std::slice::from_ref(&phone));
        assert!(!st.may_try("3-5", t0 + Duration::from_secs(3600)));
        st.retain_present(&[]);
        assert!(st.may_try("3-5", t0));
    }
}
