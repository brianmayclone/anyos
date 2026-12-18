extern crate alloc;
// Ground plans in words from the selected search string. No model or
// message text may choose a new target, tool, or argument.
use alloc::{string::String, vec::Vec};

#[derive(Debug, PartialEq)]
pub enum Plan {
    Open(Vec<usize>),
    Mail,
    Answer,
    Unavailable,
}

fn tokens(q: &str) -> Vec<String> {
    q.split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(|w| w.to_lowercase())
        .collect()
}

fn opens(s: &str) -> bool {
    matches!(
        s,
        "open"
            | "öffnen"
            | "oeffnen"
            | "öffne"
            | "oeffne"
            | "starte"
            | "starten"
            | "start"
            | "launch"
    )
}

pub fn candidate(q: &str) -> bool {
    let words = tokens(q);
    words.len() > 1
        && (words.iter().any(|w| {
            opens(w)
                || matches!(
                    w.as_str(),
                    "richte"
                        | "mailkonto"
                        | "einrichten"
                        | "erstelle"
                        | "anlegen"
                        | "fasse"
                        | "zusammenfassen"
                        | "summarize"
                        | "zeige"
                        | "erkläre"
                        | "frage"
                        | "mails"
                        | "emails"
                        | "summarise"
                )
        }) || q.trim_end().ends_with('?'))
}

