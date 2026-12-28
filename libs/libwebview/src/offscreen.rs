//! Pages that a program shows without a window of their own, such as those of
//! the service for other programs. The program scrolls them and takes pictures.
use crate::WebView;
use alloc::string::String;

impl WebView {
    /// Scroll a page without a window. Returns where it is now.
    pub fn scroll_offscreen(&mut self, y: i32) -> i32 {
        let limit = (self.total_height_val - self.viewport_height as i32).max(0);
        self.offscreen_scroll = y.clamp(0, limit);
        self.offscreen_scroll
    }

    /// Where a page without a window is scrolled to.
    pub fn offscreen_scroll(&self) -> i32 {
        self.offscreen_scroll
    }

    /// Run a program for the owner of the page. The result is its last value
    /// as JSON, or what went wrong. A value without JSON is `null`.
    pub fn run_script(&mut self, source: &str) -> Result<String, String> {
        self.offer_layout();
        // A script of the page may still own the document.
        let Some(mut dom) = self.dom_val.take() else { return Err("The page is not ready.".into()) };
        self.js_runtime.prepare_console(&dom, &self.current_url);
        let result = self.js_runtime.run_for_owner(source, &dom);
        if !self.js_runtime.mutations.is_empty() {
            self.flush_pending_mutations(&mut dom);
        }
        self.dom_val = Some(dom);
        self.apply_late();
        self.update_child_pixels();
        result
    }
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;

    fn page() -> WebView {
        let mut page = WebView::new_headless(200, 100);
        page.set_url("https://example.test/");
        page.set_html("<!doctype html><style>body{margin:0;height:1000px}p{margin:0}</style><p id=a>x</p>");
        page
    }

    #[test]
    fn programs_answer_with_json() {
        let mut page = page();
        for (source, expected) in [
            ("1 + 1", "2"),
            ("({a: ['ü', null]})", r#"{"a":["ü",null]}"#),
            ("undefined", "null"),
            ("var kept = 5; kept", "5"),
            ("kept + 1", "6"),
            ("document.querySelector('#a').textContent = 'new'; document.body.textContent", "\"new\""),
        ] {
            assert_eq!(page.run_script(source).as_deref(), Ok(expected), "{source}");
        }
        assert!(page.run_script("throw new TypeError('no')").unwrap_err().contains("no"));
        assert!(page.run_script("let 1").is_err());
        assert!(page.run_script("var a = {}; a.a = a").is_err());
        assert_eq!(page.run_script("7").as_deref(), Ok("7"), "after errors");
    }

    #[test]
    fn a_page_without_a_window_scrolls() {
        let mut page = page();
        page.run_script("var seen = 0; addEventListener('scroll', () => seen = scrollY)").unwrap();
        assert_eq!(page.scroll_offscreen(300), 300);
        for _ in 0..4 {
            page.tick(16);
        }
        assert_eq!(page.run_script("[scrollY, seen]").as_deref(), Ok("[300,300]"));
        assert_eq!(page.scroll_offscreen(5000), 900);
        assert_eq!(page.scroll_offscreen(-1), 0);
    }
}
