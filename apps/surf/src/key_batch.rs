//! Keyboard events collected while the page belongs to its script worker.
//! Native fields may already have edited text when we see their key events.
#[derive(Default)]
pub(crate) struct KeyBatch {
    redirected: Option<u32>,
    left_page: bool,
}

impl KeyBatch {
    pub fn accepts(&self, source: u32, focused: bool, tab: bool) -> bool {
        !self.left_page && (focused || (tab && self.redirected == Some(source)))
    }

    /// A pointer press can already have focused a different tile while
    /// the DOM still belongs to the worker. Only keys before that press
    /// can use the earlier canvas focus, and never across a Tab decision.
    pub fn prior_space(&self, before_press: bool, canvas_focused: bool) -> bool {
        before_press && canvas_focused && !self.left_page && self.redirected.is_none()
    }

    pub fn after_tab(&mut self, source: u32, left_page: bool) {
        self.left_page = left_page;
        self.redirected = Some(source);
    }

    pub fn native_focus_changed(&mut self) {
        self.redirected = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn space_before_pointer_press_respects_the_document_boundary() {
        let mut batch = KeyBatch::default();
        assert!(batch.prior_space(true, true));
        assert!(!batch.prior_space(false, true));
        assert!(!batch.prior_space(true, false));
        batch.after_tab(4, false);
        assert!(!batch.prior_space(true, true));
        batch.after_tab(4, true);
        batch.native_focus_changed();
        assert!(!batch.prior_space(true, true));
    }

    #[test]
    fn buffered_tabs_follow_focus_but_other_keys_do_not_cross_controls() {
        let mut batch = KeyBatch::default();
        assert!(batch.accepts(1, true, true));
        batch.after_tab(1, false);
        assert!(batch.accepts(1, false, true));
        assert!(!batch.accepts(1, false, false));
        assert!(!batch.accepts(3, false, true));
        batch.native_focus_changed();
        assert!(!batch.accepts(1, false, true));
        assert!(batch.accepts(2, true, true));
        batch.after_tab(2, true);
        assert!(!batch.accepts(2, false, false));
        assert!(!batch.accepts(2, true, true));
    }
}
