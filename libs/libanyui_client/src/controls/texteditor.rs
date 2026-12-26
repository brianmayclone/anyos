use crate::events;
use crate::{get_key_info, lib, Control, KeyEvent, Widget, EVENT_KEY, KIND_TEXT_EDITOR};

leaf_control!(TextEditor, KIND_TEXT_EDITOR);

/// Marks beside the line numbers. They can be combined.
pub const MARK_SET: u32 = 1;
/// Drawn hollow: the mark has no effect at the moment.
pub const MARK_IDLE: u32 = 2;
/// The mark has a condition.
pub const MARK_CONDITION: u32 = 4;
/// The line that comes next in a stopped program.
pub const MARK_HERE: u32 = 8;
/// The line of a caller on the stack.
pub const MARK_CALLER: u32 = 16;
/// A bookmark.
pub const MARK_NOTED: u32 = 32;

/// Upper and lower case count as different.
pub const FIND_CASE: u32 = 1;
/// Only whole words.
pub const FIND_WORD: u32 = 2;
/// The text is a regular expression as in JavaScript.
pub const FIND_PATTERN: u32 = 4;

/// Which match `TextEditor::find` selects.
#[derive(Clone, Copy, PartialEq)]
pub enum FindStep {
    /// None, only tell the state.
    Stay,
    /// The nearest one from the start of the selection on.
    Here,
    Next,
    Previous,
}

/// Where `TextEditor::add_carets` puts them.
#[derive(Clone, Copy, PartialEq)]
pub enum CaretCommand {
    Above,
    Below,
    /// The next place with the selected text. Without a selection it selects
    /// the name at the caret first.
    Next,
    /// All places with the selected text or the name at the caret.
    All,
}

/// What `TextEditor::edit_lines` does with whole lines.
#[derive(Clone, Copy, PartialEq)]
pub enum LineCommand {
    Up,
    Down,
    Duplicate,
    Delete,
    /// Comments the lines out, or in again if all of them are comments.
    Comment,
}

impl TextEditor {
    /// Create a new empty TextEditor with the given display size.
    pub fn new(w: u32, h: u32) -> Self {
        let id = (lib().create_control)(KIND_TEXT_EDITOR, core::ptr::null(), 0);
        (lib().set_size)(id, w, h);
        Self {
            ctrl: Control { id },
        }
    }

    /// Create a TextEditor and load text from a file.
    pub fn from_file(path: &str, w: u32, h: u32) -> Self {
        let te = Self::new(w, h);
        if let Ok(data) = anyos_std::fs::read_to_vec(path) {
            te.set_text_bytes(&data);
        }
        te
    }

    /// Set the editor text.
    pub fn set_text(&self, text: &str) {
        (lib().texteditor_set_text)(self.ctrl.id, text.as_ptr(), text.len() as u32);
    }

    /// Set the editor text from raw bytes.
    pub fn set_text_bytes(&self, data: &[u8]) {
        (lib().texteditor_set_text)(self.ctrl.id, data.as_ptr(), data.len() as u32);
    }

    /// Get the editor text into a buffer. Returns the number of bytes written.
    pub fn get_text(&self, buf: &mut [u8]) -> u32 {
        (lib().texteditor_get_text)(self.ctrl.id, buf.as_mut_ptr(), buf.len() as u32)
    }

    /// The whole text, whatever its length. None when memory is short.
    pub fn text_bytes(&self) -> Option<alloc::vec::Vec<u8>> {
        let mut buf = alloc::vec::Vec::new();
        let mut size = lib().texteditor_get_length.map_or(64 * 1024, |length| length(self.ctrl.id) as usize + 1);
        loop {
            buf.try_reserve_exact(size - buf.len()).ok()?;
            buf.resize(size, 0);
            let n = self.get_text(&mut buf) as usize;
            if n < size {
                buf.truncate(n);
                return Some(buf);
            }
            size *= 2;
        }
    }

