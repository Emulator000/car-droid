//! The accessory's bulk endpoints as one async byte stream.

use std::pin::Pin;
use std::task::{Context, Poll, ready};
use std::time::{Duration, Instant};

use nusb::descriptors::TransferType;
use nusb::io::{EndpointRead, EndpointWrite};
use nusb::transfer::{Bulk, In, Out};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

use crate::audit::TransferAudit;
use crate::candidate::is_accessory;
use crate::error::UsbError;

/// Bulk IN + OUT of an accessory-mode device. What the device sends is audited transfer by
/// transfer ([`TransferAudit`]): a device that does not send one whole Android Auto frame per
/// transfer is reported, and with [`AccessoryIo::strict`] dropped, as a strict head unit would.
pub struct AccessoryIo {
    read: EndpointRead<Bulk>,
    write: EndpointWrite<Bulk>,
    audit: TransferAudit,
    strict: bool,
    reported: u32,
    summary_at: Instant,
}

/// Problems reported one by one; after these, only the summaries.
const REPORTED: u32 = 20;
/// How often the audit's counts are logged.
const SUMMARY_EVERY: Duration = Duration::from_secs(10);

impl AccessoryIo {
    /// Drops the link at the first transfer that is not one whole frame, as a strict head
    /// unit does (the session ends as with a device that went away).
    #[must_use]
    pub fn strict(mut self, on: bool) -> Self {
        self.strict = on;
        self
    }

    /// The end of a transfer: checked, reported, and in strict mode an error.
    fn transfer_ended(&mut self) -> std::io::Result<()> {
        let problem = self.audit.end();
        if let Some(problem) = &problem
            && self.reported < REPORTED
        {
            self.reported += 1;
            tracing::warn!(
                transfer = self.audit.counts().transfers,
                "USB transfer from the device: {problem}"
            );
        }
        if self.summary_at.elapsed() >= SUMMARY_EVERY {
            self.summary_at = Instant::now();
            let c = self.audit.counts();
            tracing::info!(
                transfers = c.transfers,
                frames = c.frames,
                merged = c.merged,
                split = c.split,
                "USB transfers from the device (merged: several frames in one; split: a frame cut across two)"
            );
        }
        match problem {
            Some(p) if self.strict => Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("strict head unit: {p}"),
            )),
            _ => Ok(()),
        }
    }
}

impl Drop for AccessoryIo {
    fn drop(&mut self) {
        let c = self.audit.counts();
        tracing::info!(
            transfers = c.transfers,
            frames = c.frames,
            merged = c.merged,
            split = c.split,
            "USB transfers from the device, whole session"
        );
    }
}

impl std::fmt::Debug for AccessoryIo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AccessoryIo")
    }
}

/// Opens an accessory-mode device: claims interface 0 and its bulk endpoints.
/// Never resets the device (that breaks some wireless keys).
///
/// # Errors
/// [`UsbError`] when the device is not an accessory or has no bulk pair.
pub async fn open_accessory(info: &nusb::DeviceInfo) -> Result<AccessoryIo, UsbError> {
    if !is_accessory(info.vendor_id(), info.product_id()) {
        return Err(UsbError::NotAccessory);
    }
    let dev = info.open().await?;
    let (mut ep_in, mut ep_out) = (None, None);
    {
        let cfg = dev
            .active_configuration()
            .map_err(|e| UsbError::Transfer(format!("active configuration: {e}")))?;
        for intf in cfg.interfaces() {
            for alt in intf.alt_settings() {
                if alt.interface_number() != 0 {
                    continue;
                }
                for ep in alt.endpoints() {
                    if ep.transfer_type() == TransferType::Bulk {
                        if ep.address() & 0x80 != 0 {
                            ep_in.get_or_insert(ep.address());
                        } else {
                            ep_out.get_or_insert(ep.address());
                        }
                    }
                }
            }
        }
    }
    let (Some(ep_in), Some(ep_out)) = (ep_in, ep_out) else {
        return Err(UsbError::NoBulkEndpoints);
    };
    let intf = dev
        .claim_interface(0)
        .await
        .map_err(|e| UsbError::claim(e, "accessory mode"))?;
    let read = intf
        .endpoint::<Bulk, In>(ep_in)?
        .reader(16 * 1024)
        .with_num_transfers(4);
    let write = intf.endpoint::<Bulk, Out>(ep_out)?.writer(16 * 1024);
    tracing::info!(
        ep_in = format_args!("{ep_in:#04x}"),
        ep_out = format_args!("{ep_out:#04x}"),
        "accessory opened"
    );
    Ok(AccessoryIo {
        read,
        write,
        audit: TransferAudit::default(),
        strict: false,
        reported: 0,
        summary_at: Instant::now(),
    })
}

impl AsyncRead for AccessoryIo {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let this = Pin::into_inner(self);
        loop {
            // Read up to the end of the device's transfer (its short packet), to see where each
            // transfer ends.
            let before = buf.filled().len();
            {
                let mut transfer = this.read.until_short_packet();
                ready!(Pin::new(&mut transfer).poll_read(cx, buf))?;
            }
            let read = buf.filled().len() - before;
            if read > 0 {
                this.audit.bytes(&buf.filled()[before..]);
                return Poll::Ready(Ok(()));
            }
            let mut transfer = this.read.until_short_packet();
            if !transfer.is_end() {
                // Nothing read and no transfer's end: the stream ended.
                return Poll::Ready(Ok(()));
            }
            let _ = transfer.consume_end();
            this.transfer_ended()?;
        }
    }
}

impl AsyncWrite for AccessoryIo {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.write).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.write).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.write).poll_shutdown(cx)
    }
}
