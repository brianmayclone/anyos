//! Commands of the design surfaces. They go to the one in front: a form or a
//! window of GTK. Also the choice between the surface and the text of a file.
use super::commands::{open_file, reopen_active};
use super::designer::windows_forms;
use super::{form_editor, window_editor};
use crate::app;
use alloc::string::String;
use libanyui_client as ui;

/// The user wants to see this file as text.
pub fn is_text(file: &str) -> bool {
    app().text_files.iter().any(|f| f == file)
}

/// Shows the file in front as text. The surface is gone afterwards, so this
/// waits for the end of the callback.
pub fn show_text_soon(file: &str) {
    let file = String::from(file);
    let timer = alloc::rc::Rc::new(core::cell::Cell::new(0));
    let own = timer.clone();
    timer.set(ui::set_timer(1, move || {
        ui::kill_timer(own.get());
        app().text_files.push(file.clone());
        // Changed text may no longer fit what undo knows.
        window_editor::leave(&file);
        form_editor::forget(&file);
        reopen_active();
    }));
}

/// The file with the window that belongs to a file shown as text: itself, or
/// the one beside the code of a form in C#.
pub fn window_of(file: &str) -> Option<String> {
    if file.ends_with(".ui") || windows_forms::is_form_file(file) {
        return Some(String::from(file));
    }
    let form = alloc::format!("{}.Designer.cs", file.strip_suffix(".cs")?);
    crate::util::path::exists(&form).then_some(form)
}

/// From the text to the window. Tells whether there is one.
pub fn show_window(file: &str) -> bool {
    let Some(window) = window_of(file) else { return false };
    app().text_files.retain(|f| *f != window);
    if window != file {
        open_file(&window);
        // It may have been open as text.
        if app().editor_view.designer_surface(&window).is_none() && super::designer::load_designer(&window).is_some() {
            reopen_active();
        }
        return app().editor_view.designer_surface(&window).is_some();
    }
    if window_editor::load(&window).is_none() && super::designer::load_designer(&window).is_none() {
        return false;
    }
    reopen_active();
    true
}

macro_rules! to_the_front {
    ($($(#[$doc:meta])* $name:ident($($value:ident: $kind:ty),*) $(-> $result:ty)?;)*) => {$(
        $(#[$doc])*
        pub fn $name($($value: $kind),*) $(-> $result)? {
            if window_editor::is_active() { window_editor::$name($($value),*) } else { form_editor::$name($($value),*) }
        }
    )*};
}

to_the_front! {
    /// The keys belong to the surface and not to a field beside it.
    has_keys() -> bool;
    undo();
    redo();
    copy() -> bool;
    cut();
    paste();
    duplicate();
    select_all();
    escape();
    delete_selected();
    nudge(dx: i32, dy: i32, resize: bool);
    set_property(property: &str, value: &str);
    set_event(event: &str, handler: &str);
    /// Chosen in the list of elements.
    select_element(name: Option<&str>);
}
