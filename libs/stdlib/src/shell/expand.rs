//! Variables, `~` and whole argument lists.

use crate::shell_line::{split_marked, tokenize, unmark, EMPTY, LITERAL, QUOTED};
use crate::{env, format, process, String, Vec};
use super::arithmetic::eval_arithmetic;
use super::glob::expand_globs_vec;
use super::substitution::capture_command_output;

/// The folder of the signed-in user, where `cd` alone leads. "/" without one.
pub fn home_folder() -> String {
    let home = expand_tilde("~");
    if home.starts_with('/') { home } else { String::from("/") }
}

/// Expand `~` or `~/` to the HOME env var value.
pub fn expand_tilde(token: &str) -> String {
    if !token.starts_with('~') {
        return String::from(token);
    }
    let mut home_buf = [0u8; 128];
    let hlen = env::get("HOME", &mut home_buf);
    if hlen == u32::MAX || hlen == 0 {
        return String::from(token);
    }
    let home = core::str::from_utf8(&home_buf[..hlen as usize]).unwrap_or("");
    if token.len() == 1 {
        String::from(home)
    } else if token.as_bytes()[1] == b'/' {
        format!("{}{}", home, &token[1..])
    } else {
        String::from(token)
    }
}

/// Between the words of an inserted text, see [`expand_args`].
const FIELD: char = '\u{3}';

/// Expand `$VAR`, `${VAR}`, `$(cmd)`, `` `cmd` ``, `$$`, `$?` in a single token.
pub fn expand_vars(token: &str) -> String {
    expand_inserted(token, false)
}

/// Puts a mark before the characters that a later expansion would replace.
fn literal(text: &str) -> String {
    let mut marked = String::new();
    for c in text.chars() {
        if "~*?[".contains(c) {
            marked.push(LITERAL);
        }
        marked.push(c);
    }
    marked
}

