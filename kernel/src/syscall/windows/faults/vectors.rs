// How Windows names the exceptions of an x86 processor, a part of faults.rs.
// Also for programs in the translator, which reports them the same way.

/// Exception code, distance from the reported to the saved instruction,
/// number of parameters and the parameters.
type Description = (u32, u64, u32, [u64; 2]);

fn describe(vector: u64, error: u64, address: u64) -> Option<Description> {
    Some(match vector {
        0 => (0xc0000094, 0, 0, [0; 2]),
        1 => (0x80000004, 0, 0, [0; 2]),
        3 => (0x80000003, 1, 1, [0; 2]),
        6 => (0xc000001d, 0, 0, [0; 2]),
        13 => (ACCESS_VIOLATION, 0, 2, [0, u64::MAX]),
        14 => {
            let access = if error & 16 != 0 { 8 } else { error >> 1 & 1 };
            (ACCESS_VIOLATION, 0, 2, [access, address])
        }
        // The dispatcher finds the cause in the saved floating-point state.
        16 => (0xc0000090, 0, 0, [0; 2]),
        17 => (0x80000002, 0, 0, [0; 2]),
        19 => (0xc00002b5, 0, 2, [0; 2]),
        _ => return None,
    })
}

/// What KiUserExceptionDispatcher of x64 finds on the stack: RIP, RFLAGS and
/// RSP of the program, the code, the number of parameters and two of them.
#[inline(always)]
fn packet(values: [u64; 8]) -> [u8; 64] {
    let mut packet = [0u8; 64];
    for (slot, value) in packet.chunks_exact_mut(8).zip(values) {
        slot.copy_from_slice(&value.to_le_bytes());
    }
    packet
}
