// A selection is a pair of points on the page. When the page changes, it has
// to go along with the selected text, or end if that text is gone.

/// The selected text and the run of glyphs it starts in.
pub(super) struct SelectedText {
    text: String,
    first: String,
    at: (i32, i32),
}

/// Longer selections stay where they are. Comparing them would take time
/// with each change of the page.
const MOST_FOLLOWED: usize = 20_000;

impl Renderer {
    /// Whether the display list has all of the text between the points.
    fn lists(&self, sel: &TextSelection) -> bool {
        let (top, bottom) = sel.y_extent();
        self.display_list_y_range.is_none_or(|(from, to)| from <= top && bottom < to)
    }

    fn note_selected_text(&mut self) {
        self.selected = None;
        let Some(sel) = self.selection.filter(|sel| self.lists(sel)) else { return };
        let Some((first, x, y)) = self.display_list.first_selected(&sel) else { return };
        let first = String::from(first);
        let text = self.display_list.selected_text(&sel);
        if text.len() <= MOST_FOLLOWED {
            self.selected = Some(SelectedText { text, first, at: (x, y) });
        }
    }

    /// The display list is new.
    fn follow_selected_text(&mut self) {
        let Some(sel) = self.selection.filter(|sel| self.lists(sel)) else { return };
        let Some(selected) = &self.selected else { return };
        let (x, y) = selected.at;
        // The same word can be there again in another line.
        if self.display_list.first_selected(&sel) == Some((selected.first.as_str(), x, y))
            && self.display_list.selected_text(&sel) == selected.text
        {
            return;
        }
        let mut places = self.display_list.places_of(&selected.first);
        places.sort_by_key(|&(left, top)| (top.abs_diff(y), left.abs_diff(x)));
        let moved = places.into_iter().take(8).find_map(|(left, top)| {
            let (dx, dy) = (left - x, top - y);
            let moved = TextSelection { ax: sel.ax + dx, ay: sel.ay + dy, fx: sel.fx + dx, fy: sel.fy + dy };
            (self.display_list.selected_text(&moved) == selected.text).then_some((moved, (left, top)))
        });
        match (moved, &mut self.selected) {
            (Some((moved, at)), Some(selected)) => {
                self.selection = Some(moved);
                selected.at = at;
            }
            _ => {
                self.selection = None;
                self.selected = None;
            }
        }
    }
}
