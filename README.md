# img-dmx1usb

Rust driver for the **IMG Stageline DMX-1USB** USB-DMX interface (USB ID `04d8:ff86`), pure Rust via
[nusb](https://crates.io/crates/nusb), no libusb needed.

```rust
let device = img_dmx1usb::list()?.into_iter().next().ok_or("no DMX-1USB plugged in")?;
let mut dmx = img_dmx1usb::Dmx1Usb::open(&device)?;
let mut frame = [0u8; img_dmx1usb::CHANNELS]; // index 0 = DMX channel 1
frame[0] = 255;
dmx.send(&frame)?;
```

Try it with a light on channels 1 to 24: `cargo run --example chase`.

Tested on Linux with the real device. The DMX-510USB probably works the same (same USB ID), untested.
Windows and macOS are untested.

## Setup

**Linux:** the device belongs to root until a udev rule hands it to you. Save this as
`/etc/udev/rules.d/60-img-stageline-dmx1usb.rules`:

```
SUBSYSTEM=="usb", ATTRS{idVendor}=="04d8", ATTRS{idProduct}=="ff86", MODE="0666", TAG+="uaccess", ENV{ID_MM_DEVICE_IGNORE}="1"
```

Then run `sudo udevadm control --reload-rules` and plug the interface in again.

**Windows:** bind the device to WinUSB, e.g. with [Zadig](https://zadig.akeo.ie/). The manufacturer's software stops
working with it afterwards.

## How the device behaves

- 510 channels; 511 and 512 cannot be set. No serial number: two interfaces differ only by `Device::location()`.
- The interface makes the DMX signal itself and repeats the last frame, so `send` writes only the half
  (channels 1-255 or 256-510) that changed. Up to about 57 frames per second when only channels 1-255 change,
  about 29 when both halves do.
- `send` blocks up to about 40 ms because the device sets the pace: call it from a thread of its own and hand it only
  the newest frame, never a queue.
- After plugging in, the interface puts out random data until the first frame; `open` sends an all-zero frame.
- Rarely the firmware hangs shortly after plugging in. `send` then fails with `Error::NotResponding`, the output
  freezes on the last frame, and only unplugging helps.

## Protocol

Every message is a 256-byte bulk OUT transfer to endpoint `0x01`: one header byte, then 255 channel values.

| Header | Channels |
|---|---|
| `0x7F` | 1 to 255 |
| `0xFF` | 256 to 510 |

- Each message takes effect on its own; neither is a commit for the other.
- Wait at least 2 ms (the driver waits 3 ms) after every write. With shorter pauses the writes still succeed, but the
  data is silently lost.
- Do not send `set_configuration` or other control requests and do not read endpoint `0x81` (it never answers). The
  manufacturer software's open message `0xEE 0x02` is not a command: the device takes it as channels 1-255 and sets
  channel 1 to 2.

## License

MIT
