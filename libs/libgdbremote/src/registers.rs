//! Registers in the order and size that GDB expects.

use anyos_std::{debug::DebugRegs, format, String, Vec};

/// Where a register is kept.
#[derive(Clone, Copy)]
enum Place {
    /// Index into `general`.
    General(usize),
    CodeSegment,
    StackSegment,
    /// Position and size in the FXSAVE area.
    Float(usize, usize),
    /// Which of the x87 registers are in use.
    Tag,
    ThreadBase,
    OtherBase,
    /// Of no meaning to a program.
    Fixed(u64),
}

struct Register {
    name: String,
    bytes: usize,
    kind: &'static str,
    place: Place,
}

/// The registers of 64-bit or 32-bit programs.
pub struct Registers {
    list: Vec<Register>,
    pub description: String,
}

/// GDB counts the first eight in the order of the processor for 32-bit
/// programs, and in its own order for 64-bit ones.
const WIDE: [&str; 18] = [
    "rax", "rbx", "rcx", "rdx", "rsi", "rdi", "rbp", "rsp", "r8", "r9", "r10", "r11", "r12", "r13",
    "r14", "r15", "rip", "eflags",
];
const NARROW: [(&str, usize); 10] = [
    ("eax", 0), ("ecx", 2), ("edx", 3), ("ebx", 1), ("esp", 7), ("ebp", 6), ("esi", 4), ("edi", 5),
    ("eip", 16), ("eflags", 17),
];

fn general(r: &mut DebugRegs) -> [&mut u64; 18] {
    [
        &mut r.rax, &mut r.rbx, &mut r.rcx, &mut r.rdx, &mut r.rsi, &mut r.rdi, &mut r.rbp,
        &mut r.rsp, &mut r.r8, &mut r.r9, &mut r.r10, &mut r.r11, &mut r.r12, &mut r.r13,
        &mut r.r14, &mut r.r15, &mut r.rip, &mut r.rflags,
    ]
}

/// Whether a thread with these registers runs 64-bit code.
pub fn is_wide(regs: &DebugRegs) -> bool {
    const USER_CODE_32: u64 = 0x1b;
    regs.cs != USER_CODE_32
}

impl Registers {
    /// Of a program in the Linux environment or a native one.
    pub fn new(wide: bool) -> Self {
        Self::build(wide, true)
    }

    /// Of a processor without an operating system in between.
    pub fn machine() -> Self {
        Self::build(true, false)
    }

