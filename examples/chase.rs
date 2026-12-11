//! Runs a light over DMX channels 1 to 24 for ten seconds, then sends darkness.
//! `cargo run --example chase`

use std::time::{Duration, Instant};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let device = img_dmx1usb::list()?
        .into_iter()
        .next()
        .ok_or("no DMX-1USB plugged in")?;
    println!("DMX-1USB at {}", device.location());
    let mut dmx = img_dmx1usb::Dmx1Usb::open(&device)?;
    let start = Instant::now();
    let mut frame = [0u8; img_dmx1usb::CHANNELS];
    while start.elapsed() < Duration::from_secs(10) {
        let lit = (start.elapsed().as_millis() / 200 % 24) as usize;
        frame[..24].fill(0);
        frame[lit] = 255;
        dmx.send(&frame)?;
        std::thread::sleep(Duration::from_millis(20));
    }
    dmx.send(&[0; img_dmx1usb::CHANNELS])?;
    Ok(())
}
