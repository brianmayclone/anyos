//! Sector-aligned overwrites using the cluster runs of a bounded read plan.
//! Keep the mapping independent of the disk driver so fragmented and invalid
//! plans can be tested without touching a disk.

const SECTOR: u64 = 512;

pub(crate) fn write(
    runs: &[(u32, u32)],
    base: u64,
    offset: u64,
    bytes: &[u8],
    mut send: impl FnMut(u32, u32, &[u8]) -> bool,
) -> bool {
    let Some(relative) = offset.checked_sub(base) else {
        return false;
    };
    if relative % SECTOR != 0 || bytes.len() % SECTOR as usize != 0 {
        return false;
    }

    // The FAT walk can stop early at a broken link. Refuse a short mapping
    // before submitting even its valid prefix to the disk.
    let mut skip = relative / SECTOR;
    let mut left = bytes.len() as u64 / SECTOR;
    let mut mapped = 0u64;
    for &(lba, count) in runs {
        if count == 0 || lba.checked_add(count - 1).is_none() {
            return false;
        }
        mapped += u64::from(count);
    }
    if skip + left > mapped {
        return false;
    }

    let mut data = bytes;
    for &(lba, count) in runs {
        if left == 0 {
            break;
        }
        if skip >= u64::from(count) {
            skip -= u64::from(count);
            continue;
        }
        let n = left.min(u64::from(count) - skip);
        let (part, rest) = data.split_at((n * SECTOR) as usize);
        if !send(lba + skip as u32, n as u32, part) {
            return false;
        }
        data = rest;
        left -= n;
        skip = 0;
    }
    data.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fragmented_overwrite_above_four_gib() {
        let base = (1u64 << 32) + 4096;
        let runs = [(90, 8), (17, 8), (201, 8)];
        let mut bytes = [0; 8192];
        for (i, sector) in bytes.chunks_exact_mut(512).enumerate() {
            sector.fill(i as u8);
        }
        let mut sent = Vec::new();
        assert!(write(&runs, base, base + 512, &bytes, |lba, n, data| {
            sent.push((lba, n, data.len(), data[0], data[data.len() - 1]));
            true
        }));
        assert_eq!(
            sent,
            [
                (91, 7, 3584, 0, 6),
                (17, 8, 4096, 7, 14),
                (201, 1, 512, 15, 15)
            ]
        );
    }

    #[test]
    fn short_or_invalid_mapping_never_sends_a_prefix() {
        let data = [1; 1024];
        for (runs, offset) in [
            (&[(9, 1)][..], 4096),
            (&[(9, 2)][..], 4608),
            (&[(9, 2)][..], 4095),
            (&[(9, 3)][..], 4097),
            (&[(9, 1), (u32::MAX, 2)][..], 4096),
        ] {
            assert!(!write(runs, 4096, offset, &data, |_, _, _| panic!()));
        }
    }

    #[test]
    fn stops_at_first_failed_physical_run() {
        let mut sent = Vec::new();
        assert!(!write(
            &[(32, 2), (76, 1), (99, 2)],
            0,
            512,
            &[0; 2048],
            |lba, _, _| {
                sent.push(lba);
                lba != 76
            }
        ));
        assert_eq!(sent, [33, 76]);
    }
}
