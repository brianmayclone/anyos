// SPDX-License-Identifier: MIT
//! The function table of a 64-bit Windows image: how to get from a place in a function
//! back to its caller, and which handler for exceptions belongs to that place. After
//! "x64 exception handling" in the documentation of Microsoft's compiler.
//!
//! Only calculates, so the same code runs in host tests. `read` fetches eight bytes at
//! an address or says that nothing is there. Tables and stack may be broken: then there
//! is no answer.
//!
//! An instruction in the epilogue of a function counts as one of its body. A return
//! address is never there, and what fails there has a broken stack anyway.

pub type Read<'a> = &'a dyn Fn(u64) -> Option<u64>;

const RSP: usize = 4;

/// In the order of the numbers that the processor gives them. Stubs know the places.
#[repr(C, align(16))]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Registers {
    pub general: [u64; 16],
    pub rip: u64,
    pub flags: u64,
    pub wide: [[u64; 2]; 16],
}
impl Registers {
    pub const EMPTY: Self = Self { general: [0; 16], rip: 0, flags: 0, wide: [[0; 2]; 16] };
    pub fn rsp(&self) -> u64 {
        self.general[RSP]
    }
}

/// A function or a part of one. All numbers are relative to the image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Function {
    /// Address of its entry in the table
    pub entry: u64,
    pub begin: u32,
    pub end: u32,
    info: u32,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Handler {
    pub routine: u64,
    pub data: u64,
    /// It wants to be asked about exceptions.
    pub asks: bool,
    /// It wants to clean up when its function is left.
    pub cleans: bool,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    /// The frame by which handlers know this call of the function
    pub frame: u64,
    pub function: Option<Function>,
    pub handler: Option<Handler>,
}

fn u32_at(read: Read, at: u64) -> Option<u32> {
    read(at).map(|v| v as u32)
}
fn function(read: Read, entry: u64) -> Option<Function> {
    let both = read(entry)?;
    Some(Function { entry, begin: both as u32, end: (both >> 32) as u32, info: u32_at(read, entry + 8)? })
}

/// The entry for an address. `Some(None)`: a function without one, which changes nothing
/// but the return address on the stack.
fn find(read: Read, base: u64, rip: u64) -> Option<Option<Function>> {
    let header = base + u64::from(u32_at(read, base + 60)?);
    let both = read(header + 24 + 112 + 3 * 8)?;
    let (table, count) = (base + (both & 0xffff_ffff), (both >> 32) / 12);
    let at = u32::try_from(rip.checked_sub(base)?).ok()?;
    let (mut low, mut high) = (0, count);
    while low < high {
        let middle = (low + high) / 2;
        let f = function(read, table + middle * 12)?;
        if at < f.begin {
            high = middle;
        } else if at >= f.end {
            low = middle + 1;
        } else {
            // The entry may lead to the one of another part.
            return Some(Some(if f.info & 1 != 0 { function(read, base + u64::from(f.info & !1))? } else { f }));
        }
    }
    Some(None)
}

