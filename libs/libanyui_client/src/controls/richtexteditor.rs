use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use crate::events::{SubmitEvent, TextChangedEvent};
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
    /// 0 left, 1 center, 2 right, 3 both edges.
    Align = 8,
    /// 0 none, 1 bullet, 2 numbered, 3 a, 4 A, 5 i, 6 I.
    List = 9,
    /// Quote nesting level.
    Quote = 10,
    Indent = 11,
    /// Height of the whole text in logical pixels. Read only.
    Height = 12,
    /// 0 a message, 1 a formatted document, 2 a text file. A document has tabs
    /// and tables, and `Indent` counts half inches.
    Document = 13,
    /// Colour behind the letters, 0 = none.
    Background = 14,
    /// The exact size of the letters.
    HalfPoints = 15,
    Super = 16,
    Sub = 17,
    /// Height of the lines in 240ths, 0 = usual.
    Line = 18,
    /// Space around paragraphs in twips, 1440 to the inch.
    Before = 19,
    After = 20,
    /// 1 with the caret in a table. This and the rest are read only.
    InTable = 21,
    /// Words of the selection, or of the whole text without one.
    Words = 22,
    Letters = 23,
    /// Another number after each change.
    Version = 24,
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
const OP_ADD_ROW: u32 = 11;
const OP_DELETE_ROW: u32 = 12;
const OP_DELETE_TABLE: u32 = 13;
const OP_PASTE_PLAIN: u32 = 14;
const OP_PAGE_BREAK: u32 = 15;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RtfError {
    NotRtf,
    TooLarge,
}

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

    fn bytes(&self, f: impl Fn(*mut u8, u32) -> u32) -> Vec<u8> {
        let mut data = vec![0u8; f(core::ptr::null_mut(), 0) as usize];
        let length = f(data.as_mut_ptr(), data.len() as u32) as usize;
        data.truncate(length);
        data
    }

    /// Shows an RTF file and tells what `rtf` would not contain, as flags of
    /// `librtf::Losses`. An error leaves the text as it was.
    pub fn set_rtf(&self, data: &[u8]) -> Result<u32, RtfError> {
        match (lib().richtext_set_rtf)(self.ctrl.id, data.as_ptr(), data.len() as u32) {
            -2 => Err(RtfError::TooLarge),
            losses if losses < 0 => Err(RtfError::NotRtf),
            losses => Ok(losses as u32),
        }
    }

    pub fn rtf(&self) -> Vec<u8> {
        let id = self.ctrl.id;
        self.bytes(|p, n| (lib().richtext_get_rtf)(id, p, n))
    }

    /// Shows exactly this text. False if it is too long.
    pub fn set_lines(&self, text: &str) -> bool {
        (lib().richtext_set_lines)(self.ctrl.id, text.as_ptr(), text.len() as u32) != 0
    }

    /// The text without additions such as the numbers of lists.
    pub fn lines(&self) -> String {
        let id = self.ctrl.id;
        self.read(|p, n| (lib().richtext_get_lines)(id, p, n))
    }

    pub fn selected_text(&self) -> String {
        let id = self.ctrl.id;
        self.read(|p, n| (lib().richtext_get_selected)(id, p, n))
    }

    pub fn set_font_name(&self, name: &str) {
        (lib().richtext_set_font_name)(self.ctrl.id, name.as_ptr(), name.len() as u32);
    }

    pub fn font_name(&self) -> String {
        let id = self.ctrl.id;
        self.read(|p, n| (lib().richtext_get_font_name)(id, p, n))
    }

    /// False in a table, which cannot hold another one.
    pub fn insert_table(&self, rows: u32, columns: u32) -> bool {
        (lib().richtext_insert_table)(self.ctrl.id, rows, columns) != 0
    }
    pub fn add_row(&self) -> bool {
        (lib().richtext_edit)(self.ctrl.id, OP_ADD_ROW) != 0
    }
    pub fn delete_row(&self) -> bool {
        (lib().richtext_edit)(self.ctrl.id, OP_DELETE_ROW) != 0
    }
    pub fn delete_table(&self) -> bool {
        (lib().richtext_edit)(self.ctrl.id, OP_DELETE_TABLE) != 0
    }
    pub fn insert_page_break(&self) -> bool {
        (lib().richtext_edit)(self.ctrl.id, OP_PAGE_BREAK) != 0
    }
    /// Pastes the text of the clipboard without its formatting.
    pub fn paste_plain(&self) -> bool {
        (lib().richtext_edit)(self.ctrl.id, OP_PASTE_PLAIN) != 0
    }

    /// The text on pages of this size in logical pixels.
    pub fn pages(&self, width: u32, height: u32) -> super::RichPages {
        let id = self.ctrl.id;
        super::RichPages { data: self.bytes(|p, n| (lib().richtext_pages)(id, width, height, p, n)) }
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

    /// Content as HTML with images embedded as `data:` URIs (for storage).
    pub fn html_embedded(&self) -> String {
        let id = self.ctrl.id;
        self.read(|p, n| (lib().richtext_get_html_embedded)(id, p, n))
    }

    /// Insert an inline image from PNG/JPEG/GIF file bytes at the caret.
    /// Returns false for unsupported or too large images.
    pub fn insert_image(&self, data: &[u8]) -> bool {
        (lib().richtext_insert_image)(self.ctrl.id, data.as_ptr(), data.len() as u32) != 0
    }

    /// Make an image available to `cid:<cid>` references of the next `set_html`.
    pub fn add_resource(&self, cid: &str, data: &[u8]) -> bool {
        (lib().richtext_add_resource)(
            self.ctrl.id,
            cid.as_ptr(),
            cid.len() as u32,
            data.as_ptr(),
            data.len() as u32,
        ) != 0
    }

    /// Images referenced by the text as `(content id, mime type, file bytes)`.
    /// Their `<img src="cid:...">` references appear in `html()`.
    pub fn images(&self) -> alloc::vec::Vec<(String, String, alloc::vec::Vec<u8>)> {
        let id = self.ctrl.id;
        let n = (lib().richtext_image_count)(id);
        let mut out = alloc::vec::Vec::new();
        for i in 0..n {
            let cid = self.read(|p, c| (lib().richtext_image_info)(id, i, 0, p, c));
            let mime = self.read(|p, c| (lib().richtext_image_info)(id, i, 1, p, c));
            let len = (lib().richtext_image_info)(id, i, 2, core::ptr::null_mut(), 0) as usize;
            let mut data = vec![0u8; len];
            if len > 0 {
                (lib().richtext_image_info)(id, i, 2, data.as_mut_ptr(), len as u32);
            }
            out.push((cid, mime, data));
        }
        out
    }

    /// Select the next (or previous) occurrence of `text`; false if none.
    pub fn find(&self, text: &str, match_case: bool, backwards: bool) -> bool {
        let flags = match_case as u32 | (backwards as u32) << 1;
        (lib().richtext_find)(self.ctrl.id, text.as_ptr(), text.len() as u32, flags) != 0
    }

    /// Selects the next occurrence, which can be the selected text itself.
    pub fn find_here(&self, text: &str, match_case: bool) -> bool {
        (lib().richtext_find)(self.ctrl.id, text.as_ptr(), text.len() as u32, match_case as u32 | 4) != 0
    }

    pub fn count_matches(&self, text: &str, match_case: bool) -> u32 {
        (lib().richtext_count)(self.ctrl.id, text.as_ptr(), text.len() as u32, match_case as u32)
    }

    /// Replace the selected match (then select the next); returns 1 if replaced.
    pub fn replace_current(&self, text: &str, with: &str, match_case: bool) -> u32 {
        (lib().richtext_replace)(
            self.ctrl.id,
            text.as_ptr(),
            text.len() as u32,
            with.as_ptr(),
            with.len() as u32,
            match_case as u32,
            0,
        )
    }

    /// Replace every occurrence; returns the count.
    pub fn replace_all(&self, text: &str, with: &str, match_case: bool) -> u32 {
        (lib().richtext_replace)(
            self.ctrl.id,
            text.as_ptr(),
            text.len() as u32,
            with.as_ptr(),
            with.len() as u32,
            match_case as u32,
            1,
        )
    }

    /// Handle Ctrl+Enter without inserting a paragraph. Plain Enter keeps editing.
    pub fn on_submit(&self, mut f: impl FnMut(&SubmitEvent) + 'static) {
        let (thunk, ud) = events::register(move |id, _| f(&SubmitEvent { id }));
        (lib().on_submit_fn)(self.ctrl.id, thunk, ud);
    }

    pub fn on_text_changed(&self, mut f: impl FnMut(&TextChangedEvent) + 'static) {
        let (thunk, ud) = events::register(move |id, _| f(&TextChangedEvent { id }));
        (lib().on_change_fn)(self.ctrl.id, thunk, ud);
    }
}
