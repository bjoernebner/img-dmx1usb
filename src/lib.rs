//! Driver for the IMG Stageline DMX-1USB interface (USB `04d8:ff86`).
//!
//! The interface generates the DMX signal itself and repeats the last frame it got, so a frame
//! is sent once, not refreshed. It reaches DMX channels 1 to 510.
//!
//! ```no_run
//! let device = img_dmx1usb::list()?.into_iter().next().ok_or("no DMX-1USB plugged in")?;
//! let mut dmx = img_dmx1usb::Dmx1Usb::open(&device)?;
//! let mut frame = [0u8; img_dmx1usb::CHANNELS];
//! frame[0] = 255; // DMX channel 1 full
//! dmx.send(&frame)?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! [`Dmx1Usb::send`] blocks for up to about 40 ms, because the device sets the pace. Call it from
//! a thread of its own and hand it only the newest frame.

use std::thread::sleep;
use std::time::Duration;

use nusb::MaybeFuture;
use nusb::transfer::{Bulk, Out, TransferError};

/// The DMX channels the interface reaches: 1 to 510. Channels 511 and 512 stay unreachable.
pub const CHANNELS: usize = 510;

const VENDOR_ID: u16 = 0x04d8;
const PRODUCT_ID: u16 = 0xff86;
const ENDPOINT_OUT: u8 = 0x01;
/// Every message is one header byte and 255 channel values.
const PACKET_LEN: usize = 256;
const HALF: usize = CHANNELS / 2;
/// Header of channels 1 to 255.
const HEADER_LOW: u8 = 0x7f;
/// Header of channels 256 to 510.
const HEADER_HIGH: u8 = 0xff;
/// A write normally takes up to 17 ms; a write that takes this long means the firmware hangs.
const WRITE_TIMEOUT: Duration = Duration::from_millis(1000);
/// The device silently drops data that follows a write sooner than about 2 ms.
const PAUSE_AFTER_WRITE: Duration = Duration::from_millis(3);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(
        "no permission to use the DMX-1USB; on Linux install the udev rule from the README and plug the interface in again"
    )]
    PermissionDenied,
    #[error("the DMX-1USB is in use by another program or driver")]
    Busy,
    #[error("the DMX-1USB was unplugged")]
    Disconnected,
    #[error("the DMX-1USB stopped responding; unplug it and plug it in again")]
    NotResponding,
    #[error("USB error with the DMX-1USB: {0}")]
    Usb(String),
}

impl From<nusb::Error> for Error {
    fn from(error: nusb::Error) -> Self {
        match error.kind() {
            nusb::ErrorKind::PermissionDenied => Self::PermissionDenied,
            nusb::ErrorKind::Busy => Self::Busy,
            nusb::ErrorKind::Disconnected => Self::Disconnected,
            _ => Self::Usb(error.to_string()),
        }
    }
}

impl From<TransferError> for Error {
    fn from(error: TransferError) -> Self {
        match error {
            TransferError::Cancelled => Self::NotResponding,
            TransferError::Disconnected => Self::Disconnected,
            other => Self::Usb(other.to_string()),
        }
    }
}

/// A DMX-1USB plugged in. The device has no serial number; tell two apart by [`Device::location`].
#[derive(Debug, Clone)]
pub struct Device {
    info: nusb::DeviceInfo,
}

impl Device {
    /// Where it is plugged in, e.g. `bus 001 port 1.2`; stable while it stays in the same socket.
    pub fn location(&self) -> String {
        let ports: Vec<String> = self.info.port_chain().iter().map(u8::to_string).collect();
        format!("bus {} port {}", self.info.bus_id(), ports.join("."))
    }
}

/// The DMX-1USB interfaces plugged in now. Reads only what the system knows, asks no device.
pub fn list() -> Result<Vec<Device>, Error> {
    Ok(nusb::list_devices()
        .wait()?
        .filter(|info| info.vendor_id() == VENDOR_ID && info.product_id() == PRODUCT_ID)
        .map(|info| Device { info })
        .collect())
}

/// An opened DMX-1USB.
pub struct Dmx1Usb {
    endpoint: nusb::Endpoint<Bulk, Out>,
    sent: [u8; CHANNELS],
}

impl Dmx1Usb {
    /// Opens the interface and sends an all-zero frame: after plugging in, it puts out whatever
    /// random data its buffer holds.
    pub fn open(device: &Device) -> Result<Self, Error> {
        let opened = device.info.open().wait()?;
        // No set_configuration and no control requests: they are suspected of hanging the firmware.
        let interface = opened.detach_and_claim_interface(0).wait()?;
        let endpoint = interface.endpoint::<Bulk, Out>(ENDPOINT_OUT)?;
        let mut dmx = Self {
            endpoint,
            sent: [0; CHANNELS],
        };
        dmx.write(HEADER_LOW, &[0; HALF])?;
        dmx.write(HEADER_HIGH, &[0; HALF])?;
        Ok(dmx)
    }

    /// Sends a frame: index 0 is DMX channel 1. Only a half that changed since the last frame goes
    /// out, so frames that touch only channels 1 to 255 reach about 57 per second, others about 29.
    pub fn send(&mut self, frame: &[u8; CHANNELS]) -> Result<(), Error> {
        for (header, range) in changed_halves(&self.sent, frame) {
            self.write(header, &frame[range.clone()])?;
            self.sent[range.clone()].copy_from_slice(&frame[range]);
        }
        Ok(())
    }

    fn write(&mut self, header: u8, channels: &[u8]) -> Result<(), Error> {
        let completion = self
            .endpoint
            .transfer_blocking(packet(header, channels).into(), WRITE_TIMEOUT);
        completion.status?;
        if completion.actual_len != PACKET_LEN {
            return Err(Error::Usb(format!(
                "sent {} of {PACKET_LEN} bytes",
                completion.actual_len
            )));
        }
        sleep(PAUSE_AFTER_WRITE);
        Ok(())
    }
}

fn packet(header: u8, channels: &[u8]) -> Vec<u8> {
    let mut packet = Vec::with_capacity(PACKET_LEN);
    packet.push(header);
    packet.extend_from_slice(channels);
    packet
}

/// The header and channel range of each half of `frame` that differs from `sent`.
fn changed_halves(
    sent: &[u8; CHANNELS],
    frame: &[u8; CHANNELS],
) -> Vec<(u8, std::ops::Range<usize>)> {
    [(HEADER_LOW, 0..HALF), (HEADER_HIGH, HALF..CHANNELS)]
        .into_iter()
        .filter(|(_, range)| sent[range.clone()] != frame[range.clone()])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_packet_is_the_header_and_255_channels() {
        let channels: Vec<u8> = (0..HALF).map(|i| i as u8).collect();
        let packet = packet(HEADER_HIGH, &channels);
        assert_eq!(packet.len(), PACKET_LEN);
        assert_eq!(packet[0], 0xff);
        assert_eq!(packet[1..], channels[..]);
    }

    #[test]
    fn only_the_halves_that_changed_go_out() {
        let sent = [0; CHANNELS];
        let mut low = sent;
        low[0] = 1; // channel 1
        let mut high = sent;
        high[255] = 1; // channel 256
        let mut both = low;
        both[509] = 1; // channel 510
        let headers = |frame| -> Vec<u8> {
            changed_halves(&sent, &frame)
                .into_iter()
                .map(|(header, _)| header)
                .collect()
        };
        assert_eq!(headers(sent), Vec::<u8>::new());
        assert_eq!(headers(low), vec![0x7f]);
        assert_eq!(headers(high), vec![0xff]);
        assert_eq!(headers(both), vec![0x7f, 0xff]);
    }
}
