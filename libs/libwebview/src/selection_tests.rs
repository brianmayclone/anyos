//! Mouse text selection through the real layout and display-list paths.
use crate::WebView;

fn view() -> WebView {
    let mut v = WebView::new(400, 300);
    v.set_html_no_js("<body style='margin:0'><p style='margin:0'>Hello world foo bar</p><p style='margin:0'>Second line here</p></body>");
    v
}

#[test]
fn drag_selects_text() {
    let mut v = view();
    v.handle_mouse_button_at_viewport(2, 8, 0, true);
    v.handle_mouse_move_at_viewport(60, 8, 0);
    v.handle_mouse_button_at_viewport(60, 8, 0, false);
    let t = v.selected_text();
    eprintln!("drag: {t:?}");
    assert!(t.is_some_and(|t| t.contains("Hello")));
}

#[test]
fn double_click_selects_word() {
    let mut v = view();
    for _ in 0..2 {
        v.handle_mouse_button_at_viewport(5, 8, 0, true);
        v.handle_mouse_button_at_viewport(5, 8, 0, false);
    }
    assert_eq!(v.selected_text().as_deref(), Some("Hello"));
}

#[test]
fn highlight_is_painted() {
    let mut v = view();
    v.render_viewport_at(0);
    let mut px = vec![0u32; 400 * 300];
    v.snapshot_viewport_pixels(&mut px, 400, 300, 0);
    let before = px.iter().filter(|&&p| (p & 0xff) > (p >> 16 & 0xff) + 40).count();
    v.handle_mouse_button_at_viewport(2, 8, 0, true);
    v.handle_mouse_move_at_viewport(60, 8, 0);
    v.handle_mouse_button_at_viewport(60, 8, 0, false);
    v.render_viewport_at(0);
    v.snapshot_viewport_pixels(&mut px, 400, 300, 0);
    let after = px.iter().filter(|&&p| (p & 0xff) > (p >> 16 & 0xff) + 40).count();
    eprintln!("blue before={before} after={after}");
    assert!(after > before + 100);
}
