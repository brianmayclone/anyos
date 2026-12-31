//! One line of the log: `[YYYY-MM-DD HH:MM:SS] LEVEL source: message`. Lines of
//! the kernel have no source and begin with the milliseconds since the start.
use crate::Stamp;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum Level {
    /// Details for developers.
    Technical = 0,
    Info = 1,
    Warning = 2,
    Error = 3,
}

impl Level {
    pub fn name(self) -> &'static str {
        ["technical", "info", "warning", "error"][self as usize]
    }
}

#[derive(Debug, PartialEq)]
pub struct Line<'a> {
    pub time: Stamp,
    pub level: Level,
    /// The kernel printed it, or a program printed it to the console.
    pub console: bool,
    /// Empty if the line does not name one.
    pub program: &'a str,
    pub text: &'a str,
}

const LONGEST_NAME: usize = 31;

/// `None` for what is not a message, such as the rest of a line that was cut.
pub fn parse(line: &str) -> Option<Line<'_>> {
    let line = line.trim_end_matches(['\r', '\n', '\0']);
    let (time, rest) = line.strip_prefix('[')?.split_once("] ")?;
    let time = Stamp::parse(time)?;
    let (level, rest) = rest.split_once(' ')?;
    // Levels are filled up to five characters. The spaces after that count.
    let rest = if level.len() < 5 { rest.strip_prefix(&"     "[..5 - level.len()]).unwrap_or(rest) } else { rest };
    let level = match level {
        "KERN" => return console(time, rest),
        "ERROR" => Level::Error,
        "WARN" => Level::Warning,
        "DEBUG" => Level::Technical,
        _ => Level::Info,
    };
    let (program, text) = rest.split_once(": ").filter(|(name, _)| named(name)).unwrap_or(("", rest));
    (!text.trim().is_empty()).then_some(Line { time, level, console: false, program, text })
}

fn console(time: Stamp, rest: &str) -> Option<Line<'_>> {
    // The milliseconds since the start tell people nothing.
    let text = match rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
        Some((ms, text)) if !ms.is_empty() && ms.bytes().all(|b| b.is_ascii_digit()) => text.strip_prefix(' ').unwrap_or(text),
        _ => rest,
    };
    if text.trim().is_empty() {
        return None;
    }
    let (program, inner) = speaker(text).unwrap_or(("", text));
    Some(Line { time, level: crate::explain::console_level(program, inner), console: true, program, text: inner })
}

/// Services print `name: text`, `[name] text` or `name[INFO]: text`. Only
/// names that are known count, as the kernel uses the same forms.
fn speaker(text: &str) -> Option<(&str, &str)> {
    let (name, rest) = match text.strip_prefix('[') {
        Some(inner) => inner.split_once("] ")?,
        None => {
            let (name, rest) = text.split_once(": ")?;
            (name.split_once('[').map_or(name, |(name, _)| name), rest)
        }
    };
    let program = name.split('/').next()?;
    (crate::origin::is_program_of_system(program) && !rest.trim().is_empty()).then_some((program, rest))
}

fn named(name: &str) -> bool {
    !name.is_empty() && name.len() <= LONGEST_NAME && !name.contains(['\t', '"', '\''])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> (Level, &str, &str) {
        let line = parse(text).expect(text);
        (line.level, line.program, line.text)
    }

    #[test]
    fn the_forms_of_logd() {
        assert_eq!(at("[2026-12-28 17:49:12] INFO  logd: logging daemon started"), (Level::Info, "logd", "logging daemon started"));
        assert_eq!(at("[2026-12-28 17:49:12] ERROR wxe: a: b\r"), (Level::Error, "wxe", "a: b"));
        assert_eq!(at("[2026-12-28 17:49:12] WARN  no source here"), (Level::Warning, "", "no source here"));
        assert_eq!(at("[2026-12-28 17:49:12] INFO  Event Viewer: opened"), (Level::Info, "Event Viewer", "opened"));
    }

    #[test]
    fn the_console_names_services_but_not_parts_of_the_kernel() {
        assert_eq!(at("[2026-12-28 17:49:12] KERN  [812] ntpd: sync failed").1, "ntpd");
        assert_eq!(at("[2026-12-28 17:49:12] KERN  [812] [fontd] ready"), (Level::Info, "fontd", "ready"));
        assert_eq!(at("[2026-12-28 17:49:12] KERN  [812] vdagent[INFO]: starting").1, "vdagent");
        assert_eq!(at("[2026-12-28 17:49:12] KERN  [812] [sessionhost/crash] wrote").1, "sessionhost");
        assert_eq!(at("[2026-12-28 17:49:12] KERN  [812] AHCI: controller found").1, "");
        assert_eq!(at("[2026-12-28 17:49:12] KERN  [812]   RIP:    0x1").2, "  RIP:    0x1");
        assert_eq!(at("[2026-12-28 17:49:12] KERN  [OK] ready").2, "[OK] ready");
    }

    #[test]
    fn broken_lines_are_no_messages() {
        for text in ["", "[", "[]", "[2026-12-28 17:49:12]", "[2026-12-28 17:49:12] ", "[2026-12-28 17:49:12] INFO", "[2026-12-28 17:49:12] INFO  ", "[2026-12-28 17:49:12] KERN  [1] ", "ware] KERN x", "\u{fffd}\u{fffd}] INFO  a: b", "[2026-12-28 17:49:12] ÄÖÜ"] {
            assert_eq!(parse(text), None, "{text}");
        }
    }

    #[test]
    fn a_line_without_a_level_is_harmless() {
        let _ = parse("[2026-12-28 17:49:12]  x y");
    }

    #[test]
    fn any_small_change_of_a_line_is_harmless() {
        let base = "[2026-12-28 17:49:12] KERN  [812] ntpd: sync failed";
        for i in 0..=base.len() {
            for c in [" ", "[", "]", ":", "ä", "\t", ""] {
                let _ = parse(&alloc::format!("{}{c}{}", &base[..i], &base[i..]));
                if i < base.len() {
                    let _ = parse(&alloc::format!("{}{c}{}", &base[..i], &base[i + 1..]));
                }
            }
        }
    }
}
