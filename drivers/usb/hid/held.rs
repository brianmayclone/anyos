// SPDX-License-Identifier: MIT
//! Contributions of a single keyboard and a reference count across devices.
#[derive(Default)]
pub(crate) struct Keyboard {
    keys: [u8; 6],
    modifiers: u8,
}

pub(super) struct Held(pub(super) [u16; 256]);

impl Held {
    fn transition(&mut self, usage: u8, down: bool, emit: &mut impl FnMut(u8, bool)) {
        let count = &mut self.0[usage as usize];
        if down {
            *count = count.saturating_add(1);
            if *count == 1 {
                emit(usage, true);
            }
        } else if *count != 0 {
            *count -= 1;
            if *count == 0 {
                emit(usage, false);
            }
        }
    }

    pub(super) fn update(
        &mut self,
        kb: &mut Keyboard,
        report: &[u8],
        mut emit: impl FnMut(u8, bool),
    ) {
        // A short report or ErrorRollOver is not an all-keys-up event.
        let Some(report) = report.get(..8) else {
            return;
        };
        let keys = &report[2..];
        if report[1] != 0 || keys.iter().any(|k| matches!(*k,1..=3|224..=231)) {
            return;
        }
        for bit in 0..8 {
            let mask = 1 << bit;
            if (kb.modifiers ^ report[0]) & mask != 0 {
                self.transition(224 + bit, report[0] & mask != 0, &mut emit);
            }
        }
        kb.modifiers = report[0];
        for (i, &key) in kb.keys.iter().enumerate() {
            if key != 0 && !kb.keys[..i].contains(&key) && !keys.contains(&key) {
                self.transition(key, false, &mut emit);
            }
        }
        for (i, &key) in keys.iter().enumerate() {
            if key != 0 && !keys[..i].contains(&key) && !kb.keys.contains(&key) {
                self.transition(key, true, &mut emit);
            }
        }
        kb.keys.copy_from_slice(keys);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn detach_releases_only_last_holder() {
        let mut held = Held([0; 256]);
        let (mut a, mut b) = (Keyboard::default(), Keyboard::default());
        let mut events = Vec::new();
        let mut emit = |key, down| events.push((key, down));
        held.update(&mut a, &[1, 0, 4, 4, 0, 0, 0, 0], &mut emit);
        held.update(&mut b, &[1, 0, 4, 5, 0, 0, 0, 0], &mut emit);
        held.update(&mut a, &[0; 8], &mut emit);
        held.update(&mut b, &[0; 8], &mut emit);
        assert_eq!(
            events,
            [
                (224, true),
                (4, true),
                (5, true),
                (224, false),
                (4, false),
                (5, false)
            ]
        );
        held.update(
            &mut Keyboard::default(),
            &[1, 0, 4, 0, 0, 0, 0, 0],
            |k, d| events.push((k, d)),
        );
        assert_eq!(&events[6..], &[(224, true), (4, true)]);
    }
    #[test]
    fn ignore_rollover_and_short_packets() {
        let mut held = Held([0; 256]);
        let mut k = Keyboard::default();
        held.update(&mut k, &[4, 0, 4, 0, 0, 0, 0, 0], |_, _| {});
        for r in [
            &[0; 7][..],
            &[0, 0, 1, 1, 1, 1, 1, 1],
            &[0, 0, 224, 0, 0, 0, 0, 0],
        ] {
            held.update(&mut k, r, |_, _| panic!());
        }
        let mut released = Vec::new();
        held.update(&mut k, &[0; 8], |key, down| {
            assert!(!down);
            released.push(key);
        });
        assert_eq!(released, [226, 4]);
    }
}
