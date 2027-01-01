//! Every text of the game has its English words.

use libanysky::play::settings::{Setting, Settings};
use libanysky::words::{self, english, Tongue, LISTS};

/// Texts that are the same in both languages or never shown to anybody.
const SAME: [&str; 51] = [
    "LOTSE", "kW", "II", "Name", "Signal", "Tab", "Escape", "Makerspace", "Deutsch", "English", "anySky", "{} kW {}", "{} kJ", "{} h {:02} min",
    // Keys and files.
    "sound", "music", "picture", "size", "stock", "speed", "wheel", "keep", "goals", "rate", "language", "moved", "moved=1\\n", "title.save", "showcase.save", "settings.txt", "äöüÄÖÜß",
    ".anysky", ".old", ".new", "{id}{end}", "{}.anysky", "anysky", "{id}.new", "{id}.anysky", "{id}.old", "ANYSKY\\x00\\x01", "-{text}", "Iridium", "Quartz", "Synths",
    "Fusion", "Radios", "normal", "{} in {}", "Bronze", "F, H, G, K",
];

/// All that stands between quotes in a file, without what is a comment.
fn texts(source: &str) -> Vec<String> {
    let mut out = Vec::new();
    let s: Vec<char> = source.chars().collect();
    let mut i = 0;
    while i < s.len() {
        match s[i] {
            '/' if s.get(i + 1) == Some(&'/') => {
                while i < s.len() && s[i] != '\n' {
                    i += 1;
                }
            }
            // A letter, not the name of a lifetime.
            '\'' if s.get(i + 1) == Some(&'\\') => i += 3,
            '\'' if s.get(i + 2) == Some(&'\'') => i += 2,
            '"' => {
                let mut text = String::new();
                i += 1;
                while s[i] != '"' {
                    if s[i] == '\\' {
                        i += 1;
                        if s[i] != '"' {
                            text.push('\\');
                        }
                    }
                    text.push(s[i]);
                    i += 1;
                }
                out.push(text);
            }
            _ => {}
        }
        i += 1;
    }
    out
}
fn letters(text: &str) -> bool {
    // Names in braces are not read by anybody.
    let mut deep = 0;
    text.chars().filter(|c| {
        deep += i32::from(*c == '{') - i32::from(*c == '}');
        deep == 0 && c.is_alphabetic()
    }).count() > 1
}

#[test]
fn every_text_has_its_translation() {
    let mut open = Vec::new();
    for folder in ["rules", "play", "play/panels"] {
        for file in std::fs::read_dir(format!("../../libs/libanysky/src/{folder}")).unwrap() {
            let path = file.unwrap().path();
            if path.extension().is_none_or(|e| e != "rs") {
                continue;
            }
            for text in texts(&std::fs::read_to_string(&path).unwrap()) {
                if letters(&text) && !SAME.contains(&text.as_str()) && english(&text).is_none() {
                    open.push(format!("{}: {text}", path.file_name().unwrap().to_string_lossy()));
                }
            }
        }
    }
    assert!(open.is_empty(), "without a translation:\n{}", open.join("\n"));
}

#[test]
fn the_lists_can_be_searched() {
    for list in LISTS {
        for pair in list.windows(2) {
            assert!(pair[0].0 < pair[1].0, "wrong order: {} and {}", pair[0].0, pair[1].0);
        }
        for (german, other) in list {
            assert_eq!(german.matches('{').count(), other.matches('{').count(), "{german}");
            assert!(other.chars().all(|c| c.is_ascii() || "×→←»«".contains(c)), "no letter for {other}");
        }
    }
}

#[test]
fn sentences_are_put_together_in_both_languages() {
    let line = || libanysky::say!("{} über {} verkaufen", "Stahl", 40);
    assert_eq!(line(), "Stahl über 40 verkaufen");
    let mut settings = Settings::default();
    words::speak(settings.tongue(Tongue::English));
    assert_eq!(line(), "sell Steel above 40");
    assert_eq!(words::t("Mein Schiff"), "Mein Schiff");
    settings.turn(Setting::Tongue, 1);
    words::speak(settings.tongue(Tongue::English));
    assert_eq!(words::t("Stahl"), "Stahl");
}