    /// The whole text unless it is longer than this.
    pub fn text_up_to(&self, most: usize) -> Option<alloc::vec::Vec<u8>> {
        if lib().texteditor_get_length.is_some_and(|length| length(self.ctrl.id) as usize > most) {
            return None;
        }
        self.text_bytes().filter(|text| text.len() <= most)
    }

    /// One line, counted from 0.
    pub fn line(&self, row: u32) -> Option<alloc::vec::Vec<u8>> {
        let Some(get) = lib().texteditor_get_line else {
            return self.text_bytes()?.split(|b| *b == b'\n').nth(row as usize).map(<[u8]>::to_vec);
        };
        let mut buf = alloc::vec![0u8; 256];
        loop {
            let n = get(self.ctrl.id, row, buf.as_mut_ptr(), buf.len() as u32);
            if n == u32::MAX {
                return None;
            }
            if n as usize <= buf.len() {
                buf.truncate(n as usize);
                return Some(buf);
            }
            buf.resize(n as usize, 0);
        }
    }

    /// Load syntax highlighting from a .syn file path.
    pub fn load_syntax(&self, path: &str) {
        anyos_std::println!("[SYNTAX-CLIENT] reading file: '{}'", path);
        match anyos_std::fs::read_to_vec(path) {
            Ok(data) => {
                anyos_std::println!("[SYNTAX-CLIENT] read {} bytes from '{}'", data.len(), path);
                self.load_syntax_from_bytes(&data);
                anyos_std::println!("[SYNTAX-CLIENT] sent to server");
            }
            Err(_) => {
                anyos_std::println!("[SYNTAX-CLIENT] FAILED to read file: '{}'", path);
            }
        }
    }

    /// Load syntax highlighting from raw bytes.
    pub fn load_syntax_from_bytes(&self, data: &[u8]) {
        (lib().texteditor_set_syntax)(self.ctrl.id, data.as_ptr(), data.len() as u32);
    }

    /// Set cursor position (row, col).
    pub fn set_cursor(&self, row: u32, col: u32) {
        (lib().texteditor_set_cursor)(self.ctrl.id, row, col);
    }

    /// Get cursor position as (row, col).
    pub fn cursor(&self) -> (u32, u32) {
        let mut row = 0u32;
        let mut col = 0u32;
        (lib().texteditor_get_cursor)(self.ctrl.id, &mut row, &mut col);
        (row, col)
    }

    /// Set line height in pixels (minimum 12).
    pub fn set_line_height(&self, h: u32) {
        (lib().texteditor_set_line_height)(self.ctrl.id, h);
    }

    /// Set tab width in spaces (minimum 1).
    pub fn set_tab_width(&self, w: u32) {
        (lib().texteditor_set_tab_width)(self.ctrl.id, w);
    }

    /// Indent with tabs or with spaces. None does as the text does.
    pub fn set_indents_with_tabs(&self, tabs: Option<bool>) {
        self.set_option(0, tabs.map_or(0, |tabs| 1 + tabs as u32));
    }

    /// Show spaces as dots and tabs as lines.
    pub fn set_show_blanks(&self, show: bool) {
        self.set_option(1, show as u32);
    }

    /// Continue long lines in the next row instead of scrolling sideways.
    pub fn set_wraps(&self, wraps: bool) {
        self.set_option(2, wraps as u32);
    }

    /// Show at the right edge where marks, mistakes and changes are.
    pub fn set_overview(&self, on: bool) {
        self.set_option(3, on as u32);
    }

    /// Ctrl and the wheel arrive at the window as Ctrl and the keys + and -.
    pub fn set_wheel_zooms(&self, on: bool) {
        self.set_option(4, on as u32);
    }

    /// Keep the first lines of the blocks around the text at the top. A click
    /// on one goes there. Only for text with a syntax.
    pub fn set_keeps_headings(&self, on: bool) {
        self.set_option(5, on as u32);
    }

    /// Show the caret also while the text cannot be changed, for code that is
    /// read with the keyboard.
    pub fn set_reads_with_caret(&self, on: bool) {
        self.set_option(6, on as u32);
    }

