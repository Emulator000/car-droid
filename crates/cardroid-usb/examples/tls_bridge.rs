//! Diagnostic: put any TLS client (e.g. `openssl s_client`) in front of a device's
//! Android Auto handshake.
//!
//! Switches the device to accessory mode, does the version exchange, then listens on
//! 127.0.0.1:5555 and relays raw TLS bytes inside ENCAPSULATED_SSL messages, printing
//! everything the device sends.
//!
//! `cargo run -p cardroid-usb --example tls_bridge -- --device 3-5 [--delay-ms 2000]`
//! then: `openssl s_client -connect 127.0.0.1:5555 -tls1_2 -noservername -cert hu_cert.pem -key hu_key.pem -msg`

use std::time::{Duration, Instant};

use cardroid_protocol::frame::{FrameDecoder, Reassembler, fragment};
use cardroid_protocol::ids::{
    CONTROL_CHANNEL, ENCAPSULATED_SSL, VERSION_REQUEST, VERSION_RESPONSE,
};
use cardroid_protocol::message::{Message, VersionRequest, VersionResponse};
use cardroid_usb::aoa::{AoaIdentity, probe_aoa, switch_to_accessory, wait_for_accessory};
use cardroid_usb::candidate::{DeviceSummary, is_accessory};
use cardroid_usb::selector::DeviceSelector;
use cardroid_usb::transport::open_accessory;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn wire(msg: &Message) -> Vec<u8> {
    let mut out = Vec::new();
    for f in fragment(msg.channel, msg.frame_flags(), &msg.to_payload()) {
        f.encode(&mut out);
    }
    out
}

fn hex(b: &[u8]) -> String {
    b.iter()
        .take(24)
        .map(|x| format!("{x:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let arg = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let selector = DeviceSelector::parse(&arg("--device").ok_or("--device is required")?)?;
    let delay = Duration::from_millis(arg("--delay-ms").map_or(Ok(0), |v| v.parse())?);
    let t0 = Instant::now();
    let log = |s: String| println!("[{:7.3}] {s}", t0.elapsed().as_secs_f64());

    let info = nusb::list_devices()
        .await?
        .find(|i| selector.matches(&DeviceSummary::from_info(i)))
        .ok_or("no such device")?;
    let summary = DeviceSummary::from_info(&info);
    let accessory = if is_accessory(info.vendor_id(), info.product_id()) {
        info
    } else {
        log(format!("AOA {}", probe_aoa(&info).await?));
        switch_to_accessory(&info, &AoaIdentity::default()).await?;
        let a = wait_for_accessory(&summary, Duration::from_secs(5)).await?;
        tokio::time::sleep(Duration::from_millis(300)).await;
        a
    };
    let io = open_accessory(&accessory).await?;
    let (mut usb_rd, mut usb_wr) = tokio::io::split(io);
    log("accessory open".into());

    let mut decoder = FrameDecoder::new();
    let mut reasm = Reassembler::new();
    let mut buf = vec![0u8; 65536];

    let req = Message::raw(
        CONTROL_CHANNEL,
        VERSION_REQUEST,
        VersionRequest { major: 1, minor: 1 }.encode(),
    )
    .plain();
    usb_wr.write_all(&wire(&req)).await?;
    usb_wr.flush().await?;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:5555").await?;
    log(format!(
        "version request sent; TLS client can connect to 127.0.0.1:5555 (delay {delay:?})"
    ));

    let mut tcp: Option<tokio::net::TcpStream> = None;
    let mut tcp_buf = vec![0u8; 65536];
    let ready_at = tokio::time::Instant::now() + delay;
    loop {
        tokio::select! {
            r = usb_rd.read(&mut buf) => {
                let n = r?;
                if n == 0 { log("USB EOF".into()); return Ok(()); }
                decoder.push(&buf[..n]);
                while let Some(frame) = decoder.next_frame()? {
                    let Some(a) = reasm.push(frame)? else { continue };
                    let m = Message::from_payload(a.channel, a.flags, &a.payload)?;
                    match m.id {
                        VERSION_RESPONSE => log(format!("< VERSION_RESPONSE {:?}", VersionResponse::decode(&m.body)?)),
                        ENCAPSULATED_SSL => {
                            log(format!("< ENCAPSULATED_SSL {} bytes: {}", m.body.len(), hex(&m.body)));
                            if let Some(t) = tcp.as_mut() { t.write_all(&m.body).await?; }
                        }
                        id => log(format!("< ch {} id {id:#06x} enc={} {} bytes: {}", m.channel, m.encrypted, m.body.len(), hex(&m.body))),
                    }
                }
            }
            accepted = listener.accept(), if tcp.is_none() => {
                let (s, _) = accepted?;
                tokio::time::sleep_until(ready_at).await;
                log("TLS client connected".into());
                tcp = Some(s);
            }
            r = async { tcp.as_mut().expect("guarded").read(&mut tcp_buf).await }, if tcp.is_some() => {
                let n = r?;
                if n == 0 { log("TLS client closed".into()); tcp = None; continue; }
                log(format!("> ENCAPSULATED_SSL {n} bytes: {}", hex(&tcp_buf[..n])));
                let m = Message::raw(CONTROL_CHANNEL, ENCAPSULATED_SSL, tcp_buf[..n].to_vec()).plain();
                usb_wr.write_all(&wire(&m)).await?;
                usb_wr.flush().await?;
            }
        }
    }
}
