use alloc::string::String;
use alloc::vec;
use crate::events::TextChangedEvent;
use crate::{events, lib, Control, Widget, KIND_RICH_TEXT_EDITOR};

leaf_control!(RichTextEditor, KIND_RICH_TEXT_EDITOR);

/// Formatting properties of `RichTextEditor::set_prop` / `prop`.
#[derive(Clone, Copy)]
#[repr(u32)]
pub enum RichProp {
    Bold = 1,
    Italic = 2,
    Underline = 3,
    Strike = 4,
    /// 0xAARRGGBB, 0 = default text color.
    Color = 5,
    /// Logical pixels, 0 = editor default.
    Size = 6,
    /// 0 = sans-serif, 1 = monospace.
    Font = 7,
    /// 0 left, 1 center, 2 right.
    Align = 8,
    /// 0 none, 1 bullet, 2 numbered.
    List = 9,
    /// Quote nesting level.
    Quote = 10,
    Indent = 11,
}

const OP_UNDO: u32 = 1;
const OP_REDO: u32 = 2;
const OP_CLEAR_FORMAT: u32 = 3;
const OP_CUT: u32 = 4;
const OP_COPY: u32 = 5;
const OP_PASTE: u32 = 6;
const OP_SELECT_ALL: u32 = 7;
const OP_CAN_UNDO: u32 = 8;
const OP_CAN_REDO: u32 = 9;
const OP_HAS_SELECTION: u32 = 10;

impl RichTextEditor {
    pub fn new() -> Self {
        let id = (lib().create_control)(KIND_RICH_TEXT_EDITOR, core::ptr::null(), 0);
        Self {
            ctrl: Control { id },
        }
    }

    /// Replace the content with plain text (`>` prefixes become quotes).
    pub fn set_plain_text(&self, text: &str) {
        (lib().richtext_set_text)(self.ctrl.id, text.as_ptr(), text.len() as u32);
    }

    pub fn set_html(&self, html: &str) {
        (lib().richtext_set_html)(self.ctrl.id, html.as_ptr(), html.len() as u32);
    }

    fn read(&self, f: impl Fn(*mut u8, u32) -> u32) -> String {
        let need = f(core::ptr::null_mut(), 0) as usize;
        if need == 0 {
            return String::new();
        }
        let mut buf = vec![0u8; need];
        let got = f(buf.as_mut_ptr(), need as u32) as usize;
        buf.truncate(got.min(need));
        String::from_utf8(buf).unwrap_or_default()
    }

    /// Content as an HTML fragment.
    pub fn html(&self) -> String {
        let id = self.ctrl.id;
        self.read(|p, n| (lib().richtext_get_html)(id, p, n))
    }

    /// Content as plain text, wrapped at `wrap` columns (0 = no wrapping).
    pub fn plain_text(&self, wrap: u32) -> String {
        let id = self.ctrl.id;
        self.read(|p, n| (lib().richtext_get_text)(id, p, n, wrap))
    }

    pub fn insert_text(&self, text: &str) {
        (lib().richtext_insert_text)(self.ctrl.id, text.as_ptr(), text.len() as u32);
    }

    pub fn set_prop(&self, prop: RichProp, value: u32) {
        (lib().richtext_set_prop)(self.ctrl.id, prop as u32, value);
    }

    pub fn prop(&self, prop: RichProp) -> i32 {
        (lib().richtext_get_prop)(self.ctrl.id, prop as u32)
    }

    /// Toggle a boolean attribute (bold, italic, ...) on the selection.
    pub fn toggle(&self, prop: RichProp) {
        let on = self.prop(prop) == 0;
        self.set_prop(prop, on as u32);
    }

    /// Link the selection to `url`; an empty URL removes the link.
    pub fn set_link(&self, url: &str) {
        (lib().richtext_set_link)(self.ctrl.id, url.as_ptr(), url.len() as u32);
    }

    /// URL of the link at the caret/selection ("" if none).
    pub fn link(&self) -> String {
        let id = self.ctrl.id;
        self.read(|p, n| (lib().richtext_get_link)(id, p, n))
    }

    pub fn undo(&self) -> bool {
        (lib().richtext_edit)(self.ctrl.id, OP_UNDO) != 0
    }
    pub fn redo(&self) -> bool {
        (lib().richtext_edit)(self.ctrl.id, OP_REDO) != 0
    }
    pub fn clear_formatting(&self) {
        (lib().richtext_edit)(self.ctrl.id, OP_CLEAR_FORMAT);
    }
    pub fn cut(&self) -> bool {
        (lib().richtext_edit)(self.ctrl.id, OP_CUT) != 0
    }
    pub fn copy(&self) -> bool {
        (lib().richtext_edit)(self.ctrl.id, OP_COPY) != 0
    }
    pub fn paste(&self) -> bool {
        (lib().richtext_edit)(self.ctrl.id, OP_PASTE) != 0
    }
    pub fn select_all(&self) {
        (lib().richtext_edit)(self.ctrl.id, OP_SELECT_ALL);
    }
    pub fn can_undo(&self) -> bool {
        (lib().richtext_edit)(self.ctrl.id, OP_CAN_UNDO) != 0
    }
    pub fn can_redo(&self) -> bool {
        (lib().richtext_edit)(self.ctrl.id, OP_CAN_REDO) != 0
    }
    pub fn has_selection(&self) -> bool {
        (lib().richtext_edit)(self.ctrl.id, OP_HAS_SELECTION) != 0
    }

    pub fn set_read_only(&self, read_only: bool) {
        (lib().richtext_set_read_only)(self.ctrl.id, read_only as u32);
    }

    /// Move the caret to the start of the document.
    pub fn caret_to_start(&self) {
        (lib().richtext_move_caret)(self.ctrl.id, 0);
    }
    pub fn caret_to_end(&self) {
        (lib().richtext_move_caret)(self.ctrl.id, 1);
    }

    /// Replace the signature block: a "-- " separator line followed by
    /// `sig` (HTML if `is_html`, else plain text). Empty `sig` removes it.
    pub fn set_signature(&self, sig: &str, is_html: bool) {
        (lib().richtext_set_signature)(self.ctrl.id, sig.as_ptr(), sig.len() as u32, is_html as u32);
    }

    pub fn has_signature(&self) -> bool {
        (lib().richtext_has_signature)(self.ctrl.id) != 0
    }

    pub fn char_count(&self) -> u32 {
        (lib().richtext_char_count)(self.ctrl.id)
    }

    pub fn on_text_changed(&self, mut f: impl FnMut(&TextChangedEvent) + 'static) {
        let (thunk, ud) = events::register(move |id, _| f(&TextChangedEvent { id }));
        (lib().on_change_fn)(self.ctrl.id, thunk, ud);
    }
}