    /// Marks lines that differ from an older text, in order: 1 is a new line,
    /// 2 a changed one, 3 a place above which lines are gone.
    pub fn set_changes(&self, changes: &[(u32, u32)]) {
        if let Some(set) = lib().texteditor_set_changes {
            let pairs: alloc::vec::Vec<u32> = changes.iter().flat_map(|c| [c.0, c.1]).collect();
            set(self.ctrl.id, pairs.as_ptr(), changes.len() as u32);
        }
    }

    /// Folds every block, or opens all.
    pub fn fold_all(&self, fold: bool) {
        if let Some(f) = lib().texteditor_fold_all {
            f(self.ctrl.id, fold as u32);
        }
    }

    /// Start and end of the selection as row and column in bytes. Both are the
    /// caret if nothing is selected.
    pub fn selection(&self) -> [(u32, u32); 2] {
        let mut range = [0; 4];
        if let Some(f) = lib().texteditor_selection {
            f(self.ctrl.id, range.as_mut_ptr(), 0);
        }
        [(range[0], range[1]), (range[2], range[3])]
    }

    /// Selects from one place to another, the caret stands at the second.
    pub fn select(&self, from: (u32, u32), to: (u32, u32)) {
        if let Some(f) = lib().texteditor_selection {
            f(self.ctrl.id, [from.0, from.1, to.0, to.1].as_mut_ptr(), 1);
        }
    }

    /// Colours names by what they stand for. For each line a count, then as
    /// many triples of start and end in bytes and the kind: 1 text, 2 type,
    /// 3 function, 4 constant, 5 keyword, 6 comment.
    pub fn set_names(&self, data: &[u32]) {
        if let Some(set) = lib().texteditor_set_names {
            set(self.ctrl.id, data.as_ptr(), data.len() as u32);
        }
    }

    fn set_option(&self, option: u32, value: u32) {
        if let Some(set) = lib().texteditor_set_option {
            set(self.ctrl.id, option, value);
        }
    }

    /// Show or hide line numbers.
    pub fn set_show_line_numbers(&self, show: bool) {
        (lib().texteditor_set_show_line_numbers)(self.ctrl.id, show as u32);
    }

    /// Set font (font_id, font_size).
    pub fn set_editor_font(&self, font_id: u32, size: u32) {
        (lib().texteditor_set_font)(self.ctrl.id, font_id, size);
    }

    /// Insert text at the current cursor position.
    pub fn insert_text(&self, text: &str) {
        (lib().texteditor_insert_text)(self.ctrl.id, text.as_ptr(), text.len() as u32);
    }

    /// Get the number of lines in the editor.
    pub fn line_count(&self) -> u32 {
        (lib().texteditor_get_line_count)(self.ctrl.id)
    }

    /// Copy selected text to system clipboard. Returns true if text was copied.
    pub fn copy(&self) -> bool {
        (lib().texteditor_copy)(self.ctrl.id) != 0
    }

    /// Cut selected text to system clipboard. Returns true if text was cut.
    pub fn cut(&self) -> bool {
        (lib().texteditor_cut)(self.ctrl.id) != 0
    }

    /// Paste from system clipboard at cursor position. Returns number of bytes pasted.
    pub fn paste(&self) -> u32 {
        (lib().texteditor_paste)(self.ctrl.id)
    }

    /// Select all text in the editor.
    pub fn select_all(&self) {
        (lib().texteditor_select_all)(self.ctrl.id);
    }

    /// Highlight a specific line with a background color (ARGB).
    ///
    /// Call `clear_highlights()` first, then add highlights for
    /// the lines you want (e.g., current RIP in a debugger).
    pub fn highlight_line(&self, line: u32, color: u32) {
        (lib().texteditor_highlight_line)(self.ctrl.id, line, color);
    }

