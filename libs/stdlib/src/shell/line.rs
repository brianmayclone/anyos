//! What the shells do with a line before they look for its command

use super::{expand_args, split_pipe_segments, tokenize};
use crate::{String, Vec};

/// The words of a line, expanded once: `$(command)` runs in here. The programs
/// of a pipeline expand their own words when they start, so its words stay as
/// they are.
pub fn expand_line(line: &str, cwd: &str) -> Vec<String> {
    if split_pipe_segments(line).len() > 1 {
        return tokenize(line);
    }
    expand_args(line, cwd)
}

/// The line without `&` at its end, and whether there was one
pub fn split_background(line: &str) -> (&str, bool) {
    match line.strip_suffix('&') {
        Some(rest) if !rest.trim().is_empty() && !rest.ends_with('\\') => (rest.trim_end(), true),
        _ => (line, false),
    }
}