/// From the place in `r` to the caller, whose registers are in `r` then
pub fn step(read: Read, base: u64, r: &mut Registers) -> Option<Step> {
    let mut n = *r;
    let first = find(read, base, r.rip)?;
    let mut result = Step { frame: r.rsp(), function: first, handler: None };
    let mut part = first;
    let mut whole = false;
    // A part of a function can build on others.
    for _ in 0..32 {
        let Some(f) = part else { break };
        let info = base + u64::from(f.info);
        let head = read(info)?;
        let [about, prologue, count, frame] = (head as u32).to_le_bytes();
        let (version, kind) = (about & 7, about >> 3);
        if !matches!(version, 1 | 2) {
            return None;
        }
        // Code of the prologue that has not run yet changed nothing.
        let passed = if whole { 255 } else { (r.rip - base - u64::from(f.begin)).min(255) as u8 };
        let inside = !whole && passed < prologue;
        let code = |i: u8| read(info + 4 + u64::from(i) * 2).map(|v| v as u16);
        let register = usize::from(frame & 15);
        // Kept until the code that set it is undone
        let pointer = n.general[register].wrapping_sub(u64::from(frame >> 4) * 16);
        if register != 0 && !whole {
            let set = |i: u8| code(i).is_some_and(|c| c >> 8 & 15 == 3 && c as u8 <= passed);
            if !inside || (0..count).any(set) {
                result.frame = pointer;
            }
        }
        let mut i = 0;
        while i < count {
            let [offset, op] = code(i)?.to_le_bytes();
            let (op, value) = (op & 15, op >> 4);
            let wide = |at: u8| Some(u64::from(code(at)?) | u64::from(code(at + 1)?) << 16);
            let size = match (op, value) {
                (1, 0) | (4, _) | (8, _) => 2,
                (1, 1) | (5, _) | (9, _) => 3,
                (0 | 2 | 3 | 6 | 10, _) => 1,
                (7, _) => 2,
                _ => return None,
            };
            if size > count - i {
                return None;
            }
            if offset <= passed {
                let sp = n.rsp();
                let own = if register != 0 { pointer } else { sp };
                let to = usize::from(value);
                match op {
                    // A register was pushed.
                    0 => {
                        n.general[RSP] = sp.wrapping_add(8);
                        n.general[to] = read(sp)?;
                    }
                    1 if value == 0 => n.general[RSP] = sp.wrapping_add(u64::from(code(i + 1)?) * 8),
                    1 => n.general[RSP] = sp.wrapping_add(wide(i + 1)?),
                    2 => n.general[RSP] = sp.wrapping_add(u64::from(value) * 8 + 8),
                    3 => n.general[RSP] = pointer,
                    4 => n.general[to] = read(own.wrapping_add(u64::from(code(i + 1)?) * 8))?,
                    5 => n.general[to] = read(own.wrapping_add(wide(i + 1)?))?,
                    8 | 9 => {
                        let far = if op == 8 { u64::from(code(i + 1)?) * 16 } else { wide(i + 1)? };
                        let at = own.wrapping_add(far);
                        n.wide[to] = [read(at)?, read(at.wrapping_add(8))?];
                    }
                    // The frame of an interrupt, which no driver has of its own
                    10 => return None,
                    _ => {}
                }
            }
            i += size;
        }
        let after = info + 4 + (u64::from(count) + 1) / 2 * 4;
        if kind & 4 != 0 {
            part = Some(function(read, after)?);
            whole = true;
            continue;
        }
        if kind & 3 != 0 && !inside {
            let routine = base + u64::from(u32_at(read, after)?);
            result.handler =
                Some(Handler { routine, data: after + 4, asks: kind & 1 != 0, cleans: kind & 2 != 0 });
        }
        part = None;
    }
    if part.is_some() {
        return None;
    }
    let sp = n.rsp();
    n.rip = read(sp)?;
    n.general[RSP] = sp.wrapping_add(8);
    // The stack only gets shorter.
    if n.rsp() <= r.rsp() {
        return None;
    }
    *r = n;
    Some(result)
}

/// One `__try` around code of a function
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scope {
    pub begin: u32,
    pub end: u32,
    /// The filter, 1 for one that takes everything, or the code of `__finally`
    pub handler: u32,
    /// The code of `__except`, or zero for `__finally`
    pub target: u32,
}
impl Scope {
    pub fn has(&self, at: u32) -> bool {
        (self.begin..self.end).contains(&at)
    }
}
/// The table that the compiler leaves for `__C_specific_handler`, from inside to outside
pub fn scope(read: Read, data: u64, i: u32) -> Option<Scope> {
    if i >= u32_at(read, data)? {
        return None;
    }
    let at = data + 4 + u64::from(i) * 16;
    let (a, b) = (read(at)?, read(at + 8)?);
    Some(Scope { begin: a as u32, end: (a >> 32) as u32, handler: b as u32, target: (b >> 32) as u32 })
}
