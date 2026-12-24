//! Commands of the design surfaces. They go to the one in front: a form of
//! anyOS or a window of GTK.
use super::{form_editor, window_editor};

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
