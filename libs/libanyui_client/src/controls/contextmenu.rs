use crate::events::SelectionChangedEvent;
use crate::{events, lib, Container, Control, Widget, KIND_CONTEXT_MENU};

container_control!(ContextMenu, KIND_CONTEXT_MENU);

impl ContextMenu {
    /// Create a context menu with pipe-separated item labels, e.g. `"Cut|Copy|Paste"`.
    /// Prefix an item with `\u{1d}` to mark it disabled, e.g. `"\u{1d}Paste"`.
    /// Use `"@copy\x1fCopy"` for an explicit name from ico.pak after the disabled prefix.
    pub fn new(items: &str) -> Self {
        let id = (lib().create_control)(KIND_CONTEXT_MENU, items.as_ptr(), items.len() as u32);
        Self {
            container: Container {
                ctrl: Control { id },
            },
        }
    }

    /// Open the menu where a tray icon was clicked last. No window is needed.
    pub fn open_at_tray(&self) -> bool {
        lib().open_tray_menu.is_some_and(|open| open(self.container.ctrl.id) != 0)
    }

    /// Called when a menu item is clicked. `index` is the 0-based item position.
    pub fn on_item_click(&self, mut f: impl FnMut(&SelectionChangedEvent) + 'static) {
        let (thunk, ud) = events::register(move |id, _| {
            let index = Control::from_id(id).get_state();
            f(&SelectionChangedEvent { id, index });
        });
        (lib().on_click_fn)(self.container.ctrl.id, thunk, ud);
    }

    /// Called when the menu is gone, after `on_item_click` if an item was chosen.
    pub fn on_close(&self, mut f: impl FnMut() + 'static) {
        let (thunk, ud) = events::register(move |_, _| f());
        (lib().on_event_fn)(self.container.ctrl.id, crate::EVENT_CLOSE, thunk, ud);
    }
}
