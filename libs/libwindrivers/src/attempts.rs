//! What became of the graphics drivers that anyOS started by itself. One line
//! per driver: `vvvv:dddd sha256 state`.
//!
//! The state is written before the driver starts. If the computer stops at
//! that, the next start finds it: a second try is allowed, because somebody may
//! just have switched the computer off, a third is not. A driver that failed
//! while anyOS was there to see it does not start again. A new version has
//! another checksum and starts afresh.
use alloc::{format, string::String};

const TRIES: [&str; 2] = ["first", "second"];
const WORKS: &str = "works";
const FAILED: &str = "failed";

fn key(id: [u16; 2], sum: &[u8; 32]) -> String {
    let mut text = format!("{:04x}:{:04x} ", id[0], id[1]);
    for byte in sum {
        text.push_str(&format!("{byte:02x}"));
    }
    text
}
fn state<'a>(all: &'a str, key: &str) -> Option<&'a str> {
    all.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix(' '))
}
fn with(all: &str, id: [u16; 2], key: &str, state: &str) -> String {
    let device = format!("{:04x}:{:04x} ", id[0], id[1]);
    let mut text = String::new();
    // Only the present driver of a device counts.
    for line in all.lines().filter(|l| !l.starts_with(&device)) {
        text.push_str(line);
        text.push('\n');
    }
    text.push_str(&format!("{key} {state}\n"));
    text
}
/// The new list if the driver may start, `None` if it failed before.
pub fn begin(all: &str, id: [u16; 2], sum: &[u8; 32]) -> Option<String> {
    let key = key(id, sum);
    let next = match state(all, &key) {
        None | Some(WORKS) => TRIES[0],
        Some(s) if s == TRIES[0] => TRIES[1],
        _ => return None,
    };
    Some(with(all, id, &key, next))
}
pub fn end(all: &str, id: [u16; 2], sum: &[u8; 32], works: bool) -> String {
    with(all, id, &key(id, sum), if works { WORKS } else { FAILED })
}

#[cfg(test)]
mod tests {
    use super::*;
    const CARD: [u16; 2] = [0x1af4, 0x1050];

    #[test]
    fn two_starts_without_an_end_are_enough() {
        let one = begin("", CARD, &[1; 32]).unwrap();
        let two = begin(&one, CARD, &[1; 32]).unwrap();
        assert!(begin(&two, CARD, &[1; 32]).is_none());
        // A new version is another driver.
        assert!(begin(&two, CARD, &[2; 32]).is_some());
    }
    #[test]
    fn a_failed_driver_stays_off_and_a_good_one_starts_again() {
        let one = begin("", CARD, &[1; 32]).unwrap();
        assert!(begin(&end(&one, CARD, &[1; 32], false), CARD, &[1; 32]).is_none());
        let good = end(&one, CARD, &[1; 32], true);
        assert_eq!(begin(&good, CARD, &[1; 32]).unwrap(), one);
    }
    #[test]
    fn other_cards_keep_their_line() {
        let one = end("", [0x10de, 0x2b85], &[3; 32], false);
        let both = begin(&one, CARD, &[1; 32]).unwrap();
        assert_eq!(both.lines().count(), 2);
        assert!(begin(&both, [0x10de, 0x2b85], &[3; 32]).is_none());
    }
}
