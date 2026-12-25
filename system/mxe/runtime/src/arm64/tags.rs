//! ARM64 ignores the upper byte of an address, and programs keep marks there.
//! This processor refuses such an address: the instruction then runs alone with
//! the mark taken off its register, which gets it back afterwards.
use std::cell::Cell;

/// Registers of the machine in the order of their numbers.
const NUMBERED: [libc::c_int; 16] = [
    libc::REG_RAX, libc::REG_RCX, libc::REG_RDX, libc::REG_RBX, libc::REG_RSP, libc::REG_RBP, libc::REG_RSI, libc::REG_RDI,
    libc::REG_R8, libc::REG_R9, libc::REG_R10, libc::REG_R11, libc::REG_R12, libc::REG_R13, libc::REG_R14, libc::REG_R15,
];
const STEP: i64 = 0x100;
const PROTECTION: i64 = 13;
const DEBUG: i64 = 1;

/// The registers without their marks, and what they held.
type Taken = [Option<(libc::c_int, i64)>; 2];
thread_local!(static TAKEN: Cell<Taken> = const { Cell::new([None; 2]) });

pub fn without(address: u64) -> Option<u64> {
    (address >> 56 != 0 && address >> 47 & 0x1ff == 0).then_some(address << 8 >> 8)
}

/// The registers that the instruction makes its address from.
unsafe fn address_registers(mut at: *const u8) -> [Option<usize>; 2] {
    let mut next = || {
        let byte = at.read();
        at = at.add(1);
        byte
    };
    let mut byte = next();
    while matches!(byte, 0x66 | 0xf2 | 0xf3 | 0xf0 | 0x2e | 0x36 | 0x3e | 0x26 | 0x64 | 0x65) {
        byte = next();
    }
    let (mut base, mut index) = (0, 0);
    match byte {
        0xc5 => {
            next();
            next();
        }
        0xc4 | 0x62 => {
            let bits = !next();
            (index, base) = ((bits >> 6 & 1) as usize * 8, (bits >> 5 & 1) as usize * 8);
            next();
            if byte == 0x62 {
                next();
            }
            next();
        }
        _ => {
            if byte & 0xf0 == 0x40 {
                (index, base) = ((byte >> 1 & 1) as usize * 8, (byte & 1) as usize * 8);
                byte = next();
            }
            if byte == 0x0f && matches!(next(), 0x38 | 0x3a) {
                next();
            } else if matches!(byte, 0xa4..=0xa7 | 0xaa..=0xaf | 0x50..=0x5f | 0xc3) {
                return [None; 2];
            }
        }
    }
    let form = next();
    let (kind, low) = (form >> 6, (form & 7) as usize);
    if kind == 3 || (kind == 0 && low == 5) {
        return [None; 2];
    }
    if low != 4 {
        return [Some(base + low), None];
    }
    let more = next();
    let (i, b) = ((more >> 3 & 7) as usize + index, (more & 7) as usize);
    [(kind != 0 || b != 5).then_some(base + b), (i != 4).then_some(i)]
}

unsafe fn give_back(registers: &mut [i64; 23]) -> bool {
    let taken = TAKEN.take();
    for (register, value) in taken.into_iter().flatten() {
        let now = &mut registers[register as usize];
        // The instruction may have loaded something else into it.
        if without(value as u64) == Some(*now as u64) {
            *now = value;
        }
    }
    if taken[0].is_some() {
        registers[libc::REG_EFL as usize] &= !STEP;
    }
    taken[0].is_some()
}

/// Looks at a signal for a fault first. True if there was nothing but a mark.
pub unsafe fn handled(linux: libc::c_int, registers: &mut [i64; 23]) -> bool {
    let trap = registers[libc::REG_TRAPNO as usize];
    if give_back(registers) {
        // Otherwise the address is a bad one without its mark as well.
        return linux == libc::SIGTRAP && trap == DEBUG;
    }
    if linux != libc::SIGSEGV || trap != PROTECTION {
        return false;
    }
    let mut taken: Taken = [None; 2];
    let mut places = taken.iter_mut();
    let used = address_registers(registers[libc::REG_RIP as usize] as *const u8);
    for (n, number) in used.iter().enumerate() {
        let Some(number) = number.filter(|_| n == 0 || used[0] != used[1]) else { continue };
        let register = NUMBERED[number];
        let value = registers[register as usize];
        if let Some(plain) = without(value as u64) {
            *places.next().unwrap() = Some((register, value));
            registers[register as usize] = plain as i64;
        }
    }
    if taken[0].is_none() {
        return false;
    }
    TAKEN.set(taken);
    registers[libc::REG_EFL as usize] |= STEP;
    true
}
