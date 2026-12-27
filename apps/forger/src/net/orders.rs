//! What the owner tells a running server, one order per line. Text only; the
//! file they come in belongs to `alone`.

use alloc::string::String;

#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    /// Save and end.
    Stop,
    Save,
    /// Tell who is there.
    Who,
    /// Write to everybody.
    Say(String),
    /// End a visit; the player may come back.
    Kick(String),
    Ban(String),
    Pardon(String),
    /// Free a name whose key was lost.
    Forget(String),
}

pub fn read(line: &str) -> Option<Order> {
    let line = line.trim();
    let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    let rest = rest.trim();
    if rest.chars().any(char::is_control) {
        return None;
    }
    let about = |order: fn(String) -> Order| (!rest.is_empty()).then(|| order(String::from(rest)));
    match word {
        "stop" if rest.is_empty() => Some(Order::Stop),
        "save" if rest.is_empty() => Some(Order::Save),
        "who" if rest.is_empty() => Some(Order::Who),
        "say" => about(Order::Say),
        "kick" => about(Order::Kick),
        "ban" => about(Order::Ban),
        "pardon" => about(Order::Pardon),
        "forget" => about(Order::Forget),
        _ => None,
    }
}
