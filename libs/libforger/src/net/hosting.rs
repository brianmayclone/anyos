//! Opening the own game to others: what the player chooses in the menu, and
//! the rules that follow from it. No files and no picture.

use alloc::string::String;

use super::rules::{Rules, Secret};

/// Players at once that the menu offers, with the one who opens.
pub const SIZES: [usize; 5] = [2, 4, 8, 16, 32];

/// The name of a world as a server may have it.
fn named(title: &str) -> String {
    let mut plain = String::new();
    for c in title.trim().chars().filter(|c| !c.is_control()) {
        if plain.len() + c.len_utf8() > 40 {
            break;
        }
        plain.push(c);
    }
    match plain.trim() {
        "" => String::from("Forger"),
        name => String::from(name),
    }
}

/// What is set on the page.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub locked: bool,
    /// Typed just now. Empty keeps the one from the last time.
    pub password: String,
    /// Which of `SIZES`.
    pub size: u32,
    pub internet: bool,
}

impl Default for Plan {
    fn default() -> Self {
        Self { locked: false, password: String::new(), size: 2, internet: false }
    }
}

impl Plan {
    /// As the world was opened the last time.
    pub fn of(rules: &Rules) -> Self {
        let size = SIZES.iter().rposition(|n| *n <= rules.limits.players).unwrap_or(0) as u32;
        Self { locked: rules.secret.is_some(), password: String::new(), size, internet: rules.internet }
    }

    /// Whether a password still has to be typed.
    pub fn lacks(&self, before: &Rules) -> bool {
        self.locked && self.password.is_empty() && before.secret.is_none()
    }

    /// The rules to open with, or why not. `hash` turns the password into what
    /// is kept of it.
    pub fn rules(&self, before: &Rules, title: &str, hash: impl FnOnce(&str) -> Option<Secret>) -> Result<Rules, &'static str> {
        if self.internet && !self.locked {
            return Err("A game on the internet needs a password.");
        }
        if self.lacks(before) {
            return Err("Type the password that others have to know.");
        }
        let mut rules = before.clone();
        rules.title = named(title);
        rules.internet = self.internet;
        rules.open = false;
        rules.password = None;
        rules.limits.players = SIZES[(self.size as usize).min(SIZES.len() - 1)];
        rules.secret = match (self.locked, self.password.is_empty()) {
            (false, _) => None,
            (true, true) => before.secret.clone(),
            // Never open without a lock because it could not be made.
            (true, false) => Some(hash(&self.password).ok_or("The password could not be kept safe.")?),
        };
        Ok(rules)
    }
}
