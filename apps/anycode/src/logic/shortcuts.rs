//! Keys that the user has chosen for commands. Everything else keeps its
//! usual keys.
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::json::Value;

const SHIFT: u32 = 1;
const CTRL: u32 = 2;
const ALT: u32 = 4;

/// Keys without a sign, as anyUI numbers them.
const NAMED: [(&str, u32); 25] = [
    ("Enter", 0x100), ("Backspace", 0x101), ("Tab", 0x102), ("Escape", 0x103), ("Space", 0x104),
    ("Up", 0x105), ("Down", 0x106), ("Left", 0x107), ("Right", 0x108), ("Delete", 0x120),
    ("Home", 0x121), ("End", 0x122), ("Page Up", 0x123),
    ("F1", 0x140), ("F2", 0x141), ("F3", 0x142), ("F4", 0x143), ("F5", 0x144), ("F6", 0x145),
    ("F7", 0x146), ("F8", 0x147), ("F9", 0x148), ("F10", 0x149), ("F11", 0x14A), ("F12", 0x14B),
];
const PAGE_DOWN: (&str, u32) = ("Page Down", 0x124);

/// Signs that share a key. Which of them arrives depends on the layout.
const SHARED: [&str; 3] = [".:>", ",;<", "+="];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Key {
    Named(u32),
    Sign(char),
}

/// Keys pressed together.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Keys {
    key: Key,
    held: u32,
}

fn named() -> impl Iterator<Item = (&'static str, u32)> {
    NAMED.into_iter().chain([PAGE_DOWN])
}

fn upper(sign: char) -> char {
    sign.to_uppercase().next().unwrap_or(sign)
}

impl Keys {
    /// What was pressed. None for a key that only changes others.
    pub fn pressed(code: u32, sign: u32, held: u32) -> Option<Self> {
        let held = held & (SHIFT | CTRL | ALT);
        if named().any(|n| n.1 == code) {
            return Some(Self { key: Key::Named(code), held });
        }
        let sign = char::from_u32(sign).filter(|c| *c > ' ' && !c.is_control())?;
        Some(Self::sign(sign, held))
    }

    /// A sign says itself whether Shift was needed for it, a letter does not.
    fn sign(sign: char, held: u32) -> Self {
        let held = if sign.is_alphanumeric() { held } else { held & !SHIFT };
        Self { key: Key::Sign(upper(sign)), held }
    }

    /// Reads "Ctrl+Shift+S".
    pub fn read(text: &str) -> Option<Self> {
        let (mut rest, mut held) = (text, 0);
        while let Some((more, bit)) = [("Ctrl+", CTRL), ("Alt+", ALT), ("Shift+", SHIFT)]
            .iter()
            .find_map(|(word, bit)| Some((rest.strip_prefix(word).filter(|r| !r.is_empty())?, *bit)))
        {
            rest = more;
            held |= bit;
        }
        if let Some((_, code)) = named().find(|n| n.0 == rest) {
            return Some(Self { key: Key::Named(code), held });
        }
        let mut signs = rest.chars();
        let sign = signs.next()?;
        signs.next().is_none().then(|| Self::sign(sign, held))
    }

    /// The text that `read` understands.
    pub fn text(&self) -> String {
        let mut text = String::new();
        for (word, bit) in [("Ctrl+", CTRL), ("Alt+", ALT), ("Shift+", SHIFT)] {
            if self.held & bit != 0 {
                text.push_str(word);
            }
        }
        match self.key {
            Key::Sign(sign) => text.push(sign),
            Key::Named(code) => text.push_str(named().find(|n| n.1 == code).map_or("", |n| n.0)),
        }
        text
    }

    fn same(&self, other: &Self) -> bool {
        let shared = |a: char, b: char| SHARED.iter().any(|s| s.contains(a) && s.contains(b));
        self.held == other.held
            && match (self.key, other.key) {
                (Key::Sign(a), Key::Sign(b)) => a == b || shared(a, b),
                (a, b) => a == b,
            }
    }

