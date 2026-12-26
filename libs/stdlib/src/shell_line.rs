//! Splitting a command line. Used through `shell`; needs no system calls.

mod operators;
mod redirects;
mod words;

pub use operators::{split_logical_operators, split_pipe_segments, LogicalOp};
pub use redirects::{InputRedirect, Redirect};
pub(crate) use redirects::{parse_input_redirect, parse_redirects};
pub use words::{split_command, tokenize, unquoted};
pub(crate) use words::{split_marked, unmark, EMPTY, LITERAL, QUOTED};
