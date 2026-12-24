//! Expressions of the shell command `test`, without access to files or variables.
use alloc::{string::String, vec::Vec};

/// Unlike the tokenizer for programs this keeps empty words, because
/// `[ "$x" = "" ]` depends on them.
pub fn split(line: &str, expand: &dyn Fn(&str) -> String) -> Vec<String> {
    let mut words = Vec::new();
    let mut chars = line.chars().peekable();
    loop {
        while chars.next_if(|c| c.is_whitespace()).is_some() {}
        if chars.peek().is_none() {
            return words;
        }
        let (mut word, mut part) = (String::new(), String::new());
        let mut double = false;
        while let Some(c) = chars.next_if(|c| double || !c.is_whitespace()) {
            match c {
                '"' => double = !double,
                '\'' if !double => {
                    word.push_str(&expand(&part));
                    part.clear();
                    word.extend(chars.by_ref().take_while(|c| *c != '\''));
                }
                '\\' if !double || matches!(chars.peek(), Some('"' | '\\' | '$')) => {
                    word.push_str(&expand(&part));
                    part.clear();
                    word.extend(chars.next());
                }
                _ => part.push(c),
            }
        }
        word.push_str(&expand(&part));
        words.push(word);
    }
}

/// The result of `fs::stat`, None if the file is missing.
pub type Stat<'a> = &'a dyn Fn(&str) -> Option<[u32; 7]>;

/// None if the expression is wrong.
pub fn holds(words: &[&str], stat: Stat) -> Option<bool> {
    // Up to three words are one comparison, even if a word looks like `-o`.
    match words.iter().position(|w| *w == "-o").filter(|_| words.len() > 3) {
        Some(at) => Some(both(&words[..at], stat)? | holds(&words[at + 1..], stat)?),
        None => both(words, stat),
    }
}

fn both(words: &[&str], stat: Stat) -> Option<bool> {
    match words.iter().position(|w| *w == "-a").filter(|_| words.len() > 3) {
        Some(at) => Some(single(&words[..at], stat)? & both(&words[at + 1..], stat)?),
        None => single(words, stat),
    }
}

fn single(words: &[&str], stat: Stat) -> Option<bool> {
    let number = |word: &str| word.trim().parse::<i64>().ok();
    Some(match *words {
        [] => false,
        [word] => !word.is_empty(),
        [left, "=" | "==", right] => left == right,
        [left, "!=", right] => left != right,
        [left, op @ ("-eq" | "-ne" | "-lt" | "-le" | "-gt" | "-ge"), right] => {
            let order = number(left)?.cmp(&number(right)?);
            match op {
                "-eq" => order.is_eq(),
                "-ne" => order.is_ne(),
                "-lt" => order.is_lt(),
                "-le" => order.is_le(),
                "-gt" => order.is_gt(),
                _ => order.is_ge(),
            }
        }
        ["!", ref rest @ ..] => !single(rest, stat)?,
        ["-n", word] => !word.is_empty(),
        ["-z", word] => word.is_empty(),
        ["-e" | "-r" | "-w", path] => stat(path).is_some(),
        ["-f", path] => stat(path).is_some_and(|info| info[0] == 0),
        ["-d", path] => stat(path).is_some_and(|info| info[0] == 1),
        ["-s", path] => stat(path).is_some_and(|info| info[1] != 0),
        ["-x", path] => stat(path).is_some_and(|info| {
            let mode = info[5] as u16;
            // anyOS programs have no execute bit of their own.
            info[0] == 1 || crate::posix::decode(mode).is_none_or(|bits| bits & 0o111 != 0)
        }),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(line: &str) -> Option<bool> {
        let expand = |text: &str| text.replace("$leer", "").replace("$name", "a b");
        let words = split(line, &expand);
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        holds(&words, &|path| match path {
            "datei" => Some([0, 5, 0, 0, 0, 0x8000 | 0x333, 0]),
            "ordner" => Some([1, 0, 0, 0, 0, 0xFFF, 0]),
            _ => None,
        })
    }

    #[test]
    fn expressions() {
        for yes in [
            "\"$name\" = \"a b\"", "\"$leer\" = \"\"", "-z \"$leer\"", "-z $leer", "-n $name", "x != y",
            "3 -lt 10", "-2 -le -2", "! 3 -gt 10", "-f datei", "-d ordner", "-s datei", "! -e fehlt",
            "! -x datei", "-x ordner", "a = b -o c = c", "a = a -a ! b = c", "-o = -o", "'$name' = '$name'",
            "\\$name != $name",
        ] {
            assert_eq!(check(yes), Some(true), "{yes}");
        }
        for no in ["", "\"\"", "a = b", "10 -lt 3", "-d datei", "-f ordner", "a = a -a b = c"] {
            assert_eq!(check(no), Some(false), "{no}");
        }
        for wrong in ["a -eq 1", "a b", "-q x", "a = b c d"] {
            assert_eq!(check(wrong), None, "{wrong}");
        }
    }
}
