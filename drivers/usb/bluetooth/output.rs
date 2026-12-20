// SPDX-License-Identifier: MIT
//! A2DP mixer route. The USB thread owns the codec. The mixer can only
//! append bounded PCM, and never needs to take a controller or HCI lock.
use super::super::hci::ssp::avdtp;
use crate::drivers::audio::{mixer, AudioDriver};
use crate::sync::spinlock::Spinlock;
use alloc::boxed::Box;
use core::sync::atomic::{AtomicBool, Ordering};
#[path = "sbc.rs"]
mod sbc;

const PACKET: usize = 512 * avdtp::FRAMES;
struct Queue {
    data: [u8; PACKET * 4],
    len: usize,
    volume: u8,
    reset: bool,
    deadline: Option<u32>,
}
static PCM: Spinlock<Queue> = Spinlock::new(Queue {
    data: [0; PACKET * 4],
    len: 0,
    volume: 60,
    reset: false,
    deadline: None,
});
static ACTIVE: AtomicBool = AtomicBool::new(false);
static ENCODER: Spinlock<Option<sbc::Packets>> = Spinlock::new(None);

pub fn route(active: bool) -> Result<(), &'static str> {
    if ACTIVE.load(Ordering::Acquire) == active {
        return Ok(());
    }
    if active {
        let seed = super::get_ticks().wrapping_mul(2654435761);
        *ENCODER.lock() = Some(sbc::Packets::new(seed).ok_or("SBC unavailable")?);
        mixer::bluetooth_route(Some(Box::new(Output)));
    } else {
        mixer::bluetooth_route(None);
        *ENCODER.lock() = None;
    }
    ACTIVE.store(active, Ordering::Release);
    Ok(())
}
pub fn pending() -> bool {
    if !ACTIVE.load(Ordering::Acquire) {
        return false;
    }
    let q = PCM.lock();
    q.len != 0
        && q.deadline
            .is_none_or(|t| super::get_ticks().wrapping_sub(t) as i32 >= 0)
}

pub fn send(handle: u16, cid: u16, buf: &mut [u8; avdtp::MTU + 8]) -> Result<usize, &'static str> {
    let mut pcm = [0; PACKET];
    let (n, gain, reset) = {
        let mut q = PCM.lock();
        let n = q.len.min(PACKET);
        if n == 0 {
            return Ok(0);
        }
        // Controller credits represent buffer capacity, not playback time.
        // Keep the 48 kHz clock across polling jitter. Rebase after idle.
        let now = super::get_ticks();
        let base = q
            .deadline
            .filter(|t| now.wrapping_sub(*t) < super::TICK_HZ / 30)
            .unwrap_or(now);
        let ticks = (n.div_ceil(512) as u32 * 128 * super::TICK_HZ).div_ceil(48000);
        q.deadline = Some(base.wrapping_add(ticks));
        pcm[..n].copy_from_slice(&q.data[..n]);
        let len = q.len;
        q.data.copy_within(n..len, 0);
        q.len -= n;
        (n, q.volume, core::mem::take(&mut q.reset))
    };
    let mut encoder = ENCODER.lock();
    let enc = encoder.as_mut().ok_or("missing encoder")?;
    if reset {
        enc.reset()
    }
    enc.packet(handle, cid, &pcm[..n], gain, buf)
        .ok_or("SBC frame failed")
}

struct Output;
impl AudioDriver for Output {
    fn name(&self) -> &str {
        "Bluetooth stereo (SBC)"
    }
    fn write_pcm(&mut self, data: &[u8]) -> usize {
        let mut q = PCM.lock();
        let start = q.len;
        let n = data.len().min(q.data.len() - start) & !3;
        q.data[start..start + n].copy_from_slice(&data[..n]);
        q.len += n;
        n
    }
    fn queued_frames(&self) -> usize {
        PCM.lock().len / 4
    }
    fn stop(&mut self) {
        let mut q = PCM.lock();
        q.data.fill(0);
        q.len = 0;
        q.reset = true;
        q.deadline = None;
    }
    fn set_volume(&mut self, vol: u8) {
        PCM.lock().volume = vol.min(100)
    }
    fn get_volume(&self) -> u8 {
        PCM.lock().volume
    }
    fn is_playing(&self) -> bool {
        self.queued_frames() != 0
    }
    fn sample_rate(&self) -> u32 {
        48000
    }
}
