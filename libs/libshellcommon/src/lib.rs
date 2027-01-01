// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
#![cfg_attr(not(feature = "host"), no_std)]

//! Shared shell functionality for Terminal and Shell applications.
//!
//! Provides: tab completion, environment loading, command history,
//! prompt generation, input line editing, directory listing helpers,
//! and a full shell interpreter with builtins.

// Tests on the build computer need only the scripts.
#[cfg(not(feature = "host"))]
mod interactive;
#[cfg(not(feature = "host"))]
pub mod interpreter;
mod line_ends;
mod script;
pub mod test_command;
#[cfg(all(test, feature = "host"))]
mod tests;
mod typed;

#[cfg(not(feature = "host"))]
pub use interactive::*;
pub use line_ends::complete_line_ends;
pub use script::*;
pub use typed::keep_blocks_whole;
// ─── Constants ──────────────────────────────────────────────────────────────

/// Standard POSIX-like builtin command names for completion.
pub const BUILTIN_COMMANDS: &[&str] = &[
    ".", "alias", "bg", "break", "cd", "clear", "command", "continue", "echo", "eval", "exec",
    "exit", "export", "false", "fg", "getopts", "hash", "help", "jobs", "kill", "local", "printf",
    "pwd", "read", "readonly", "reboot", "return", "set", "shift", "shutdown", "source", "su",
    "test", "times", "trap", "true", "type", "ulimit", "umask", "uname", "unalias", "unset",
    "wait",
];

/// Maximum history entries before oldest are dropped.
pub const HISTORY_MAX: usize = 500;

/// Default history file name (relative to $HOME).
const HISTORY_FILENAME: &str = ".anysh_history";

pub use anyos_std::shell::{split_logical_operators, LogicalOp};
