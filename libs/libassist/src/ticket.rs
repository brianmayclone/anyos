//! The number that somebody reads out and somebody else types: four digits
//! name a place at the relay, eight are the secret.

use alloc::{format, string::String};

const PLACE: usize = 4;
const DIGITS: usize = 12;

#[derive(Clone, PartialEq, Eq)]
pub struct Ticket(String);

impl Ticket {
    /// Every number is as likely as any other one. `random` has to be new,
    /// strong random numbers.
    pub fn new(random: [u8; 16]) -> Self {
        // 128 bits leave no difference that matters.
        Self(format!("{:012}", u128::from_le_bytes(random) % 1_000_000_000_000))
    }

    /// Blanks and hyphens do not matter.
    pub fn read(text: &str) -> Option<Self> {
        let digits: String = text.chars().filter(|c| !matches!(c, ' ' | '-' | '\u{a0}')).collect();
        (digits.len() == DIGITS && digits.bytes().all(|b| b.is_ascii_digit())).then_some(Self(digits))
    }

    pub fn place(&self) -> &str {
        &self.0[..PLACE]
    }

    pub(crate) fn secret(&self) -> &[u8] {
        self.0[PLACE..].as_bytes()
    }

    /// As people read it.
    pub fn text(&self) -> String {
        format!("{} {} {}", &self.0[..4], &self.0[4..8], &self.0[8..])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_as_people_type_them() {
        let ticket = Ticket::read(" 4827-1930 6652 ").unwrap();
        assert_eq!((ticket.place(), ticket.secret()), ("4827", &b"19306652"[..]));
        assert!(Ticket::read(&ticket.text()) == Some(ticket));
        for bad in ["", "4827 1930 665", "4827 1930 66521", "4827 1930 665a", "٤٨٢٧١٩"] {
            assert!(Ticket::read(bad).is_none(), "{bad}");
        }
        assert_eq!(Ticket::new([0; 16]).text(), "0000 0000 0000");
        assert_eq!(Ticket::new([255; 16]).0.len(), DIGITS);
    }
}
