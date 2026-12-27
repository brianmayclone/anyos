//! Read both ELF classes into a common segment description. The file stays
//! intact, including the original program headers seen by ld.so via AT_PHDR.
use super::{elf_class, is_elf, Elf64Header, Elf64Phdr, ELFCLASS32, ELFCLASS64};

#[cfg(target_arch = "aarch64")]
const EM_AARCH64: u16 = 183;

pub(super) struct Layout {
    pub i386: bool,
    pub kind: u16,
    pub entry: u64,
    pub offset: usize,
    pub stride: usize,
    pub count: usize,
}

impl Layout {
    pub fn parse(data: &[u8]) -> Result<Self, &'static str> {
        if !is_elf(data) || data.get(5) != Some(&1) {
            return Err("Not a little-endian ELF");
        }
        let layout = match elf_class(data) {
            ELFCLASS64 if data.len() >= core::mem::size_of::<Elf64Header>() => {
                let hdr = unsafe { &*data.as_ptr().cast::<Elf64Header>() };
                #[cfg(target_arch = "aarch64")]
                if hdr.e_machine != EM_AARCH64 {
                    return Err("Not a program for ARM64");
                }
                Self {
                    i386: false,
                    kind: hdr.e_type,
                    entry: hdr.e_entry,
                    offset: hdr.e_phoff as usize,
                    stride: hdr.e_phentsize as usize,
                    count: hdr.e_phnum as usize,
                }
            }
            ELFCLASS32 if cfg!(target_arch = "x86_64") && data.len() >= 52 => {
                let word = |n: usize| u16::from_le_bytes([data[n], data[n + 1]]);
                if word(18) != 3
                    || !matches!(word(16), 2 | 3)
                    || word(40) != 52
                    || data[6] != 1
                    || field(data, 20) != 1
                {
                    return Err("Invalid i386 executable");
                }
                Self {
                    i386: true,
                    kind: word(16),
                    entry: field(data, 24),
                    offset: field(data, 28) as usize,
                    stride: word(42) as usize,
                    count: word(44) as usize,
                }
            }
            _ => return Err("Invalid ELF header"),
        };
        let minimum = if layout.i386 {
            32
        } else {
            core::mem::size_of::<Elf64Phdr>()
        };
        if layout.stride < minimum || layout.count == 0 || layout.table_size() > 65536 {
            return Err("Invalid ELF program header table");
        }
        Ok(layout)
    }

    pub fn table_size(&self) -> usize {
        // Both fields come from unsigned 16-bit integers.
        self.stride * self.count
    }

    pub fn segments<'a>(&'a self, table: &'a [u8]) -> impl Iterator<Item = Elf64Phdr> + 'a {
        table.chunks_exact(self.stride).map(|p| {
            if self.i386 {
                Elf64Phdr {
                    p_type: field(p, 0) as u32,
                    p_flags: field(p, 24) as u32,
                    p_offset: field(p, 4),
                    p_vaddr: field(p, 8),
                    p_paddr: field(p, 12),
                    p_filesz: field(p, 16),
                    p_memsz: field(p, 20),
                    p_align: field(p, 28),
                }
            } else {
                // Packed integer fields, with the size checked in parse.
                unsafe { p.as_ptr().cast::<Elf64Phdr>().read_unaligned() }
            }
        })
    }
}

fn field(data: &[u8], offset: usize) -> u64 {
    u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap()) as u64
}
