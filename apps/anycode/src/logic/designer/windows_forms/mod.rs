//! Forms of Windows Forms projects in C#. The form is the method
//! `InitializeComponent` in `NAME.Designer.cs`; there is no other file for it.
//! Only statements that belong to a change are touched, all others stay as they
//! are, also those the designer does not know.
use super::*;

mod catalog;
mod class;
mod handlers;
mod lexer;
mod read;
mod values;
mod write;

#[cfg(test)]
mod tests;

pub use catalog::{dress_new, event_data, event_rows, main_event, name_begin, property_rows, shown_text, usual_handler, TOOLBOX};
pub use handlers::{code_file, ensure_handler, rename_in_code, signature};
pub use read::read;
pub use write::write;

pub fn is_form_file(path: &str) -> bool {
    const ENDING: &str = ".designer.cs";
    path.len() > ENDING.len() && path.is_char_boundary(path.len() - ENDING.len())
        && path[path.len() - ENDING.len()..].eq_ignore_ascii_case(ENDING)
}
