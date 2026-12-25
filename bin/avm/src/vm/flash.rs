//! The memory chip with the UEFI firmware and its settings.
//!
//! The chip ends at 4 GiB. Settings come first, the program follows. The guest
//! reads both like memory and cannot write to it. Its writes arrive here as
//! commands of the common flash interface, one byte at a time. The answer to
//! the command "read status" is put into the memory itself, until the next
//! command brings back what was there.
use alloc::{string::String, vec::Vec};

const PROGRAM: u8 = 0x10;
const PROGRAM_OTHER: u8 = 0x40;
const ERASE: u8 = 0x20;
const CONFIRM: u8 = 0xd0;
const CLEAR_STATUS: u8 = 0x50;
const READ_STATUS: u8 = 0x70;

const READY: u8 = 0x80;
/// Erase and program failed, the reply to a wrong order of commands
const MISTAKE: u8 = 0x30;
pub(super) const BLOCK: usize = 0x1000;
/// The file gets the settings after this time without a change.
const QUIET_MS: u32 = 500;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Flash {
    pub(super) file: String,
    /// The guest address of the chip, and the length of its first part.
    pub(super) start: u64,
    pub(super) settings: usize,
    waiting: Option<u8>,
    status: u8,
    /// A byte of the memory that shows the status.
    covered: Option<(usize, u8)>,
    changed: Option<u32>,
}

impl Flash {
    pub(super) fn new(file: &str, start: u64, settings: usize) -> Self {
        Self { file: file.into(), start, settings, status: READY, ..Self::default() }
    }

    /// The guest writes `value` at `offset`. `memory` holds the settings.
    pub(super) fn write(&mut self, memory: &mut [u8], offset: usize, value: u8, now: u32) {
        if let Some((at, byte)) = self.covered.take() {
            memory[at] = byte;
        }
        // The program of the firmware cannot be changed.
        if offset >= memory.len() {
            self.waiting = None;
            return;
        }
        match self.waiting.take() {
            Some(PROGRAM) => {
                // Flash memory can only clear bits without an erase.
                let old = memory[offset];
                memory[offset] &= value;
                if memory[offset] != old {
                    self.changed = Some(now);
                }
                self.status |= READY;
            }
            Some(_) if value == CONFIRM => {
                let block = offset / BLOCK * BLOCK;
                let end = (block + BLOCK).min(memory.len());
                memory[block..end].fill(0xff);
                self.changed = Some(now);
                self.status |= READY;
            }
            Some(_) => self.status |= READY | MISTAKE,
            None => match value {
                PROGRAM | PROGRAM_OTHER => self.waiting = Some(PROGRAM),
                ERASE => self.waiting = Some(ERASE),
                CLEAR_STATUS => self.status = 0,
                READ_STATUS => {
                    self.covered = Some((offset, memory[offset]));
                    memory[offset] = self.status;
                }
                // Everything else returns to plain reading.
                _ => {}
            },
        }
    }

    /// The settings for the file, if there are new ones.
    pub(super) fn take(&mut self, memory: &[u8], now: u32, last: bool) -> Option<Vec<u8>> {
        let changed = self.changed?;
        // An unfinished update waits for its end.
        if !last && (now.wrapping_sub(changed) < QUIET_MS || self.waiting.is_some()) {
            return None;
        }
        self.changed = None;
        let mut data = memory.to_vec();
        if let Some((at, byte)) = self.covered {
            data[at] = byte;
        }
        Some(data)
    }
}

#[cfg(not(target_os = "linux"))]
impl super::VmInstance {
    fn flash_memory(&self) -> &'static mut [u8] {
        // The guest does not run while its exits are handled.
        unsafe {
            core::slice::from_raw_parts_mut(self.flash_memory_addr as *mut u8, self.flash.settings)
        }
    }

    /// Writes changed settings to their file. A crash in between leaves
    /// either the old or the new file.
    pub(super) fn save_flash(&mut self, last: bool) {
        if self.flash_memory_addr == 0 {
            return;
        }
        let memory = self.flash_memory();
        let Some(data) = self.flash.take(memory, anyos_std::sys::uptime_ms(), last) else { return };
        let fresh = alloc::format!("{}.new", self.flash.file);
        if anyos_std::fs::write_bytes(&fresh, &data).is_err()
            || anyos_std::fs::rename(&fresh, &self.flash.file) == u32::MAX
        {
            anyos_std::println!("AVM: cannot save the settings of the firmware");
        }
    }
}

