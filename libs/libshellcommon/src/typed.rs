//! Loops and conditions that are typed as one line.
use anyos_std::shell::LogicalOp;
use anyos_std::{format, String, Vec};

const STARTS: [&str; 5] = ["for", "while", "until", "if", "case"];

/// The line of a terminal split at its operators, with everything from the
/// first loop or condition on as one command for `sh`. As a program of its
/// own it can be interrupted, but it cannot change the folder of the terminal.
pub fn keep_blocks_whole(mut chain: Vec<(LogicalOp, String)>) -> Vec<(LogicalOp, String)> {
    let starts = |part: &(LogicalOp, String)| STARTS.contains(&part.1.split_whitespace().next().unwrap_or(""));
    let Some(first) = chain.iter().position(starts) else { return chain };
    let mut text = String::new();
    for (i, (op, part)) in chain[first..].iter().enumerate() {
        text.push_str(match op {
            _ if i == 0 => "",
            LogicalOp::None => "",
            LogicalOp::And => "&&",
            LogicalOp::Or => "||",
            LogicalOp::Semicolon if anyos_std::shell::split_background(&chain[first + i - 1].1).1 => " ",
            LogicalOp::Semicolon => ";",
        });
        text.push_str(part);
    }
    chain.truncate(first + 1);
    chain[first].1 = format!("sh -c '{}'", text.replace('\'', "'\"'\"'"));
    chain
}
