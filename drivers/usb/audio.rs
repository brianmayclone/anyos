// SPDX-License-Identifier: MIT
//! USB Audio Class 1.0 and 2.0 PCM playback using the native software mixer.
pub(super) mod format;
pub(super) mod input;
use super::{xhci::iso, ControllerType, UsbDevice, UsbSpeed};
use crate::drivers::audio::{self, AudioDriver};
use alloc::boxed::Box;

struct Playback {
    port: u8,
    uac2: bool,
    stream: iso::Stream,
    volume: u8,
}

/// The chosen playback interface and whether its stream initialized.
/// Other audio interfaces (including capture) remain independently discoverable.
pub fn probe(dev: &UsbDevice) -> Option<(u8, bool)> {
    if dev.controller != ControllerType::Xhci
        || !matches!(dev.speed, UsbSpeed::Full | UsbSpeed::High)
        || audio::is_available()
    {
        return None;
    }
    let high = dev.speed == UsbSpeed::High;
    let mode = format::select(&dev.config_raw, high)?;
    match iso::open(dev.address, high, mode) {
        Ok(stream) => {
            let registered = audio::register_if_empty(Box::new(Playback {
                port: dev.port,
                uac2: mode.clock.is_some(),
                stream,
                volume: 80,
            }));
            registered.then_some((mode.interface, true))
        }
        Err(e) => {
            crate::serial_verbose_println!("  USB Audio: output unavailable ({})", e);
            Some((mode.interface, false))
        }
    }
}

pub fn disconnect(dev: &UsbDevice) {
    if dev.controller == ControllerType::Xhci {
        crate::syscall::handlers::capture::usb_removed(dev.port);
        audio::mixer::detach_usb(dev.port);
    }
}

impl AudioDriver for Playback {
    fn name(&self) -> &str {
        if self.uac2 {
            "USB Audio (UAC2)"
        } else {
            "USB Audio (UAC1)"
        }
    }
    fn usb_port(&self) -> Option<u8> {
        Some(self.port)
    }
    fn write_pcm(&mut self, data: &[u8]) -> usize {
        self.stream.submit(data, self.volume)
    }
    fn queued_frames(&self) -> usize {
        self.stream.queued()
    }
    fn stop(&mut self) {
        self.stream.stop();
    }
    fn set_volume(&mut self, volume: u8) {
        self.volume = volume.min(100);
    }
    fn get_volume(&self) -> u8 {
        self.volume
    }
    fn is_playing(&self) -> bool {
        self.queued_frames() != 0
    }
    fn sample_rate(&self) -> u32 {
        48000
    }
}
