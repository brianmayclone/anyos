//! Optional shared-memory video link to the desktop application.
use crate::{clipboard::{self, Clipboard, Way}, transfer};
use anyos_std::{ipc, sys, String, Vec};
use avm::vm::VmInstance;
use core::sync::atomic::{AtomicU32, Ordering};

const PIXELS: usize = 1920 * 1080;

pub struct Display {
    id: u32,
    address: usize,
    seq: u32,
    last: u32,
    published_size: (usize, usize),
    frame: Vec<u32>,
    tray: Option<(transfer::Slot, transfer::Receiver)>,
    clipboard: Option<Clipboard>,
    /// Text of the guest that the manager has no room for yet
    copied: Option<String>,
}

impl Display {
    pub fn open(id: u32) -> super::Result<Option<Self>> {
        if id == 0 {
            return Ok(None);
        }
        let base = ipc::shm_map(id);
        if matches!(base, 0 | u32::MAX) {
            return Err("cannot map display");
        }
        if (ipc::shm_size(id) as usize) < 16 + 4 * PIXELS {
            ipc::shm_unmap(id);
            return Err("display region too small");
        }
        let mut frame = Vec::with_capacity(PIXELS);
        frame.resize(PIXELS, 0);
        let tray = if ipc::shm_size(id) as usize >= transfer::SIZE {
            let slot = unsafe { transfer::Slot::new(base as *mut u32) };
            slot.set(transfer::IDLE);
            Some((slot, transfer::Receiver::default()))
        } else {
            None
        };
        let room = ipc::shm_size(id) as usize >= clipboard::SIZE;
        Ok(Some(Self {
            tray,
            clipboard: room.then(|| unsafe { Clipboard::new(base as *mut u8) }),
            copied: None,
            id,
            address: base as usize,
            seq: 0,
            last: 0,
            published_size: (0, 0),
            frame,
        }))
    }

    pub fn receive(&mut self, inst: &mut VmInstance) {
        if let Some((tray, receiver)) = &mut self.tray {
            receiver.step(tray, |image| inst.insert_dvd(image));
        }
        if let Some(clipboard) = &self.clipboard {
            if let Some(text) = clipboard.take(Way::ToGuest) {
                inst.offer_text(text);
            }
            self.copied = inst.copied_text().or_else(|| self.copied.take());
            if self.copied.as_ref().is_some_and(|text| clipboard.put(Way::FromGuest, text)) {
                self.copied = None;
            }
        }
    }

    pub fn update(&mut self, inst: &mut VmInstance) {
        let now = sys::uptime_ms();
        if now.wrapping_sub(self.last) < if inst.reports_changes() { 16 } else { 50 } {
            return;
        }
        self.last = now;
        // The worker is the sole writer of the session's attachment status.
        unsafe {
            (&*((self.address as *const AtomicU32).add(3)))
                .store(inst.pad_token(), Ordering::Release);
        }
        if let Some((w, h, changed)) = inst.render_frame(&mut self.frame) {
            if !changed && self.published_size == (w, h) {
                return;
            }
            self.published_size = (w, h);
            // The producer owns the counter. Never trust dimensions or
            // pointers read from the consumer's shared region.
            unsafe {
                let base = self.address as *mut u32;
                let seq = &*(base as *const AtomicU32);
                seq.swap(self.seq.wrapping_add(1), Ordering::AcqRel);
                let pointer = if inst.has_pointer() { libavm::OWN_POINTER } else { 0 };
                base.add(1).write_volatile(w as u32 | pointer);
                base.add(2).write_volatile(h as u32);
                core::ptr::copy_nonoverlapping(self.frame.as_ptr(), base.add(4), w * h);
                self.seq = self.seq.wrapping_add(2).max(2);
                seq.store(self.seq, Ordering::Release);
            }
        }
    }
}
impl Drop for Display {
    fn drop(&mut self) {
        ipc::shm_unmap(self.id);
    }
}

/// Ctrl+C, or a request of the manager.
pub const END: u8 = 3;

/// Input can arrive in fragments. A prefix consumes every byte of its
/// packet, including embedded Ctrl-C bytes, before normal parsing resumes.
#[derive(Default)]
pub struct Input {
    pending: [u8; 5],
    len: usize,
}
impl Input {
    pub fn consume(&mut self, inst: &mut VmInstance, bytes: &[u8]) -> bool {
        for b in bytes.iter().copied() {
            if self.len == 0 {
                match b {
                    END => return false,
                    libavm::POWER_BUTTON => {
                        inst.press_power_button();
                        continue;
                    }
                    0xff | 0xfe | 0xfd | 0xfc | libavm::DISPLAY_SIZE | libavm::USB_LEND | libavm::USB_BACK => {}
                    _ => {
                        inst.console_input(&[b]);
                        continue;
                    }
                }
            }
            self.pending[self.len] = b;
            self.len += 1;
            if self.pending[0] == 0xff && self.len == 2 {
                inst.key_input(b);
                self.len = 0;
            } else if self.pending[0] == 0xfc && self.len == 5 {
                inst.select_pad(u32::from_le_bytes(self.pending[1..5].try_into().unwrap()));
                self.len = 0;
            } else if matches!(self.pending[0], libavm::USB_LEND | libavm::USB_BACK) && self.len == 5 {
                let number = u32::from_le_bytes(self.pending[1..5].try_into().unwrap());
                inst.lend_usb(number, self.pending[0] == libavm::USB_LEND);
                self.len = 0;
            } else if self.pending[0] == libavm::DISPLAY_SIZE && self.len == 5 {
                inst.resize_display(
                    u16::from_le_bytes([self.pending[1], self.pending[2]]),
                    u16::from_le_bytes([self.pending[3], b]),
                );
                self.len = 0;
            } else if self.pending[0] == 0xfd && self.len == 5 {
                inst.pointer_position(
                    u16::from_le_bytes([self.pending[1], self.pending[2]]),
                    u16::from_le_bytes([self.pending[3], b]),
                );
                self.len = 0;
            } else if self.pending[0] == 0xfe && self.len == 4 {
                inst.mouse_input(self.pending[1], self.pending[2] as i8, b as i8);
                self.len = 0;
            }
        }
        true
    }
}
