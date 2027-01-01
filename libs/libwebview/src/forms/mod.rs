//! Forms, as far as the page itself does not handle them.
use super::*;

mod controls;
pub(crate) use controls::EditorSelection;
mod submission;
pub(crate) mod values;

#[cfg(all(test, feature = "host"))]
mod validation_tests;
