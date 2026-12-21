// SPDX-License-Identifier: MIT
//! PCI identity labels a family, not a SKU. Select code only after checking
//! the independent GC version from IP discovery on the queue owner's GPU.
//! GC revisions are not LLVM processor suffixes (e.g. Navi 32 is GC 11.0.3
//! but LLVM gfx1101). See tests/graphics/amd.md for the mapping and checks.

pub(crate) struct Family {
    pub name: &'static str,
    gc: (u8, u8, u8),
    isa: Isa,
}

#[derive(Clone, Copy)]
enum Isa {
    Rdna1,
    Rdna4,
    Rdna2,
    Navi31Or33,
    Navi32OrPhoenix,
    Rdna35,
}

pub(crate) fn family(id: u16) -> Option<Family> {
    use Isa::*;
    let (chip, gc, isa) = match id {
        0x731f => ("AMD Navi 10 firmware", (10, 1, 0), Rdna1),
        0x7360 => ("AMD Navi 12 firmware", (10, 1, 2), Rdna1),
        0x7340 => ("AMD Navi 14 firmware", (10, 1, 1), Rdna1),
        0x73a5 | 0x73af | 0x73bf => ("AMD Navi 21 firmware", (10, 3, 0), Rdna2),
        0x73df => ("AMD Navi 22 firmware", (10, 3, 2), Rdna2),
        0x73ef | 0x73ff => ("AMD Navi 23 firmware", (10, 3, 4), Rdna2),
        0x7424 | 0x743f => ("AMD Navi 24 firmware", (10, 3, 5), Rdna2),
        0x1681 => ("AMD Rembrandt firmware", (10, 3, 3), Rdna2),
        0x164e => ("AMD Raphael firmware", (10, 3, 6), Rdna2),
        0x13c0 => ("AMD Granite Ridge firmware", (10, 3, 6), Rdna2),
        0x744c => ("AMD Navi 31 firmware", (11, 0, 0), Navi31Or33),
        0x747e => ("AMD Navi 32 firmware", (11, 0, 3), Navi32OrPhoenix),
        0x73f0 | 0x7480 | 0x7483 => ("AMD Navi 33 firmware", (11, 0, 2), Navi31Or33),
        0x15bf => ("AMD Phoenix firmware", (11, 0, 1), Navi32OrPhoenix),
        0x15c8 => ("AMD Phoenix 2 firmware", (11, 0, 4), Navi32OrPhoenix),
        0x150e => ("AMD Strix Point firmware", (11, 5, 0), Rdna35),
        0x1586 => ("AMD Strix Halo firmware", (11, 5, 1), Rdna35),
        0x1114 => ("AMD Krackan firmware", (11, 5, 2), Rdna35),
        0x7590 => ("AMD Navi 44 firmware", (12, 0, 0), Rdna4),
        0x7550 => ("AMD Navi 48 firmware", (12, 0, 1), Rdna4),
        _ => return None,
    };
    Some(Family {
        name: chip,
        gc,
        isa,
    })
}

pub(super) struct Programs {
    pub gemv: &'static [u8],
    pub grid: &'static [u8],
    pub glass: &'static [u8],
}

pub(super) fn programs(binding: super::Binding) -> Option<Programs> {
    let pci = binding.adapter.pci_id;
    let chip = family((pci >> 16) as u16)?;
    if pci as u16 != 0x1002 || chip.gc != binding.gfx {
        return None;
    }

    // codegen.py recompiles each individual processor and checks that
    // siblings grouped here produce identical descriptors and machine code.
    macro_rules! images {
        ($isa:literal) => {
            Programs {
                gemv: include_bytes!(concat!("gemv.", $isa)),
                grid: include_bytes!(concat!("grid.", $isa)),
                glass: include_bytes!(concat!("glass.", $isa)),
            }
        };
    }
    Some(match chip.isa {
        Isa::Rdna1 => images!("gfx1010"),
        Isa::Rdna4 => images!("gfx1200"),
        Isa::Rdna2 => images!("gfx1036"),
        Isa::Navi31Or33 => images!("gfx1100"),
        Isa::Navi32OrPhoenix => images!("gfx1101"),
        Isa::Rdna35 => images!("gfx1150"),
    })
}
