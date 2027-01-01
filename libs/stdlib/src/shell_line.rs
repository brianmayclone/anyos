//! Splitting a command line. Used through `shell`; needs no system calls.

mod operators;
mod redirects;
mod windows;
mod words;

pub use operators::{split_background, split_logical_operators, split_pipe_segments, LogicalOp};
pub use redirects::{parse_heredoc, InputRedirect, Redirect};
pub(crate) use redirects::{parse_input_redirect, parse_redirects, parse_stage, StageOutputs};
pub use windows::windows_args;
pub use words::{tokenize, unquoted};
pub(crate) use words::{split_marked, unmark, EMPTY, LITERAL, QUOTED};
