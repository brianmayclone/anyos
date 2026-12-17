//! Frame-pointer unwinding for the two user ABIs supported by x86_64.
//! The reader must never fault in memory while handling another fault.

pub(super) fn walk(
    cs: u64,
    bp: u64,
    mut read: impl FnMut(u64, u64) -> Option<(u64, u64)>,
) -> ([u64; 16], u32) {
    let mut frames = [0; 16];
    let (mut bp, word, limit) = match cs {
        0x1b => (bp & 0xffff_ffff, 4, 1u64 << 32),
        0x2b => (bp, 8, 1u64 << 47),
        _ => return (frames, 0),
    };
    let mut count = 0;
    for slot in &mut frames {
        if bp < 4096 || bp > limit - 2 * word || bp % word != 0 {
            break;
        }
        let Some((next, address)) = read(bp, word) else {
            break;
        };
        if address < 4096 || address >= limit {
            break;
        }
        *slot = address;
        count += 1;
        if next < bp + 2 * word {
            break;
        }
        bp = next;
    }
    (frames, count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compat_uses_ebp_and_four_byte_slots() {
        let (frames, n) = walk(0x1b, 0x1234_0000_0000_2ffc, |bp, word| {
            assert_eq!(word, 4);
            match bp {
                0x2ffc => Some((0x3014, 0x5200)),
                0x3014 => Some((0x3014, 0x6100)),
                _ => panic!(),
            }
        });
        assert_eq!(n, 2);
        assert_eq!(&frames[..2], &[0x5200, 0x6100]);
    }

    #[test]
    fn native_stops_at_missing_or_non_user_word() {
        let base = 0x7fff_0000_0000;
        assert_eq!(
            walk(0x2b, base, |bp, word| {
                assert_eq!(word, 8);
                (bp == base).then_some((base + 32, base - 16))
            })
            .1,
            1
        );
        assert_eq!(walk(0x2b, base, |_, _| Some((0, 1 << 47))).1, 0);
        assert_eq!(walk(0x2b, base, |bp, _| Some((bp + 16, bp))).1, 16);
    }

    #[test]
    fn invalid_frame_never_calls_reader() {
        for (cs, bp) in [
            (0x1b, 0xffff_fffc),
            (0x2b, 0x4004),
            (0x08, 0x3000),
            (0x2b, u64::MAX),
        ] {
            assert_eq!(walk(cs, bp, |_, _| panic!()).1, 0);
        }
    }
}
