// SPDX-License-Identifier: MIT
//! Kernel-only xHCI UVC transport for alternate zero bulk input.
//! No probing at enumeration time. A future capture service must bind
//! a camera grant and a visible indicator before calling open.
use super::*;
use crate::drivers::usb::media::{self, uvc};

pub(crate) struct Camera<'a> {
    addr: u8,
    endpoint: u8,
    packet: u16,
    speed: UsbSpeed,
    dma: Page,
    frames: uvc::Frames<'a>,
}

impl<'a> Camera<'a> {
    pub(crate) fn open(dev: &UsbDevice, buffer: &'a mut [u8]) -> ResultHC<Self> {
        if dev.controller != ControllerType::Xhci {
            return Err("UVC: wrong controller");
        }
        let mut records = [0; media::RECORD * 16];
        let count = media::discover(&dev.config_raw, &mut records);
        let mode = records[..count * media::RECORD]
            .chunks_exact(media::RECORD)
            .find(|r| r[0] == 1 && r[2] == 0 && r[4] == 2)
            .ok_or("UVC: no supported bulk stream")?;
        let dma = Page::new()?;
        let mut guard = XHCI_CTRL.lock();
        let ctrl = guard.as_mut().ok_or("xHCI not initialized")?;
        let idx = ctrl.slot(dev.address)?;
        if ctrl.slots[idx].endpoints[endpoint_dci(mode[3])?].is_none() {
            return Err("UVC: endpoint unavailable");
        }
        let frames = uvc::negotiate_bulk(mode, 4096, buffer, |request, selector, data| {
            let setup = SetupPacket {
                bm_request_type: if request == 1 { 0x21 } else { 0xa1 },
                b_request: request,
                w_value: selector,
                w_index: mode[1] as u16,
                w_length: data.len() as u16,
            };
            if request == 1 {
                // Class SET_CUR has an OUT data stage and an IN status stage.
                // Keep the entire sequence under the same controller lock.
                unsafe {
                    core::ptr::copy_nonoverlapping(data.as_ptr(), ctrl.data.ptr(), data.len());
                }
                let td = [
                    Trb {
                        param: unsafe {
                            core::ptr::read_unaligned(&setup as *const _ as *const u64)
                        },
                        status: 8,
                        ctrl: TRB_SETUP_STAGE << 10 | TRB_IDT | 2 << 16,
                    },
                    Trb {
                        param: ctrl.data.0,
                        status: data.len() as u32,
                        ctrl: TRB_DATA_STAGE << 10,
                    },
                    Trb {
                        ctrl: TRB_STATUS_STAGE << 10 | TRB_IOC | TRB_DIR_IN,
                        ..Trb::default()
                    },
                ];
                ctrl.transfer(idx, 1, &td, data.len()).ok()
            } else {
                let received = ctrl.control(idx, &setup).ok()?;
                if received.len() != data.len() {
                    return None;
                }
                data.copy_from_slice(received);
                Some(data.len())
            }
        })
        .ok_or("UVC: negotiation failed")?;
        Ok(Self {
            addr: dev.address,
            endpoint: mode[3],
            packet: u16::from_le_bytes([mode[22], mode[23]]),
            speed: dev.speed,
            dma,
            frames,
        })
    }

    /// One bounded USB transaction at a time so callers can observe
    /// revocation and detach between transfers, even on a broken stream.
    pub(crate) fn next(&mut self) -> ResultHC<Option<&[u8]>> {
        let n = match bulk_transfer(
            self.addr,
            self.speed,
            self.endpoint,
            self.packet,
            &mut 0,
            self.dma.0,
            self.frames.transfer_size(),
        ) {
            Ok(n) => n,
            Err(e) => {
                self.frames.discard();
                return Err(e);
            }
        };
        if n == 0 {
            return Ok(None);
        }
        if n > self.frames.transfer_size() {
            self.frames.discard();
            return Err("UVC: oversized transfer");
        }
        Ok(self
            .frames
            .push(unsafe { core::slice::from_raw_parts(self.dma.ptr(), n) }))
    }
}