    /// Why these keys can't be chosen.
    pub fn refused(&self) -> Option<&'static str> {
        const ALONE: &str = "Only with Ctrl or Alt, or a function key.";
        const TAKEN: &str = "These keys are not free.";
        let (ctrl, alt) = (self.held & CTRL != 0, self.held & ALT != 0);
        match self.key {
            Key::Named(0x142) if !ctrl && !alt => Some(TAKEN),
            // The desktop uses these.
            Key::Named(0x140..=0x14B) if ctrl && self.held & SHIFT == 0 => Some(TAKEN),
            Key::Named(0x143 | 0x149) if alt => Some(TAKEN),
            Key::Named(0x140..=0x14B) => None,
            Key::Named(0x100..=0x103) => Some(TAKEN),
            _ if !ctrl && !alt => Some(ALONE),
            Key::Named(0x104) => None,
            Key::Named(_) => (!alt).then_some(TAKEN),
            Key::Sign('A' | 'C' | 'V' | 'X' | 'Y' | 'Z') if ctrl && !alt && self.held & SHIFT == 0 => Some(TAKEN),
            // Many layouts write signs with both.
            Key::Sign(sign) if ctrl && alt && !sign.is_ascii_alphanumeric() => Some(TAKEN),
            Key::Sign(_) => None,
        }
    }

    /// For `TextEditor::set_app_keys`.
    fn codes(&self) -> Vec<[u32; 3]> {
        match self.key {
            Key::Named(code) => Vec::from([[code, 0, self.held]]),
            Key::Sign(sign) => {
                let all = SHARED.iter().find(|s| s.contains(sign));
                let signs: Vec<char> = all.map_or_else(|| Vec::from([sign]), |s| s.chars().collect());
                signs.into_iter().map(|c| [0, c as u32, self.held]).collect()
            }
        }
    }
}

/// A command by its English name, and the keys it got. Empty if it lost them.
#[derive(Clone, Debug, PartialEq)]
pub struct Own {
    pub command: String,
    pub keys: String,
}

pub fn read(list: &Value) -> Vec<Own> {
    let text = |v: &Value| String::from(v.as_str().unwrap_or(""));
    let one = |item: &Value| Own { command: text(&item["command"]), keys: text(&item["keys"]) };
    list.as_array().map_or_else(Vec::new, |all| all.iter().map(one).collect())
}

pub fn write(all: &[Own]) -> Value {
    let mut list = Value::new_array();
    for own in all {
        let mut item = Value::new_object();
        item.set("command", own.command.as_str().into());
        item.set("keys", own.keys.as_str().into());
        list.push(item);
    }
    list
}

/// The English name of a command and its usual keys.
pub type Command<'a> = (&'a str, &'a str);

fn own<'a>(all: &'a [Own], name: &str) -> Option<&'a str> {
    all.iter().find(|o| o.command == name).map(|o| o.keys.as_str())
}

/// The keys of a command now.
pub fn current<'a>(all: &'a [Own], command: Command<'a>) -> &'a str {
    own(all, command.0).unwrap_or(command.1)
}

fn are(text: &str, keys: &Keys) -> bool {
    Keys::read(text).is_some_and(|k| k.same(keys))
}

#[derive(Debug, PartialEq)]
pub enum Found {
    /// The user gave these keys to the command at this place.
    Command(usize),
    /// Their command got others.
    Nothing,
    Usual,
}

pub fn find(all: &[Own], commands: &[Command], keys: &Keys) -> Found {
    if all.is_empty() {
        return Found::Usual;
    }
    if let Some(at) = commands.iter().position(|c| own(all, c.0).is_some_and(|k| are(k, keys))) {
        return Found::Command(at);
    }
    let mut lost = false;
    for command in commands.iter().filter(|c| are(c.1, keys)) {
        if own(all, command.0).is_none() {
            return Found::Usual;
        }
        lost = true;
    }
    if lost { Found::Nothing } else { Found::Usual }
}

/// The other command that has these keys now.
pub fn owner(all: &[Own], commands: &[Command], name: &str, keys: &Keys) -> Option<usize> {
    commands.iter().position(|c| c.0 != name && are(current(all, *c), keys))
}

/// Gives keys to a command and takes them from any other. Empty for none.
pub fn set(all: &mut Vec<Own>, commands: &[Command], name: &str, keys: &str) {
    if let Some(keys) = Keys::read(keys) {
        while let Some(at) = owner(all, commands, name, &keys) {
            put(all, commands[at], "");
        }
    }
    if let Some(command) = commands.iter().find(|c| c.0 == name) {
        put(all, *command, keys);
    }
}

fn put(all: &mut Vec<Own>, command: Command, keys: &str) {
    all.retain(|o| o.command != command.0);
    if keys != command.1 {
        all.push(Own { command: String::from(command.0), keys: String::from(keys) });
    }
}