/// With `fields`, white space of a text inserted outside of quotes becomes
/// [`FIELD`]. Text inserted inside of quotes is never changed any more.
fn expand_inserted(token: &str, fields: bool) -> String {
    let bytes = token.as_bytes();
    let len = bytes.len();
    let mut result = String::new();
    let mut i = 0;
    while i < len {
        let quoted = bytes[i] == QUOTED as u8 && i + 1 < len;
        i += quoted as usize;
        let inserts = matches!(bytes[i], b'$' | b'`');
        let before = result.len();
        if bytes[i] == LITERAL as u8 && i + 1 < len {
            // Quoted: the mark stays for the expansions that follow.
            result.push(LITERAL);
            let c = token[i + 1..].chars().next().unwrap_or(' ');
            result.push(c);
            i += 1 + c.len_utf8();
        } else if bytes[i] == b'$' && i + 1 < len {
            if bytes[i + 1] == b'(' && i + 2 < len && bytes[i + 2] == b'(' {
                let start = i + 3;
                let mut end = start;
                while end + 1 < len && !(bytes[end] == b')' && bytes[end + 1] == b')') {
                    end += 1;
                }
                if end + 1 < len {
                    result.push_str(&format!("{}", eval_arithmetic(&token[start..end])));
                    i = end + 2;
                } else {
                    result.push('$');
                    result.push('(');
                    result.push('(');
                    i = start;
                }
            } else if bytes[i + 1] == b'(' {
                let start = i + 2;
                let mut depth = 1;
                let mut end = start;
                while end < len && depth > 0 {
                    if bytes[end] == b'(' {
                        depth += 1;
                    }
                    if bytes[end] == b')' {
                        depth -= 1;
                    }
                    if depth > 0 {
                        end += 1;
                    }
                }
                if depth == 0 {
                    result.push_str(&capture_command_output(&unmark(&token[start..end])));
                    i = end + 1;
                } else {
                    result.push('$');
                    result.push('(');
                    i = start;
                }
            } else if bytes[i + 1] == b'{' {
                let start = i + 2;
                let mut end = start;
                while end < len && bytes[end] != b'}' {
                    end += 1;
                }
                if end < len {
                    result.push_str(&expand_braced_param(&token[start..end]));
                    i = end + 1;
                } else {
                    result.push('$');
                    result.push('{');
                    i = start;
                }
            } else if bytes[i + 1] == b'?' {
                let mut val_buf = [0u8; 32];
                let vlen = env::get("?", &mut val_buf);
                if vlen != u32::MAX {
                    if let Ok(v) = core::str::from_utf8(&val_buf[..vlen as usize]) {
                        result.push_str(v);
                    }
                } else {
                    result.push('0');
                }
                i += 2;
            } else if bytes[i + 1] == b'@' {
                let mut val_buf = [0u8; 512];
                let vlen = env::get("@", &mut val_buf);
                if vlen != u32::MAX {
                    if let Ok(v) = core::str::from_utf8(&val_buf[..vlen as usize]) {
                        result.push_str(v);
                    }
                }
                i += 2;
            } else if bytes[i + 1] == b'*' {
                let mut val_buf = [0u8; 512];
                let vlen = env::get("@", &mut val_buf);
                if vlen != u32::MAX {
                    if let Ok(v) = core::str::from_utf8(&val_buf[..vlen as usize]) {
                        result.push_str(v);
                    }
                }
                i += 2;
            } else if bytes[i + 1] == b'#' {
                let mut val_buf = [0u8; 32];
                let vlen = env::get("#", &mut val_buf);
                if vlen != u32::MAX {
                    if let Ok(v) = core::str::from_utf8(&val_buf[..vlen as usize]) {
                        result.push_str(v);
                    }
                } else {
                    result.push('0');
                }
                i += 2;
            } else if bytes[i + 1] == b'!' {
                let mut val_buf = [0u8; 32];
                let vlen = env::get("!", &mut val_buf);
                if vlen != u32::MAX {
                    if let Ok(v) = core::str::from_utf8(&val_buf[..vlen as usize]) {
                        result.push_str(v);
                    }
                }
                i += 2;
            } else if bytes[i + 1] == b'-' {
                let mut val_buf = [0u8; 32];
                let vlen = env::get("-", &mut val_buf);
                if vlen != u32::MAX {
                    if let Ok(v) = core::str::from_utf8(&val_buf[..vlen as usize]) {
                        result.push_str(v);
                    }
                }
                i += 2;
            } else if bytes[i + 1] == b'$' {
                result.push_str(&format!("{}", process::getpid()));
                i += 2;
            } else {
                let start = i + 1;
                let mut end = start;
                while end < len && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
                    end += 1;
                }
                if end > start {
                    let var_name = &token[start..end];
                    let mut val_buf = [0u8; 512];
                    let vlen = env::get(var_name, &mut val_buf);
                    if vlen != u32::MAX {
                        if let Ok(v) = core::str::from_utf8(&val_buf[..vlen as usize]) {
                            result.push_str(v);
                        }
                    }
                    i = end;
                } else {
                    result.push('$');
                    i += 1;
                }
            }
        } else if bytes[i] == b'`' {
            let start = i + 1;
            let mut end = start;
            while end < len && bytes[end] != b'`' {
                end += 1;
            }
            if end < len {
                result.push_str(&capture_command_output(&unmark(&token[start..end])));
                i = end + 1;
            } else {
                result.push('`');
                i += 1;
            }
        } else {
            let c = token[i..].chars().next().unwrap_or(' ');
            result.push(c);
            i += c.len_utf8();
        }
        if inserts && (quoted || fields) {
            let text = result.split_off(before);
            if quoted {
                result.push_str(&literal(&text));
            } else {
                result.extend(text.chars().map(|c| if matches!(c, ' ' | '\t' | '\n') { FIELD } else { c }));
            }
        }
    }
    result
}

