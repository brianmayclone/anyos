//! What a file without a known ending holds.

/// So much of the start of a file is needed.
pub const HEAD: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Content {
    /// A program for anyOS
    Program,
    LinuxProgram,
    MacProgram,
    Other,
}

/// Data must never be started: the loader takes any bytes that are not an ELF
/// image as a flat program.
pub fn of(head: &[u8]) -> Content {
    if head.starts_with(b"\x7fELF") {
        return if linux(head) { Content::LinuxProgram } else { Content::Program };
    }
    match head {
        // The rule of the kernel for flat programs, see task/loader/flat.rs
        [0x50, 0x48 | 0x80.., ..] if head[..head.len().min(512)].contains(&0) => Content::Program,
        [0xCF | 0xCE, 0xFA, 0xED, 0xFE, ..] => Content::MacProgram,
        // Java classes begin like programs for several processors. Their
        // version follows, which is larger than any number of processors.
        [0xCA, 0xFE, 0xBA, 0xBE, 0, 0, 0, 1..=8, ..] => Content::MacProgram,
        _ => Content::Other,
    }
}

/// Programs for anyOS name no dynamic linker and carry no notes.
fn linux(head: &[u8]) -> bool {
    const INTERP: u32 = 3;
    const NOTE: u32 = 4;
    // AppImage marks itself, other systems name themselves.
    if head.get(8..10) == Some(b"AI") || head.get(7) == Some(&3) {
        return true;
    }
    let number = |at: usize, size: usize| {
        let bytes = head.get(at..at.checked_add(size)?)?;
        Some(bytes.iter().rev().fold(0usize, |n, &b| n << 8 | b as usize))
    };
    // anyOS programs are for x86 only. LXE explains what others are.
    if number(18, 2).is_some_and(|machine| !matches!(machine, 0 | 3 | 62)) {
        return true;
    }
    let table = || match head.get(4)? {
        1 => Some((number(28, 4)?, number(42, 2)?, number(44, 2)?)),
        2 => Some((number(32, 8)?, number(54, 2)?, number(56, 2)?)),
        _ => None,
    };
    let Some((start, size, count)) = table() else { return false };
    (0..count)
        .map_while(|i| number(start.checked_add(i.checked_mul(size)?)?, 4))
        .any(|kind| kind as u32 == INTERP || kind as u32 == NOTE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    fn elf(kinds: &[u32]) -> Vec<u8> {
        let mut file = Vec::from([0u8; 64]);
        file[..5].copy_from_slice(b"\x7fELF\x02");
        file[32] = 64;
        file[54] = 56;
        file[56] = kinds.len() as u8;
        for kind in kinds {
            let mut entry = [0u8; 56];
            entry[..4].copy_from_slice(&kind.to_le_bytes());
            file.extend_from_slice(&entry);
        }
        file
    }

    #[test]
    fn programs() {
        assert_eq!(of(&elf(&[1, 1, 1])), Content::Program);
        assert_eq!(of(&elf(&[6, 3, 1])), Content::LinuxProgram);
        assert_eq!(of(&elf(&[1, 1, 1, 1, 4])), Content::LinuxProgram);
        let mut image = elf(&[1]);
        image[8..11].copy_from_slice(b"AI\x02");
        assert_eq!(of(&image), Content::LinuxProgram);
        for (machine, content) in [(3, Content::Program), (62, Content::Program), (183, Content::LinuxProgram)] {
            let mut other = elf(&[1]);
            other[18] = machine;
            assert_eq!(of(&other), content);
        }
        assert_eq!(of(&[0x50, 0xE8, 0, 0]), Content::Program);
        assert_eq!(of(&[0xCF, 0xFA, 0xED, 0xFE, 7]), Content::MacProgram);
        assert_eq!(of(&[0xCA, 0xFE, 0xBA, 0xBE, 0, 0, 0, 2]), Content::MacProgram);
    }

    #[test]
    fn data() {
        for data in [&b""[..], b"PK\x03\x04", b"Plain text", b"P", b"\x7fEL", &[0xCA, 0xFE, 0xBA, 0xBE, 0, 0, 0, 61]] {
            assert_eq!(of(data), Content::Other);
        }
        // Broken headers must not lead outside of the file.
        let mut broken = elf(&[1]);
        broken[32..40].fill(0xFF);
        broken[56] = 0xFF;
        assert_eq!(of(&broken), Content::Program);
        assert_eq!(of(b"\x7fELF"), Content::Program);
    }

    #[test]
    #[ignore = "needs a Linux computer"]
    fn a_real_linux_program() {
        let file = std::fs::read("/bin/true").unwrap();
        assert_eq!(of(&file[..HEAD]), Content::LinuxProgram);
    }
}
