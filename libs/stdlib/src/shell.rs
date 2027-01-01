//! Shared POSIX-style shell utilities.
//!
//! Used by both `terminal` (GUI) and `textmode_console` (nogui) to avoid
//! duplicating tokenization, expansion, redirect parsing, and pipeline
//! execution logic.
//!
//! # Pipeline execution
//! [`run_pipeline`] spawns all commands in a `cmd1 | cmd2 | cmd3` pipeline,
//! wiring up intermediate named pipes, and returns the last process TID plus
//! the display pipe ID.  The caller is responsible for draining the display
//! pipe and closing all pipes when done.
//!
//! # Redirect parsing
//! [`parse_redirects`] and [`parse_input_redirect`] strip redirect operators
//! from a command line and return the cleaned command together with a
//! [`Redirect`] / [`InputRedirect`] descriptor.  Use [`write_redirect`] to
//! flush captured output to the target file.

use crate::{String, Vec};

mod arithmetic;
mod expand;
mod glob;
mod line;
#[cfg(not(feature = "host"))]
mod pipeline;
#[cfg(not(feature = "host"))]
mod redirect;
#[cfg(not(feature = "host"))]
mod resolve;
#[cfg(not(feature = "host"))]
mod substitution;

pub use crate::shell_line::{
    parse_heredoc, split_background, split_logical_operators, split_pipe_segments, tokenize, unquoted, InputRedirect, LogicalOp,
    Redirect,
};
pub use expand::{assignment, expand_args, expand_command, expand_tilde, expand_vars, home_folder};
pub use line::expand_line;
pub use glob::{glob_match, has_glob_chars};
#[cfg(not(feature = "host"))]
pub use pipeline::{
    create_job_pipe, has_pipe, open_job_files, spawn_background, run_pipeline, run_pipeline_apart, run_pipeline_err, spawn_job, InputFeed, PipelineError, PipelineResult, spawn_here,
};
#[cfg(not(feature = "host"))]
pub use redirect::{finish_redirect, open_redirect, parse_input_redirect, parse_redirects, write_redirect, FileOutput, PIPE_ROOM};
#[cfg(not(feature = "host"))]
pub use resolve::{is_app, program, resolve_cmd_path, resolve_from_applications, resolve_from_path};
#[cfg(not(feature = "host"))]
pub use substitution::{capture_command_output, on_substitution_errors};

/// Tests on the build computer start no programs.
#[cfg(feature = "host")]
mod substitution {
    pub fn capture_command_output(_command: &str) -> crate::String {
        crate::String::new()
    }
}

/// Re-join tokens into a shell-safe string (quote tokens containing spaces).
pub fn join(tokens: &[String]) -> String {
    let mut parts: Vec<String> = Vec::new();
    for token in tokens {
        if token.is_empty()
            || token.contains(' ')
            || token.contains('\t')
            || token.contains('"')
            || token.contains('\'')
            || token.contains('\\')
        {
            let mut q = String::with_capacity(token.len() + 2);
            q.push('"');
            for ch in token.chars() {
                if ch == '"' || ch == '\\' {
                    q.push('\\');
                }
                q.push(ch);
            }
            q.push('"');
            parts.push(q);
        } else {
            parts.push(token.clone());
        }
    }
    parts.join(" ")
}
