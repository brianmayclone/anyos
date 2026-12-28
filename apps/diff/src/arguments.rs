//! What was given on the command line.

use anyos_std::{String, Vec};

pub(crate) struct CliArgs {
    pub(crate) left_path: String,
    pub(crate) right_path: String,
    pub(crate) left_label: String,
    pub(crate) right_label: String,
    pub(crate) output_path: String,
    pub(crate) auto_compare: bool,
}

pub(crate) fn parse_args(raw: &str) -> CliArgs {
    let raw = raw.trim();
    let mut args = CliArgs {
        left_path: String::new(),
        right_path: String::new(),
        left_label: String::new(),
        right_label: String::new(),
        output_path: String::new(),
        auto_compare: false,
    };
    if raw.is_empty() {
        return args;
    }

    // Split into tokens
    let mut tokens: Vec<&str> = Vec::new();
    let mut rest = raw;
    while !rest.is_empty() {
        rest = rest.trim_start();
        if rest.is_empty() {
            break;
        }
        // Quotes keep names with spaces together.
        if let Some((token, after)) = rest.strip_prefix('"').and_then(|r| r.split_once('"')) {
            tokens.push(token);
            rest = after;
        } else if let Some(pos) = rest.find(' ') {
            tokens.push(&rest[..pos]);
            rest = &rest[pos + 1..];
        } else {
            tokens.push(rest);
            break;
        }
    }

    let mut i = 0;
    let mut positional = 0;
    while i < tokens.len() {
        let tok = tokens[i];
        if tok == "--label-left" || tok == "--ll" {
            if i + 1 < tokens.len() {
                args.left_label = String::from(tokens[i + 1]);
                i += 2;
                continue;
            }
        } else if tok == "--label-right" || tok == "--lr" {
            if i + 1 < tokens.len() {
                args.right_label = String::from(tokens[i + 1]);
                i += 2;
                continue;
            }
        } else if tok == "--output" || tok == "-o" {
            if i + 1 < tokens.len() {
                args.output_path = String::from(tokens[i + 1]);
                i += 2;
                continue;
            }
        } else if tok == "--auto-compare" || tok == "-a" {
            args.auto_compare = true;
            i += 1;
            continue;
        } else if !tok.starts_with('-') {
            if positional == 0 {
                args.left_path = String::from(tok);
            } else if positional == 1 {
                args.right_path = String::from(tok);
            }
            positional += 1;
        }
        i += 1;
    }
    args
}