    /// Colours the text of lines in place of the syntax definition.
    ///
    /// Replaces the colours of `gone` lines from `first` on. For each new line
    /// `data` holds a count, then as many pairs of an end in bytes and a colour
    /// (ARGB, 0 for the usual one). A line that is edited later uses the syntax
    /// definition until it gets new colours.
    pub fn set_line_colors(&self, first: u32, gone: u32, data: &[u32]) {
        (lib().texteditor_set_line_colors)(self.ctrl.id, first, gone, data.as_ptr(), data.len() as u32);
    }

    /// Background, text, selection, current line and line numbers (ARGB).
    /// 0 uses the colour of the system.
    pub fn set_palette(&self, colors: [u32; 5]) {
        (lib().texteditor_set_palette)(self.ctrl.id, colors.as_ptr());
    }

    /// Remove all line highlights.
    pub fn clear_highlights(&self) {
        (lib().texteditor_clear_highlights)(self.ctrl.id);
    }

    /// Add a diagnostic marker. Coordinates are zero-based.
    ///
    /// Severity: 0=error, 1=warning, 2=info, 3=hint.
    pub fn add_diagnostic(
        &self,
        line: u32,
        column: u32,
        end_line: u32,
        end_column: u32,
        severity: u32,
    ) {
        (lib().texteditor_add_diagnostic)(
            self.ctrl.id,
            line,
            column,
            end_line,
            end_column,
            severity,
        );
    }

    /// Remove all diagnostic markers from this editor.
    pub fn clear_diagnostics(&self) {
        (lib().texteditor_clear_diagnostics)(self.ctrl.id);
    }

    /// Set read-only mode. When enabled, text cannot be edited
    /// but navigation, selection, and copy still work.
    pub fn set_read_only(&self, read_only: bool) {
        (lib().texteditor_set_read_only)(self.ctrl.id, read_only as u32);
    }

    /// Scroll the view so the given line is visible (centered if possible).
    pub fn ensure_line_visible(&self, line: u32) {
        (lib().texteditor_ensure_line_visible)(self.ctrl.id, line);
    }

    /// Toggle folding for the block around the current cursor line.
    pub fn toggle_fold_at_cursor(&self) {
        if let Some(toggle_fold) = lib().texteditor_toggle_fold_at_cursor {
            toggle_fold(self.ctrl.id);
        }
    }

    /// While a list of suggestions is open next to the caret, up, down, enter,
    /// tab and escape only call the key-down handler.
    pub fn set_suggesting(&self, on: bool) {
        if let Some(set) = lib().texteditor_set_suggesting {
            set(self.ctrl.id, on as u32);
        }
    }

    /// Shift+Enter, Ctrl+Enter and Escape only call the key-down handler.
    pub fn set_submits(&self, on: bool) {
        if let Some(set) = lib().texteditor_set_suggesting {
            set(self.ctrl.id, 2 + on as u32);
        }
    }

    /// Lower left corner of the caret within the editor.
    pub fn caret_position(&self) -> (i32, i32) {
        let mut at = [0i32; 2];
        if let Some(get) = lib().texteditor_get_caret_position {
            get(self.ctrl.id, at.as_mut_ptr());
        }
        (at[0], at[1])
    }

    /// Row and column of the character under the pointer, None beside text.
    pub fn hovered(&self) -> Option<(u32, u32)> {
        let mut at = [0u32; 2];
        let get = lib().texteditor_get_hovered?;
        (get(self.ctrl.id, at.as_mut_ptr()) != 0).then_some((at[0], at[1]))
    }

    /// Replace the text between two (row, column) places as one undoable step.
    /// The caret ends up behind the new text.
    pub fn replace_range(&self, start: (u32, u32), end: (u32, u32), text: &str) {
        if let Some(replace) = lib().texteditor_replace_range {
            let range = [start.0, start.1, end.0, end.1];
            replace(self.ctrl.id, range.as_ptr(), text.as_ptr(), text.len() as u32);
        }
    }

