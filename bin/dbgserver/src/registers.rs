//! Registers in the order and size that GDB expects.

use anyos_std::{debug::DebugRegs, format, String, Vec};

const GENERAL: [&str; 17] = [
    "rax", "rbx", "rcx", "rdx", "rsi", "rdi", "rbp", "rsp", "r8", "r9", "r10", "r11", "r12", "r13",
    "r14", "r15", "rip",
];

/// Description of the registers for GDB.
pub fn description() -> String {
    let mut x = String::from(
        "<?xml version=\"1.0\"?><!DOCTYPE target SYSTEM \"gdb-target.dtd\"><target>\
         <architecture>i386:x86-64</architecture><osabi>GNU/Linux</osabi>\
         <feature name=\"org.gnu.gdb.i386.core\">",
    );
    let mut reg = |name: &str, bits: u32, kind: &str| {
        x.push_str(&format!("<reg name=\"{}\" bitsize=\"{}\" type=\"{}\"/>", name, bits, kind));
    };
    for name in GENERAL {
        let kind = match name {
            "rip" => "code_ptr",
            "rsp" | "rbp" => "data_ptr",
            _ => "int64",
        };
        reg(name, 64, kind);
    }
    for name in ["eflags", "cs", "ss", "ds", "es", "fs", "gs"] {
        reg(name, 32, "int32");
    }
    for i in 0..8 {
        reg(&format!("st{}", i), 80, "i387_ext");
    }
    for name in ["fctrl", "fstat", "ftag", "fiseg", "fioff", "foseg", "fooff", "fop"] {
        reg(name, 32, "int");
    }
    x.push_str(
        "</feature><feature name=\"org.gnu.gdb.i386.sse\">\
         <vector id=\"v4f\" type=\"ieee_single\" count=\"4\"/><vector id=\"v2d\" type=\"ieee_double\" count=\"2\"/>\
         <vector id=\"v16i8\" type=\"int8\" count=\"16\"/><vector id=\"v8i16\" type=\"int16\" count=\"8\"/>\
         <vector id=\"v4i32\" type=\"int32\" count=\"4\"/><vector id=\"v2i64\" type=\"int64\" count=\"2\"/>\
         <union id=\"vec128\"><field name=\"v4_float\" type=\"v4f\"/><field name=\"v2_double\" type=\"v2d\"/>\
         <field name=\"v16_int8\" type=\"v16i8\"/><field name=\"v8_int16\" type=\"v8i16\"/>\
         <field name=\"v4_int32\" type=\"v4i32\"/><field name=\"v2_int64\" type=\"v2i64\"/>\
         <field name=\"uint128\" type=\"uint128\"/></union>",
    );
    let mut reg = |name: &str, bits: u32, kind: &str| {
        x.push_str(&format!("<reg name=\"{}\" bitsize=\"{}\" type=\"{}\"/>", name, bits, kind));
    };
    for i in 0..16 {
        reg(&format!("xmm{}", i), 128, "vec128");
    }
    reg("mxcsr", 32, "int");
    x.push_str(
        "</feature><feature name=\"org.gnu.gdb.i386.linux\"><reg name=\"orig_rax\" bitsize=\"64\" type=\"int\"/></feature>\
         <feature name=\"org.gnu.gdb.i386.segments\"><reg name=\"fs_base\" bitsize=\"64\" type=\"int\"/>\
         <reg name=\"gs_base\" bitsize=\"64\" type=\"int\"/></feature></target>",
    );
    x
}

fn general(r: &mut DebugRegs) -> [&mut u64; 18] {
    [
        &mut r.rax, &mut r.rbx, &mut r.rcx, &mut r.rdx, &mut r.rsi, &mut r.rdi, &mut r.rbp,
        &mut r.rsp, &mut r.r8, &mut r.r9, &mut r.r10, &mut r.r11, &mut r.r12, &mut r.r13,
        &mut r.r14, &mut r.r15, &mut r.rip, &mut r.rflags,
    ]
}

/// Every register as its bytes, in the order of `description`.
pub fn all(mut regs: DebugRegs, fpu: &[u8; 512]) -> Vec<Vec<u8>> {
    let half = |at: usize| u16::from_le_bytes([fpu[at], fpu[at + 1]]) as u32;
    let word = |at: usize| u32::from_le_bytes([fpu[at], fpu[at + 1], fpu[at + 2], fpu[at + 3]]);
    let mut out: Vec<Vec<u8>> = general(&mut regs).iter().map(|r| r.to_le_bytes().to_vec()).collect();
    out[17].truncate(4);
    for selector in [regs.cs, regs.ss, 0, 0, 0, 0] {
        out.push((selector as u32).to_le_bytes().to_vec());
    }
    for i in 0..8 {
        out.push(fpu[32 + 16 * i..42 + 16 * i].to_vec());
    }
    // FXSAVE keeps one bit for each register in use, GDB wants two.
    let tag = (0..8).filter(|i| fpu[4] & 1 << i == 0).fold(0, |tag, i| tag | 3 << (2 * i));
    for value in [half(0), half(2), tag, half(12), word(8), half(20), word(16), half(6)] {
        out.push(value.to_le_bytes().to_vec());
    }
    for i in 0..16 {
        out.push(fpu[160 + 16 * i..176 + 16 * i].to_vec());
    }
    out.push(word(24).to_le_bytes().to_vec());
    // No system call is waiting to be restarted.
    out.push(u64::MAX.to_le_bytes().to_vec());
    out.push(regs.fs_base.to_le_bytes().to_vec());
    out.push(regs.gs_base.to_le_bytes().to_vec());
    out
}

/// Set register `number`. False if it cannot be changed.
pub fn set(regs: &mut DebugRegs, fpu: &mut [u8; 512], number: usize, data: &[u8]) -> bool {
    let mut put = |at: usize, size: usize| {
        fpu[at..at + size].copy_from_slice(&data[..size]);
        true
    };
    match (number, data.len()) {
        (0..=16, 8) | (17, 4) => {
            let mut value = [0; 8];
            value[..data.len()].copy_from_slice(data);
            *general(regs)[number] = u64::from_le_bytes(value);
            true
        }
        (24..=31, 10) => put(32 + 16 * (number - 24), 10),
        (32, 4) => put(0, 2),
        (33, 4) => put(2, 2),
        (34, 4) => {
            let tag = u16::from_le_bytes([data[0], data[1]]);
            fpu[4] = (0..8).filter(|i| tag >> (2 * i) & 3 != 3).fold(0, |tag, i| tag | 1 << i);
            true
        }
        (40..=55, 16) => put(160 + 16 * (number - 40), 16),
        (56, 4) => put(24, 4),
        // Segments, the last x87 instruction and the interrupted system call
        // do not matter to a program. GDB writes them back unchanged.
        (18..=23 | 35..=39 | 57..=59, _) => true,
        _ => false,
    }
}

/// Set all registers from a `G` packet.
pub fn set_all(regs: &mut DebugRegs, fpu: &mut [u8; 512], mut data: &[u8]) -> bool {
    let sizes = all(*regs, fpu);
    sizes.iter().enumerate().all(|(i, old)| {
        let Some((value, rest)) = data.split_at_checked(old.len()) else { return false };
        data = rest;
        set(regs, fpu, i, value)
    })
}