fn expand_braced_param(expr: &str) -> String {
    if let Some(name) = expr.strip_prefix('#') {
        return format!("{}", read_env(name).unwrap_or_default().len());
    }

    for op in [":-", ":=", ":?", ":+", "-", "=", "?", "+"] {
        if let Some(pos) = expr.find(op) {
            let name = expr[..pos].trim();
            let word = &expr[pos + op.len()..];
            let value = read_env(name);
            let is_set = value.is_some();
            let is_nonempty = value.as_ref().map(|v| !v.is_empty()).unwrap_or(false);
            let colon = op.starts_with(':');
            let use_default = if colon { !is_nonempty } else { !is_set };
            return match op {
                ":-" | "-" => {
                    if use_default {
                        expand_vars(word)
                    } else {
                        value.unwrap_or_default()
                    }
                }
                ":=" | "=" => {
                    if use_default {
                        let expanded = expand_vars(word);
                        env::set(name, &unmark(&expanded));
                        expanded
                    } else {
                        value.unwrap_or_default()
                    }
                }
                ":?" | "?" => {
                    if use_default {
                        String::new()
                    } else {
                        value.unwrap_or_default()
                    }
                }
                ":+" | "+" => {
                    if use_default {
                        String::new()
                    } else {
                        expand_vars(word)
                    }
                }
                _ => String::new(),
            };
        }
    }

    read_env(expr).unwrap_or_default()
}

pub(super) fn read_env(name: &str) -> Option<String> {
    let mut val_buf = [0u8; 512];
    let vlen = env::get(name, &mut val_buf);
    if vlen == u32::MAX {
        return None;
    }
    core::str::from_utf8(&val_buf[..vlen as usize])
        .ok()
        .map(String::from)
}

fn expand_vars_vec(tokens: Vec<String>) -> Vec<String> {
    let mut words = Vec::new();
    for token in tokens {
        if matches!(token.trim_start_matches(QUOTED), "$@" | "$*") {
            // The arguments of a script, each one a word as it was given.
            let args = read_env("@").unwrap_or_default();
            words.extend(tokenize(&args).iter().map(|arg| literal(arg)));
            continue;
        }
        let expanded = expand_inserted(&token, true);
        if expanded.contains(FIELD) {
            words.extend(expanded.split(FIELD).filter(|word| !word.is_empty()).map(String::from));
        } else if !expanded.is_empty() || token.contains([QUOTED, EMPTY]) {
            words.push(expanded);
        }
    }
    words
}

/// Expand a text that stays one word, such as a value or the name of a file.
pub(super) fn expand_word(text: &str) -> String {
    unmark(&expand_tilde(&expand_vars(&split_marked(text).concat())))
}

fn expand_tildes_vec(tokens: Vec<String>) -> Vec<String> {
    tokens.into_iter().map(|t| expand_tilde(&t)).collect()
}

/// Tokenize + expand vars + expand tildes + expand globs.
/// This is the canonical POSIX-style argument expansion pipeline.
/// Quoted text stays as it is, only `"$x"` still expands variables.
pub fn expand_args(raw: &str, cwd: &str) -> Vec<String> {
    if raw.is_empty() {
        return Vec::new();
    }
    let tokens = split_marked(raw);
    let tokens = expand_vars_vec(tokens);
    let tokens = expand_tildes_vec(tokens);
    expand_globs_vec(tokens, cwd).iter().map(|token| unmark(token)).collect()
}

/// `NAME=value` as the whole line, with the expanded value. Quotes and
/// `$(command)` may contain spaces.
pub fn assignment(line: &str) -> Option<(String, String)> {
    let tokens = split_marked(line);
    let [token] = tokens.as_slice() else { return None };
    let (name, value) = token.split_once('=')?;
    let mut chars = name.chars();
    if !chars.next().is_some_and(|c| c == '_' || c.is_ascii_alphabetic())
        || !chars.all(|c| c == '_' || c.is_ascii_alphanumeric())
    {
        return None;
    }
    Some((String::from(name), unmark(&expand_tilde(&expand_vars(value)))))
}