#[cfg(not(target_os = "linux"))]
pub(super) fn handle(
    instance: &mut super::VmInstance,
    vcpu: &libavm::AvmVcpu,
    exit: &super::VmExitInfo,
) -> Result<bool, super::VmError> {
    if instance.flash_memory_addr == 0
        || exit.reason != super::exit_reason::EPT_VIOLATION
        || !(instance.flash.start..1 << 32).contains(&exit.guest_phys_addr)
    {
        return Ok(false);
    }
    super::mmio::handle_mmio_exit(instance, vcpu, exit, |instance, access| {
        let memory = instance.flash_memory();
        let offset = (access.guest_phys_addr - instance.flash.start) as usize;
        if access.is_read != 0 {
            // First half of an instruction that reads and writes
            let mut value = [0; 4];
            for (i, byte) in value.iter_mut().enumerate().take(access.access_size as usize) {
                *byte = memory.get(offset + i).copied().unwrap_or(0xff);
            }
            return Ok(Some(u32::from_le_bytes(value)));
        }
        instance.flash.write(memory, offset, access.io_data as u8, anyos_std::sys::uptime_ms());
        Ok(None)
    })?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chip() -> (Flash, Vec<u8>) {
        (Flash::new("/a.nvram", 0xffc0_0000, 2 * BLOCK), alloc::vec![0xaa; 2 * BLOCK])
    }

    /// What OVMF does to tell flash from memory and from a read-only chip.
    #[test]
    fn the_firmware_recognizes_the_chip() {
        let (mut flash, mut memory) = chip();
        let before = memory.clone();
        flash.write(&mut memory, 5, CLEAR_STATUS, 0);
        assert_eq!(memory[5], 0xaa);
        flash.write(&mut memory, 5, READ_STATUS, 0);
        assert_eq!(memory[5], 0);
        flash.write(&mut memory, 5, 0xff, 0);
        assert_eq!(memory, before);
        assert_eq!(flash.take(&memory, 10_000, true), None);
    }

    #[test]
    fn settings_reach_the_file_after_a_pause() {
        let (mut flash, mut memory) = chip();
        flash.write(&mut memory, BLOCK + 9, ERASE, 100);
        flash.write(&mut memory, BLOCK + 9, CONFIRM, 100);
        assert_eq!(memory[BLOCK - 1], 0xaa);
        assert!(memory[BLOCK..].iter().all(|b| *b == 0xff));
        flash.write(&mut memory, BLOCK, PROGRAM, 200);
        flash.write(&mut memory, BLOCK, READ_STATUS, 200);
        assert_eq!(memory[BLOCK], READ_STATUS);
        flash.write(&mut memory, BLOCK, READ_STATUS, 200);
        assert_eq!(memory[BLOCK], READY);
        assert_eq!(flash.take(&memory, 300, false), None);
        let saved = flash.take(&memory, 800, false).unwrap();
        assert_eq!(saved[BLOCK], READ_STATUS);
        assert_eq!(flash.take(&memory, 9000, true), None);
    }

    #[test]
    fn wrong_commands_change_nothing() {
        let (mut flash, mut memory) = chip();
        let before = memory.clone();
        for (offset, value) in [(0, ERASE), (0, 1), (0, PROGRAM), (2 * BLOCK, 0), (usize::MAX, PROGRAM), (3, 0x99)] {
            flash.write(&mut memory, offset, value, 1);
        }
        assert_eq!(memory, before);
        flash.write(&mut memory, 0, READ_STATUS, 1);
        assert_eq!(memory[0], READY | MISTAKE);
    }
}
