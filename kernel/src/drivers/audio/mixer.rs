// SPDX-License-Identifier: MIT
//! Per-process software mixer for 48 kHz, stereo S16_LE playback.
//! Native and guest clients share the same bounded queues and DMA worker.
use crate::sync::spinlock::Spinlock;
use crate::task::scheduler;
use alloc::{boxed::Box, vec::Vec};
#[path = "mixer/streams.rs"]
mod streams;
use streams::Streams;

static MIXER: Spinlock<Streams> = Spinlock::new(Streams::new());

pub fn close_channels_for_pid(pid: u32) {
    MIXER.lock().close(pid);
}

pub fn write(data: &[u8]) -> usize {
    let pid = scheduler::process_leader_tid();
    let uid = scheduler::current_thread_uid();
    let mut mixer = MIXER.lock();
    if !super::is_available() {
        return 0;
    }
    let written = mixer.write(pid, uid, data);
    if written > 0 && mixer.sleeping != 0 {
        // Under the lock, so with interrupts off: a program can crash here,
        // and nobody else would wake the worker.
        scheduler::wake_thread(core::mem::take(&mut mixer.sleeping));
    }
    written
}

pub fn queued_frames() -> usize {
    let pid = scheduler::process_leader_tid();
    let uid = scheduler::current_thread_uid();
    MIXER.lock().pending(pid, uid)
}

pub fn slot_pid(slot: u32) -> u32 {
    let uid = scheduler::current_thread_uid();
    MIXER.lock().slot_pid(slot, uid).unwrap_or(u32::MAX)
}

pub fn gain(pid: u32, set: Option<u32>) -> u32 {
    let uid = scheduler::current_thread_uid();
    MIXER.lock().gain(pid, uid, set).unwrap_or(u32::MAX)
}

pub fn stop() {
    let pid = scheduler::process_leader_tid();
    let uid = scheduler::current_thread_uid();
    let mut mixer = MIXER.lock();
    if mixer.stop(pid, uid) {
        super::stop();
    }
}

/// Record what all programs play, before the volume of the device. Only for
/// `capture`, which has asked the user. An empty buffer ends it. The buffer
/// comes from outside and the old one goes back there: with the lock held the
/// heap must neither grow nor free.
#[must_use]
pub(crate) fn listen(buffer: Vec<u8>) -> Vec<u8> {
    MIXER.lock().listen(buffer)
}

pub(crate) fn recording_buffer() -> Vec<u8> {
    Streams::recording_buffer()
}

/// `None`: nobody plays. With 0 bytes the device still owes some sound.
pub(crate) fn heard(out: &mut [u8]) -> Option<usize> {
    let mut mixer = MIXER.lock();
    let n = mixer.heard(out);
    (n > 0 || mixer.busy()).then_some(n)
}

pub fn has_pending_data() -> bool {
    MIXER.lock().busy()
}

#[cfg(target_arch = "x86_64")]
pub extern "C" fn worker() {
    use crate::arch::x86::pit;
    let tid = scheduler::current_tid();
    loop {
        let mut mixer = MIXER.lock();
        if !mixer.busy() {
            // Publish the sleeper and mark blocked under the same queue lock.
            // Writers wake the worker under it too.
            mixer.sleeping = tid;
            scheduler::prepare_to_block_current();
            drop(mixer);
            scheduler::schedule();
            continue;
        }
        super::with_audio(|driver| {
            mixer.pump(driver.queued_frames(), |pcm| driver.write_pcm(pcm));
        });
        drop(mixer);
        scheduler::sleep_until(pit::get_ticks().wrapping_add((pit::TICK_HZ / 200).max(1)));
    }
}

/// Match the worker's lock order. Never replay a previous headset's samples
/// through a later attachment, even if it reuses the same USB port.
pub(crate) fn detach_usb(port: u8) {
    let mut mixer = MIXER.lock();
    let mut audio = super::AUDIO.lock();
    let mut previous = PREVIOUS.lock();
    if previous.as_ref().and_then(|d| d.usb_port()) == Some(port) {
        *previous = None;
    }
    if audio.as_ref().and_then(|d| d.usb_port()) == Some(port) {
        *audio = None;
        mixer.discard();
    }
}

// Switching to a user-selected headset preserves the previous device.
// Match the worker's lock order. Drop pending samples on both transitions.
static PREVIOUS: Spinlock<Option<Box<dyn super::AudioDriver>>> = Spinlock::new(None);

pub(crate) fn bluetooth_route(output: Option<Box<dyn super::AudioDriver>>) {
    let mut mixer = MIXER.lock();
    let mut audio = super::AUDIO.lock();
    if let Some(d) = audio.as_mut() {
        d.stop();
    }
    mixer.discard();
    if let Some(output) = output {
        *PREVIOUS.lock() = audio.replace(output);
    } else {
        *audio = PREVIOUS.lock().take();
    }
}
