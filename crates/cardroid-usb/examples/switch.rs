//! Hardware check: switch a device to accessory mode and print its VERSION_RESPONSE.
//!
//! `cargo run -p cardroid-usb --example switch -- --device 3-5`

use std::time::Duration;

use cardroid_usb::aoa::{AoaIdentity, probe_aoa, switch_to_accessory, wait_for_accessory};
use cardroid_usb::candidate::{DeviceSummary, is_accessory};
use cardroid_usb::selector::DeviceSelector;
use cardroid_usb::transport::open_accessory;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const VERSION_REQUEST: [u8; 10] = [0x00, 0x03, 0x00, 0x06, 0x00, 0x01, 0x00, 0x01, 0x00, 0x01];

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let selector = match args.iter().position(|a| a == "--device") {
        Some(i) => DeviceSelector::parse(args.get(i + 1).ok_or("--device needs a value")?)?,
        None => return Err("usage: switch --device <3-5 | serial:XYZ | vid:pid>".into()),
    };
    let info = nusb::list_devices()
        .await?
        .find(|i| selector.matches(&DeviceSummary::from_info(i)))
        .ok_or("no such device")?;
    let summary = DeviceSummary::from_info(&info);
    println!("device: {}", summary.label());
    let accessory = if is_accessory(info.vendor_id(), info.product_id()) {
        info
    } else {
        println!("AOA protocol: {}", probe_aoa(&info).await?);
        switch_to_accessory(&info, &AoaIdentity::default()).await?;
        let acc = wait_for_accessory(&summary, Duration::from_secs(5)).await?;
        println!("accessory: {}", DeviceSummary::from_info(&acc).label());
        tokio::time::sleep(Duration::from_millis(300)).await;
        acc
    };
    let mut io = open_accessory(&accessory).await?;
    io.write_all(&VERSION_REQUEST).await?;
    io.flush().await?;
    let mut buf = [0u8; 64];
    let n = tokio::time::timeout(Duration::from_secs(5), io.read(&mut buf)).await??;
    let hex: Vec<String> = buf[..n].iter().map(|b| format!("{b:02x}")).collect();
    println!("response: {}", hex.join(" "));
    Ok(())
}