pub fn plan(q: &str, names: &[&str]) -> Plan {
    let w = tokens(q);
    if w.iter().any(|s| {
        matches!(
            s.as_str(),
            "nicht"
                | "kein"
                | "keine"
                | "not"
                | "never"
                | "cancel"
                | "delete"
                | "send"
                | "sende"
                | "senden"
                | "lösche"
                | "löschen"
                | "verschicke"
                | "leite"
                | "weiterleiten"
        )
    }) {
        return Plan::Unavailable;
    }
    let open = w.iter().any(|v| opens(v));
    let mail = w.iter().any(|s| {
        matches!(
            s.as_str(),
            "mail" | "mails" | "email" | "emails" | "posteingang"
        )
    });
    if mail
        && w.iter().any(|s| {
            matches!(
                s.as_str(),
                "fasse" | "zusammenfassen" | "summarize" | "summarise" | "zusammenfassung"
            )
        })
    {
        return if open { Plan::Unavailable } else { Plan::Mail };
    }
    if !open {
        return Plan::Answer;
    }
    let mut ids = Vec::new();
    let mut i = 0;
    while i < w.len() {
        let term = &w[i];
        if opens(term)
            || matches!(
                term.as_str(),
                "und"
                    | "and"
                    | "dann"
                    | "danach"
                    | "then"
                    | "bitte"
                    | "please"
                    | "mir"
                    | "das"
                    | "die"
                    | "den"
                    | "the"
                    | "anschließend"
            )
        {
            i += 1;
            continue;
        }
        let mut best = None;
        let mut width = 0;
        for (index, name) in names.iter().enumerate() {
            let parts = tokens(name);
            if parts.is_empty() || !w[i..].starts_with(&parts) {
                continue;
            }
            if parts.len() > width {
                width = parts.len();
                best = Some(index);
            } else if parts.len() == width {
                best = None;
            }
        }
        let Some(id) = best else {
            return Plan::Unavailable;
        };
        if !ids.contains(&id) {
            ids.push(id);
        }
        if ids.len() > 5 {
            return Plan::Unavailable;
        }
        i += width;
    }
    if ids.is_empty() {
        Plan::Unavailable
    } else {
        Plan::Open(ids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinguishes_search_actions_and_mail() {
        let names = ["Terminal", "Calculator", "App Store"];
        assert!(!candidate("Terminal"));
        assert!(candidate("Terminal öffnen"));
        assert_eq!(plan("Terminal öffnen", &names), Plan::Open(vec![0]));
        assert_eq!(
            plan("Öffne Terminal und danach App Store", &names),
            Plan::Open(vec![0, 2])
        );
        assert_eq!(
            plan(
                "Schaue nach meinen aktuellen Mails und fasse mir alles zusammen",
                &names
            ),
            Plan::Mail
        );
        assert_eq!(
            plan("Öffne Terminal und sende etwas", &names),
            Plan::Unavailable
        );
        assert_eq!(
            plan("Öffne Terminal und Unbekannt", &names),
            Plan::Unavailable
        );
        assert_eq!(
            plan("Öffne Terminal", &["Terminal", "Terminal"]),
            Plan::Unavailable
        );
    }
}

pub fn clauses(q: &str) -> Vec<String> {
    let q = q.trim().trim_end_matches(['.', '!']);
    if plan(q, &[]) == Plan::Mail {
        return alloc::vec![String::from(q)];
    }
    q.replace(", und ", ",")
        .replace(" und ", ",")
        .replace(" and ", ",")
        .split([',', ';'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

#[derive(Debug, PartialEq)]
pub enum Action {
    Open(usize),
    Create,
    Show,
    Summary,
    Answer,
}

pub fn email(q: &str) -> Option<String> {
    let mut addrs = q
        .split_whitespace()
        .map(|s| s.trim_matches([',', ';', '.', '!', '?']))
        .filter(|s| s.contains('@'));
    let email = addrs.next()?;
    let (user, domain) = email.split_once('@')?;
    if addrs.next().is_some()
        || user.is_empty()
        || !domain.contains('.')
        || email.len() > 160
        || !email
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.+@".contains(&c))
        || domain.contains('@')
    {
        return None;
    }
    Some(email.into())
}

/// The model normalizes each instruction into an English verb and object.
/// Only an action also licensed by the original German text can run.
pub fn action(q: &str, normalized: &str, names: &[&str]) -> Option<Action> {
    let predicted = tokens(normalized);
    let has = |choices: &[&str]| predicted.iter().any(|w| choices.contains(&w.as_str()));
    let source = tokens(q);
    let says = |choices: &[&str]| source.iter().any(|w| choices.contains(&w.as_str()));
    if says(&[
        "kein",
        "keine",
        "keinen",
        "nie",
        "nicht",
        "never",
        "not",
        "niemals",
        "ohne",
        "sende",
        "send",
        "lösche",
        "delete",
        "verschicke",
        "weiterleiten",
    ]) {
        return None;
    }
    if says(&["konto", "mailkonto", "account", "postfach"]) {
        if says(&[
            "erstelle",
            "anlegen",
            "richte",
            "einrichten",
            "lege",
            "create",
            "add",
        ]) && has(&["set", "create", "add", "configure", "setup", "register"])
            && has(&["account", "mailbox", "email"])
        {
            return Some(Action::Create);
        }
        if says(&["zeige", "zeig", "anzeigen", "show", "display"])
            && has(&["show", "display", "view", "see"])
            && has(&["account", "mailbox"])
        {
            return Some(Action::Show);
        }
        return None;
    }
    match plan(q, names) {
        Plan::Mail if has(&["email", "mail", "emails", "messages", "inbox"]) => {
            Some(Action::Summary)
        }
        Plan::Open(ids) if ids.len() == 1 && has(&["start", "launch", "open", "opens", "run"]) => {
            Some(Action::Open(ids[0]))
        }
        Plan::Answer if q.ends_with('?') => Some(Action::Answer),
        _ => None,
    }
}

#[cfg(test)]
mod grounded {
    use super::*;
    #[test]
    fn account_requires_matching_model_and_user() {
        let q="Öffne anyMail, richte ein Mailkonto für demo@example.invalid ein und zeige mir danach das Konto";
        let parts = clauses(q);
        assert_eq!(email(q).as_deref(), Some("demo@example.invalid"));
        assert_eq!(parts.len(), 3);
        assert_eq!(
            action(&parts[0], "Open anyMail", &["anyMail"]),
            Some(Action::Open(0))
        );
        assert_eq!(
            action(&parts[1], "Create an account", &[]),
            Some(Action::Create)
        );
        assert_eq!(
            action(&parts[2], "Show me the account", &[]),
            Some(Action::Show)
        );
        assert_eq!(action(&parts[0], "Create an account", &["anyMail"]), None);
        assert_eq!(action("Nicht senden", "Send all mail", &[]), None);
    }
}

#[test]
fn summary_commands_do_not_split_or_execute_model_text() {
    for q in [
        "Zeige mir meine neuesten und wichtigsten Mails als Zusammenfassung.",
        "Zeige mir meine neuesten und wichigsten Mails als Zusammenfassung.",
    ] {
        assert!(candidate(q));
        assert_eq!(clauses(q).len(), 1);
        assert_eq!(
            action(q, "Show me my recent emails as a summary", &[]),
            Some(Action::Summary)
        );
        assert_eq!(action(q, "Open Terminal", &["Terminal"]), None);
    }
}