    fn build(wide: bool, linux: bool) -> Self {
        let mut list = Vec::new();
        let mut add = |name: &str, bytes: usize, kind: &'static str, place: Place| {
            list.push(Register { name: String::from(name), bytes, kind, place });
        };
        let mut core = |name: &str, index: usize, size: usize| {
            let (size, kind) = match name {
                "eflags" => (4, "int32"),
                "rip" | "eip" => (size, "code_ptr"),
                "rsp" | "rbp" | "esp" | "ebp" => (size, "data_ptr"),
                _ => (size, if size == 8 { "int64" } else { "int32" }),
            };
            add(name, size, kind, Place::General(index));
        };
        if wide {
            WIDE.iter().enumerate().for_each(|(i, name)| core(name, i, 8));
        } else {
            NARROW.iter().for_each(|(name, i)| core(name, *i, 4));
        }
        add("cs", 4, "int32", Place::CodeSegment);
        add("ss", 4, "int32", Place::StackSegment);
        for name in ["ds", "es", "fs", "gs"] {
            add(name, 4, "int32", Place::Fixed(0));
        }
        for i in 0..8 {
            add(&format!("st{}", i), 10, "i387_ext", Place::Float(32 + 16 * i, 10));
        }
        add("fctrl", 4, "int", Place::Float(0, 2));
        add("fstat", 4, "int", Place::Float(2, 2));
        add("ftag", 4, "int", Place::Tag);
        for (name, at, size) in [("fiseg", 12, 2), ("fioff", 8, 4), ("foseg", 20, 2), ("fooff", 16, 4), ("fop", 6, 2)] {
            add(name, 4, "int", Place::Float(at, size));
        }
        let sse = list.len();
        let mut add = |name: &str, bytes: usize, kind: &'static str, place: Place| {
            list.push(Register { name: String::from(name), bytes, kind, place });
        };
        for i in 0..if wide { 16 } else { 8 } {
            add(&format!("xmm{}", i), 16, "vec128", Place::Float(160 + 16 * i, 16));
        }
        add("mxcsr", 4, "int", Place::Float(24, 4));
        // No system call is waiting to be restarted.
        let (origin, size) = if wide { ("orig_rax", 8) } else { ("orig_eax", 4) };
        if linux {
            add(origin, size, "int", Place::Fixed(u64::MAX));
        }
        if wide {
            add("fs_base", 8, "int", Place::ThreadBase);
            add("gs_base", 8, "int", Place::OtherBase);
        }
        let description = describe(&list, sse, wide, linux);
        Self { list, description }
    }

    /// Every register as its bytes, in the order of the description.
    pub fn all(&self, mut regs: DebugRegs, fpu: &[u8; 512]) -> Vec<Vec<u8>> {
        self.list.iter().map(|r| {
            let mut out = [0; 16];
            let mut put = |value: u64| out[..8].copy_from_slice(&value.to_le_bytes());
            match r.place {
                Place::General(i) => put(*general(&mut regs)[i]),
                Place::CodeSegment => put(regs.cs),
                Place::StackSegment => put(regs.ss),
                Place::ThreadBase => put(regs.fs_base),
                Place::OtherBase => put(regs.gs_base),
                Place::Fixed(value) => put(value),
                // FXSAVE keeps one bit for each register in use, GDB wants two.
                Place::Tag => put((0..8).filter(|i| fpu[4] & 1 << i == 0).fold(0, |tag, i| tag | 3 << (2 * i))),
                Place::Float(at, size) => out[..size].copy_from_slice(&fpu[at..at + size]),
            }
            out[..r.bytes].to_vec()
        }).collect()
    }

    /// Set register `number`. False if it cannot be changed.
    pub fn set(&self, regs: &mut DebugRegs, fpu: &mut [u8; 512], number: usize, data: &[u8]) -> bool {
        let Some(r) = self.list.get(number).filter(|r| r.bytes == data.len()) else { return false };
        match r.place {
            Place::General(i) => {
                let mut value = [0; 8];
                value[..data.len()].copy_from_slice(data);
                *general(regs)[i] = u64::from_le_bytes(value);
            }
            Place::Tag => {
                let tag = u16::from_le_bytes([data[0], data[1]]);
                fpu[4] = (0..8).filter(|i| tag >> (2 * i) & 3 != 3).fold(0, |tag, i| tag | 1 << i);
            }
            // Segments, the last x87 instruction and the interrupted system
            // call do not matter to a program. GDB writes them back unchanged.
            Place::Float(6..=23, _) => {}
            Place::Float(at, size) => fpu[at..at + size].copy_from_slice(&data[..size]),
            Place::ThreadBase | Place::OtherBase => {
                let Ok(value) = data.try_into().map(u64::from_le_bytes) else { return false };
                *(if matches!(r.place, Place::ThreadBase) { &mut regs.fs_base } else { &mut regs.gs_base }) = value;
            }
            _ => {}
        }
        true
    }

    /// Set all registers from a `G` packet.
    pub fn set_all(&self, regs: &mut DebugRegs, fpu: &mut [u8; 512], mut data: &[u8]) -> bool {
        self.list.iter().enumerate().all(|(i, r)| {
            let Some((value, rest)) = data.split_at_checked(r.bytes) else { return false };
            data = rest;
            self.set(regs, fpu, i, value)
        })
    }
}

/// Description of the registers for GDB. Those from `sse` to `mxcsr` and the
/// ones behind it belong to features of their own.
fn describe(list: &[Register], sse: usize, wide: bool, linux: bool) -> String {
    let mut x = format!(
        "<?xml version=\"1.0\"?><!DOCTYPE target SYSTEM \"gdb-target.dtd\"><target>\
         <architecture>{}</architecture><osabi>{}</osabi>\
         <feature name=\"org.gnu.gdb.i386.core\">",
        if wide { "i386:x86-64" } else { "i386" },
        if linux { "GNU/Linux" } else { "none" }
    );
    for (i, r) in list.iter().enumerate() {
        if i == sse {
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
        }
        match r.name.as_str() {
            "orig_rax" | "orig_eax" => x.push_str("</feature><feature name=\"org.gnu.gdb.i386.linux\">"),
            "fs_base" => x.push_str("</feature><feature name=\"org.gnu.gdb.i386.segments\">"),
            _ => {}
        }
        x.push_str(&format!("<reg name=\"{}\" bitsize=\"{}\" type=\"{}\"/>", r.name, r.bytes * 8, r.kind));
    }
    x.push_str("</feature></target>");
    x
}
