// SPDX-License-Identifier: GPL-3.0-or-later
//! The car's USB link at a car's speed.
//!
//! A PC drains a key at high speed (480 Mbit/s) on a short cable; a car radio's port behind its
//! own cable to the dashboard may run at full speed (12 Mbit/s, about 8 usable) and drain less
//! than the key sends. [`Throttled`] reads the key no faster than a set rate, so the emulator
//! can show what a key does on such a car. Writes to the key are left alone: the car sends
//! little.

use std::future::Future;
use std::io;
use std::pin::Pin;
use std::task::{Context, Poll, ready};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::time::{Instant, Sleep};

/// The most read in one go: the next read waits as long as these bytes take at the rate.
const CHUNK: usize = 4096;

/// A stream whose reads come no faster than a rate.
pub struct Throttled<T> {
    inner: T,
    /// Bytes per second; `None` reads as fast as the stream gives.
    rate: Option<f64>,
    /// No read before this moment.
    ready_at: Option<Instant>,
    sleep: Pin<Box<Sleep>>,
}

impl<T> Throttled<T> {
    /// `inner` read at no more than `kbps` kilobits per second (`None`: unlimited).
    pub fn new(inner: T, kbps: Option<u32>) -> Throttled<T> {
        Throttled {
            inner,
            rate: kbps.map(|k| f64::from(k) * 1000.0 / 8.0),
            ready_at: None,
            sleep: Box::pin(tokio::time::sleep(Duration::ZERO)),
        }
    }
}

impl<T: AsyncRead + Unpin> AsyncRead for Throttled<T> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let Some(rate) = this.rate else {
            return Pin::new(&mut this.inner).poll_read(cx, buf);
        };
        if let Some(at) = this.ready_at
            && Instant::now() < at
        {
            this.sleep.as_mut().reset(at);
            ready!(this.sleep.as_mut().poll(cx));
        }
        let max = buf.remaining().min(CHUNK);
        let mut part = ReadBuf::new(buf.initialize_unfilled_to(max));
        ready!(Pin::new(&mut this.inner).poll_read(cx, &mut part))?;
        let n = part.filled().len();
        buf.advance(n);
        let now = Instant::now();
        // Idle time earns no credit: the link's pace starts again from now.
        let from = this.ready_at.map_or(now, |at| at.max(now));
        this.ready_at = Some(from + Duration::from_secs_f64(n as f64 / rate));
        Poll::Ready(Ok(()))
    }
}

impl<T: AsyncWrite + Unpin> AsyncWrite for Throttled<T> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.get_mut().inner).poll_write(cx, buf)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }
}
