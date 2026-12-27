// SPDX-License-Identifier: MIT
//! Guards the start of acceleration. The disk notes an attempt before the GPU
//! gets its first job and forgets it once the system has run for a while. A
//! computer that froze meanwhile finds the note at its next start.

use super::super::firmware::Blitter;

/// Attempts in a row that may end without success.
const ATTEMPTS: u8 = 2;

/// The number of the attempt to note now, or None to stay with the CPU.
pub(crate) fn next(note: Option<&[u8]>) -> Option<u8> {
    let failed = match note {
        None | Some([]) => 0,
        Some([digit @ b'0'..=b'9', ..]) => digit - b'0',
        Some(_) => ATTEMPTS,
    };
    (failed < ATTEMPTS).then_some(failed + 1)
}

/// What the start menu asks for
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Wish {
    /// "Intel 2D acceleration test": may give the spare memory type a use
    Test,
    /// The pointer of the display engine, which no real computer has shown
    /// yet. One that stays invisible does not look like a failed start.
    Pointer,
    /// The usual start. No job has run on a real card yet, and the desktop
    /// gains little, so the picture stays as the firmware set it up.
    Nothing,
}

pub(crate) fn wish(params: &str) -> Wish {
    let mut wish = Wish::Nothing;
    for word in params.split_whitespace() {
        wish = match word {
            "gpu=intel2d" => Wish::Test,
            "gpu=pointer" => Wish::Pointer,
            "setup" => return Wish::Nothing,
            word if word.starts_with("gpu=") => return Wish::Nothing,
            _ => continue,
        };
    }
    wish
}

/// Pixels of the check below
const PROBE: u32 = 16;

/// Copies a few pixels in the first row and looks for them on the screen.
/// `read` and `write` have to reach the memory that the display reads, past
/// all caches. The row looks as before afterwards.
pub(crate) fn first_copy(
    blitter: &mut dyn Blitter,
    read: impl Fn(u32) -> u32,
    mut write: impl FnMut(u32, u32),
) -> bool {
    let old: [u32; 3 * PROBE as usize] = core::array::from_fn(|x| read(x as u32));
    let pixel = |x: u32| 0xff10_2030 + 0x0705_0b * x;
    (0..PROBE).for_each(|x| write(x, pixel(x)));
    let right = (0..PROBE).all(|x| read(x) == pixel(x))
        && blitter.copy(0, 0, 2 * PROBE, 0, PROBE, 1)
        && (0..PROBE).all(|x| read(2 * PROBE + x) == pixel(x))
        && (PROBE..2 * PROBE).all(|x| read(x) == old[x as usize]);
    (0..).zip(old).for_each(|(x, pixel)| write(x, pixel));
    right
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_starts_without_success_end_the_attempts() {
        assert_eq!(next(None), Some(1));
        assert_eq!(next(Some(b"")), Some(1));
        assert_eq!(next(Some(b"1\n")), Some(2));
        assert_eq!(next(Some(b"2\n")), None);
        assert_eq!(next(Some(b"9")), None);
        assert_eq!(next(Some(b"\0\0")), None);
    }
}