    /// Marks all matches of a text, none if it is empty. Only its first line
    /// counts. For `flags` see `FIND_CASE`, `FIND_WORD` and `FIND_PATTERN`.
    /// False if the pattern is not valid.
    pub fn set_find(&self, text: &str, flags: u32) -> bool {
        lib().texteditor_set_find.is_none_or(|set| set(self.ctrl.id, text.as_ptr(), text.len() as u32, flags) != 0)
    }

    /// Selects a match. Returns its number from 1 on, 0 without one, and how
    /// many there are.
    pub fn find(&self, step: FindStep) -> (u32, u32) {
        let mut out = [0u32; 2];
        if let Some(find) = lib().texteditor_find {
            find(self.ctrl.id, step as u32, out.as_mut_ptr());
        }
        (out[0], out[1])
    }

    /// Replaces the selected match and selects the next one, or replaces all
    /// of them as one undoable step. Returns how many were replaced. For a
    /// pattern, `$1` stands for its first group and `$&` for the match.
    pub fn replace_found(&self, text: &str, all: bool) -> u32 {
        lib().texteditor_replace_found.map_or(0, |f| f(self.ctrl.id, text.as_ptr(), text.len() as u32, all as u32))
    }

    /// Changes the selected lines or the one with the caret. Returns whether
    /// the text is another one now. `on_text_changed` is not called.
    pub fn edit_lines(&self, command: LineCommand) -> bool {
        lib().texteditor_edit_lines.is_some_and(|f| f(self.ctrl.id, command as u32) != 0)
    }

    /// Takes the last change back. Returns whether the text is another one
    /// now. `on_text_changed` is not called.
    pub fn undo(&self) -> bool {
        lib().texteditor_undo.is_some_and(|f| f(self.ctrl.id, 0) != 0)
    }

    /// Makes the change again that was taken back last, like `undo`.
    pub fn redo(&self) -> bool {
        lib().texteditor_undo.is_some_and(|f| f(self.ctrl.id, 1) != 0)
    }

    /// Adds carets to write in several places at once. Returns how many there
    /// are. Escape or a click ends it.
    pub fn add_carets(&self, command: CaretCommand) -> u32 {
        lib().texteditor_add_carets.map_or(0, |f| f(self.ctrl.id, command as u32))
    }

    /// Takes over the text of another view of the same document as one
    /// undoable step. The caret and the visible lines stay at their text.
    /// Returns whether it differed. `on_text_changed` is not called.
    pub fn follow_text(&self, text: &[u8]) -> bool {
        lib().texteditor_follow_text.is_some_and(|f| f(self.ctrl.id, text.as_ptr(), text.len() as u32) != 0)
    }

    /// Shows a quiet note behind the text of lines, counted from 0. Replaces
    /// all earlier ones. A note disappears once its line changes.
    pub fn set_notes(&self, notes: &[(u32, alloc::string::String)]) {
        let mut data = alloc::string::String::new();
        for (row, text) in notes {
            data.push_str(&alloc::format!("{row} {}\n", text.replace('\n', " ")));
        }
        if let Some(set) = lib().texteditor_set_notes {
            set(self.ctrl.id, data.as_ptr(), data.len() as u32);
        }
    }

    /// Replaces a range by a text with places to fill in, as one undoable step.
    /// Tab leads from one to the next. Each has one or more ranges of bytes
    /// within the text; what is typed goes to all of them.
    pub fn insert_with_stops(&self, start: (u32, u32), end: (u32, u32), text: &str, stops: &[alloc::vec::Vec<(usize, usize)>]) {
        let Some(insert) = lib().texteditor_insert_with_stops else {
            return self.replace_range(start, end, text);
        };
        let mut data = alloc::vec::Vec::new();
        for ranges in stops {
            data.push(ranges.len() as u32);
            data.extend(ranges.iter().flat_map(|r| [r.0 as u32, r.1 as u32]));
        }
        let range = [start.0, start.1, end.0, end.1];
        insert(self.ctrl.id, range.as_ptr(), text.as_ptr(), text.len() as u32, data.as_ptr(), data.len() as u32);
    }

