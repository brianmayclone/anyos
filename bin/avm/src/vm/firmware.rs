//! SeaBIOS uses the fw_cfg PIO interface to discover CPU topology and
//! retrieve option ROMs. DMA and writable channels are deliberately absent.
use super::{exit_reason, VmExitInfo};
use alloc::vec::Vec;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Firmware {
    entries: Vec<(u16, Vec<u8>)>,
    selector: u16,
    offset: usize,
}

impl Firmware {
    /// `extra` are further files with their names.
    pub(super) fn new(cpus: u32, memory_mb: u32, video: Vec<u8>, extra: Vec<(&str, Vec<u8>)>) -> Self {
        let mut fw = Self::default();
        for (key, value) in [
            (0, b"QEMU".to_vec()),
            (1, 1u32.to_le_bytes().to_vec()),
            (3, ((memory_mb as u64) << 20).to_le_bytes().to_vec()),
            (5, (cpus as u16).to_le_bytes().to_vec()),
            (0xf, (cpus as u16).to_le_bytes().to_vec()),
        ] {
            fw.entries.push((key, value));
        }
        let mut directory = alloc::vec![0;4];
        let mut count = 0u32;
        for (name, data) in [
            ("etc/show-boot-menu", 0u32.to_le_bytes().to_vec()),
            // The BIOS looks for the numbers of the graphics card, see `pci.rs`.
            ("pci1234,1111.rom", video.clone()),
            ("pci1af4,1050.rom", video),
        ]
        .into_iter()
        .chain(extra)
        {
            if data.is_empty() {
                continue;
            }
            let key = 0x20 + count as u16;
            let mut entry = [0; 64];
            entry[..4].copy_from_slice(&(data.len() as u32).to_be_bytes());
            entry[4..6].copy_from_slice(&key.to_be_bytes());
            entry[8..8 + name.len()].copy_from_slice(name.as_bytes());
            directory.extend_from_slice(&entry);
            fw.entries.push((key, data));
            count += 1;
        }
        directory[0..4].copy_from_slice(&count.to_be_bytes());
        fw.entries.push((0x19, directory));
        fw
    }

    fn next_byte(&mut self) -> u8 {
        let data = self
            .entries
            .iter()
            .find(|(k, _)| *k == self.selector)
            .map(|(_, data)| data);
        let value = data
            .and_then(|data| data.get(self.offset))
            .copied()
            .unwrap_or(0);
        self.offset = self.offset.saturating_add(1);
        value
    }

    #[cfg(not(target_os = "linux"))]
    pub(super) fn handle(
        instance: &mut super::VmInstance,
        vcpu: &libavm::AvmVcpu,
        exit: &VmExitInfo,
    ) -> Result<bool, super::VmError> {
        if instance.firmware.entries.is_empty()
            || exit.reason != exit_reason::IO_INSTRUCTION
            || !matches!(exit.io_port, 0x510 | 0x511)
        {
            return Ok(false);
        }
        if exit.is_read == 0 {
            if exit.io_port == 0x510 {
                instance.firmware.selector = exit.io_data as u16;
                instance.firmware.offset = 0;
            }
        } else if let Some(io) = super::io_string_info(exit) {
            let mut regs = vcpu
                .regs()
                .map_err(|_| super::VmError::BackendUnavailable("cannot read CPU state"))?;
            let sregs = vcpu
                .sregs()
                .map_err(|_| super::VmError::BackendUnavailable("cannot read CPU state"))?;
            let n = if io.rep {
                super::address_register_value(regs.rcx, io.address_size)
            } else {
                1
            };
            let count = n.min(4096);
            let mut index = super::address_register_value(regs.rdi, io.address_size);
            let mut data = [0u8; 4096];
            for v in &mut data[..count as usize] {
                *v = instance.firmware.next_byte();
            }
            if count != 0 {
                if sregs.rflags & (1 << 10) != 0 {
                    return Err(super::VmError::InvalidState(
                        "unsupported reverse firmware copy",
                    ));
                }
                super::write_guest_bytes(
                    instance,
                    vcpu,
                    sregs.es_base.wrapping_add(index),
                    &data[..count as usize],
                )?;
                index = index.wrapping_add(count);
            }
            regs.rdi = super::update_address_register(regs.rdi, io.address_size, index);
            if io.rep {
                regs.rcx = super::update_address_register(regs.rcx, io.address_size, n - count);
            }
            vcpu.set_regs(&regs)
                .map_err(|_| super::VmError::BackendUnavailable("cannot update CPU state"))?;
            if count < n {
                return Ok(true);
            }
        } else {
            super::write_io_read_value(
                vcpu,
                exit.access_size,
                instance.firmware.next_byte() as u32,
            )?;
        }
        super::advance_guest_rip(vcpu, exit.instruction_len)?;
        Ok(true)
    }
}

/// Where UEFI looks for a system first. It moves these entries to the front of
/// its own list and keeps their order there, so an installed boot program on the
/// disk wins over the general entry. A BIOS reads the order from the clock chip.
pub(super) fn boot_order(iso_first: bool, virtio: bool) -> (&'static str, Vec<u8>) {
    const DVD: &str = "/pci@i0cf8/ide@1,1/drive@1/disk@0";
    let disk = if virtio { "/pci@i0cf8/scsi@8/disk@0,0" } else { "/pci@i0cf8/ide@1,1/drive@0/disk@0" };
    let order = if iso_first { [DVD, disk] } else { [disk, DVD] };
    ("bootorder", alloc::format!("{}\n{}\0", order[0], order[1]).into_bytes())
}

#[test]
fn the_boot_order_ends_with_a_zero() {
    let order = String::from_utf8(boot_order(true, false).1).unwrap();
    assert_eq!(order, "/pci@i0cf8/ide@1,1/drive@1/disk@0\n/pci@i0cf8/ide@1,1/drive@0/disk@0\0");
    assert!(boot_order(false, true).1.starts_with(b"/pci@i0cf8/scsi@8/disk@0,0\n/pci"));
    assert!(boot_order(false, false).1.starts_with(b"/pci@i0cf8/ide@1,1/drive@0"));
}

#[test]
fn files_have_big_endian_records() {
    let mut fw = Firmware::new(4, 512, alloc::vec![1, 2, 3], Vec::new());
    fw.selector = 0x19;
    let d: Vec<u8> = (0..132).map(|_| fw.next_byte()).collect();
    assert_eq!(&d[..4], &3u32.to_be_bytes());
    assert_eq!(&d[68..72], &3u32.to_be_bytes());
    assert_eq!(&d[72..74], &0x21u16.to_be_bytes());
}