/// Keys that a text must leave to the program: the chosen ones, and those
/// that have lost their command.
pub fn app_keys(all: &[Own], commands: &[Command]) -> Vec<[u32; 3]> {
    let changed = commands.iter().filter_map(|c| Some([own(all, c.0)?, c.1]));
    changed.flatten().filter_map(Keys::read).flat_map(|k| k.codes()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMMANDS: [Command; 5] =
        [("Save", "Ctrl+S"), ("Copy Line", "Ctrl+D"), ("Next Cursor", "Alt+Shift+."), ("Bigger", "Ctrl++"), ("Clean", "")];

    fn typed(sign: char, held: u32) -> Keys {
        Keys::pressed(0x1E, sign as u32, held).unwrap()
    }

    #[test]
    fn keys_are_read_as_they_are_written() {
        for text in ["Ctrl+S", "Ctrl+Shift+S", "Alt+Shift+F2", "F12", "Ctrl++", "Ctrl+\\", "Alt+Page Down", "Ctrl+Space"] {
            assert_eq!(Keys::read(text).unwrap().text(), text);
        }
        assert!(["", "Ctrl+", "Ctrl+Foo"].iter().all(|t| Keys::read(t).is_none()));
        assert_eq!(typed('s', CTRL | SHIFT).text(), "Ctrl+Shift+S");
        // Shift is needed for this sign on many keyboards.
        assert_eq!(typed('/', CTRL | SHIFT).text(), "Ctrl+/");
        assert_eq!(Keys::pressed(0x144, 0, SHIFT).unwrap().text(), "Shift+F5");
        assert!(Keys::pressed(0x1D, 0, CTRL).is_none());
    }

    #[test]
    fn some_keys_are_not_free() {
        let refused = |text: &str| Keys::read(text).unwrap().refused().is_some();
        for text in ["S", "Shift+S", "Ctrl+C", "F3", "Ctrl+F5", "Alt+F4", "Ctrl+Enter", "Ctrl+Left", "Ctrl+Alt+@", "Space"] {
            assert!(refused(text), "{text}");
        }
        for text in ["Ctrl+K", "Alt+K", "F6", "Shift+F6", "Ctrl+Shift+F5", "Alt+Left", "Ctrl+Alt+K", "Ctrl+Shift+C", "Alt+."] {
            assert!(!refused(text), "{text}");
        }
    }

    #[test]
    fn chosen_keys_come_first_and_old_ones_do_nothing() {
        let mut all = Vec::new();
        assert_eq!(find(&all, &COMMANDS, &typed('s', CTRL)), Found::Usual);
        set(&mut all, &COMMANDS, "Clean", "Ctrl+K");
        set(&mut all, &COMMANDS, "Next Cursor", "Ctrl+D");
        assert_eq!(find(&all, &COMMANDS, &typed('k', CTRL)), Found::Command(4));
        assert_eq!(find(&all, &COMMANDS, &typed('d', CTRL)), Found::Command(2));
        // On a German keyboard this key writes a colon.
        assert_eq!(find(&all, &COMMANDS, &typed(':', ALT | SHIFT)), Found::Nothing);
        assert_eq!(find(&all, &COMMANDS, &typed('s', CTRL)), Found::Usual);
        assert_eq!(find(&all, &COMMANDS, &typed('q', CTRL)), Found::Usual);
        // The one before has none now.
        assert_eq!(current(&all, COMMANDS[1]), "");
        assert_eq!(owner(&all, &COMMANDS, "Clean", &typed('d', CTRL)), Some(2));
        let left = app_keys(&all, &COMMANDS);
        for key in [[0, 'K' as u32, CTRL], [0, 'D' as u32, CTRL], [0, ':' as u32, ALT]] {
            assert!(left.contains(&key), "{key:?}");
        }
        assert_eq!(read(&write(&all)), all);
        // Back to what is usual, which takes the keys from the other again.
        set(&mut all, &COMMANDS, "Copy Line", "Ctrl+D");
        assert_eq!((current(&all, COMMANDS[1]), current(&all, COMMANDS[2])), ("Ctrl+D", ""));
        set(&mut all, &COMMANDS, "Next Cursor", "Alt+Shift+.");
        set(&mut all, &COMMANDS, "Clean", "");
        assert!(all.is_empty());
    }
}