    /// Goes to the next place of `insert_with_stops`, as Tab does. False if
    /// there is none.
    pub fn next_stop(&self) -> bool {
        lib().texteditor_next_stop.is_some_and(|next| next(self.ctrl.id) != 0)
    }

    /// Shows small hints between the characters, each with its row, the byte of
    /// the character behind it, and its text. Replaces all earlier ones. They
    /// are no part of the text and move along while it is edited.
    pub fn set_hints(&self, hints: &[(u32, u32, alloc::string::String)]) {
        let mut data = alloc::string::String::new();
        for (row, at, text) in hints {
            data.push_str(&alloc::format!("{row} {at} {}\n", text.replace('\n', " ")));
        }
        if let Some(set) = lib().texteditor_set_hints {
            set(self.ctrl.id, data.as_ptr(), data.len() as u32);
        }
    }

    pub fn selected_text(&self) -> alloc::string::String {
        let Some(get) = lib().texteditor_get_selected_text else { return Default::default() };
        let len = get(self.ctrl.id, core::ptr::null_mut(), 0);
        let mut text = alloc::vec![0u8; len as usize];
        get(self.ctrl.id, text.as_mut_ptr(), len);
        alloc::string::String::from_utf8_lossy(&text).into_owned()
    }

    /// Shows marks (line, kind) beside the line numbers, see `MARK_SET`.
    pub fn set_marks(&self, marks: &[(u32, u32)]) {
        if let Some(set) = lib().texteditor_set_marks {
            let flat: alloc::vec::Vec<u32> = marks.iter().flat_map(|m| [m.0, m.1]).collect();
            set(self.ctrl.id, flat.as_ptr(), marks.len() as u32);
        }
    }

    /// Called with the line of a click beside the line numbers. Needs marks,
    /// an empty list is enough.
    pub fn on_mark_clicked(&self, mut f: impl FnMut(u32) + 'static) {
        self.on_line_clicked(move |line, note| {
            if !note {
                f(line);
            }
        });
    }

    /// The same for clicks on notes too, which `f` is told with `true`. See
    /// `set_notes_clickable`.
    pub fn on_line_clicked(&self, mut f: impl FnMut(u32, bool) + 'static) {
        let (thunk, ud) = events::register(move |id, _| {
            let places = [(lib().texteditor_take_clicked_mark, false), (lib().texteditor_take_clicked_note, true)];
            for (take, note) in places {
                let line = take.map_or(u32::MAX, |take| take(id));
                if line != u32::MAX {
                    f(line, note);
                }
            }
        });
        (lib().on_click_fn)(self.ctrl.id, thunk, ud);
    }

    /// Keys that the text leaves to the window, even if it has a use of its own
    /// for them. Each is a code, a sign and what is held (`MOD_*`), with 0 for
    /// the code or the sign. Shift is not told for signs, only for letters.
    pub fn set_app_keys(&self, keys: &[[u32; 3]]) {
        if let Some(set) = lib().texteditor_set_app_keys {
            set(self.ctrl.id, keys.as_ptr(), keys.len() as u32);
        }
    }

    /// Whether the user can click on notes. They become brighter under the
    /// pointer then.
    pub fn set_notes_clickable(&self, clickable: bool) {
        if let Some(set) = lib().texteditor_set_notes_clickable {
            set(self.ctrl.id, clickable as u32);
        }
    }

    /// Register a typed key-down handler.
    pub fn on_key_down(&self, mut f: impl FnMut(&KeyEvent) + 'static) {
        let (thunk, ud) = events::register(move |_id, _| {
            let ke = get_key_info();
            f(&ke);
        });
        (lib().on_event_fn)(self.ctrl.id, EVENT_KEY, thunk, ud);
    }

    /// Register a callback for when the text changes.
    pub fn on_text_changed(&self, mut f: impl FnMut(&crate::events::TextChangedEvent) + 'static) {
        let (thunk, ud) = events::register(move |id, _| {
            f(&crate::events::TextChangedEvent { id });
        });
        (lib().on_change_fn)(self.ctrl.id, thunk, ud);
    }
}
