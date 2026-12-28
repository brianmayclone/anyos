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

#[test]
fn button_activation_survives_a_hidden_press_decoration() {
    let mut v = WebView::new_headless(400, 300);
    v.set_html_no_js(r#"<style>body{margin:0}button{position:relative;display:block;
      width:90px;height:40px;padding:0;border:0}span{position:absolute;inset:0}
      span:active{display:none}</style><body><button id="first"><span id="fill"></span></button>
      <button id="second"></button></body>"#);
    let at = |v: &WebView, y| {
        let surface = v.hit_test_node_viewport(10, y, 0).unwrap();
        v.dom().unwrap().attr(surface, "id").unwrap().to_string()
    };
    assert_eq!(at(&v, 10), "fill");
    assert!(!v.handle_mouse_button_at_viewport(10, 10, 0, true));
    assert_eq!(at(&v, 10), "first");
    let button = v.hit_test_node_viewport(10, 10, 0);
    assert_eq!(v.mouse_button_click_target(10, 10, 0, false), button);
    assert_eq!(at(&v, 10), "fill");
    assert!(!v.handle_mouse_button_at_viewport(10, 10, 0, true));
    assert_eq!(at(&v, 50), "second");
    assert!(!v.handle_mouse_button_at_viewport(10, 50, 0, false));
}

fn press(page: &mut WebView, x: i32, y: i32, times: u32) {
    for _ in 0..times {
        page.mouse_button_click_target(x, y, 0, true);
        page.mouse_button_click_target(x, y, 0, false);
    }
}

#[test]
fn several_presses_select_a_word_or_a_line() {
    // Each letter of the font for tests is 10 pixels wide.
    let html = "<body style='margin:0;font:20px/30px serif'><p style=margin:0>one two, three</p><p style=margin:0>next";
    for (x, times, expected) in [(15, 1, None), (55, 2, Some("two")), (66, 2, Some("two")), (105, 2, Some("three")), (55, 3, Some("one two, three"))] {
        let mut page = WebView::new_headless(400, 300);
        page.set_html_no_js(html);
        press(&mut page, x, 15, times);
        assert_eq!(page.selected_text().as_deref(), expected, "{x} {times}");
    }
}

#[test]
fn a_page_hears_of_every_press_in_a_row() {
    // The second and third press select text, and still are clicks.
    let mut page = WebView::new(400, 300);
    page.set_html("<body style='margin:0;font:20px/30px serif'><p id=a style=margin:0>one two</p>\
        <p style='margin:0;user-select:none'><span id=b>three four</span></p><button id=c>Next one</button><script>\
        for(const name of ['mousedown','click','dblclick'])\
        addEventListener(name,e=>console.log(name,e.target.id,e.detail,e.bubbles))</script>");
    page.js_runtime().console.clear();
    for (y, selected) in [(15, Some("one two")), (45, None), (75, None)] {
        page.clear_selection();
        for _ in 0..3 {
            page.mouse_button_click_target(15, y, 0, true);
            if let Some(id) = page.mouse_button_click_target(15, y, 0, false) {
                page.dispatch_click(Some(id), 15, y, 0);
            }
        }
        assert_eq!(page.selected_text().as_deref(), selected);
    }
    let expected: Vec<String> = ["a", "b", "c"].iter().flat_map(|id| {
        ["mousedown 1", "click 1", "mousedown 2", "click 2", "dblclick 2", "mousedown 3", "click 3"].map(|event| {
            let (name, count) = event.split_once(' ').unwrap();
            format!("{name} {id} {count} true")
        })
    }).collect();
    assert_eq!(page.js_runtime().console, expected);
}

#[test]
fn a_selection_goes_along_with_its_text() {
    let page = |before: &str, text: &str| {
        format!("<body style='margin:0;font:20px/30px serif'><div style='height:{before}px'></div><p style=margin:0>{text}</p>")
    };
    let mut view = WebView::new_headless(400, 300);
    view.set_html(&page("0", "one two"));
    press(&mut view, 55, 15, 2);
    assert_eq!(view.selected_text().as_deref(), Some("two"));
    view.execute_js(&["document.querySelector('div').style.height = '90px'".into()]);
    view.relayout();
    assert_eq!(view.selected_text().as_deref(), Some("two"));
    assert_eq!(view.renderer.selection().unwrap().ay, 105);
    // Other text takes the place.
    view.execute_js(&["document.querySelector('p').textContent = 'six ten'".into()]);
    view.relayout();
    assert!(!view.has_selection());
    // Nothing remains on the next page.
    view.set_html_no_js(&page("0", "one two"));
    press(&mut view, 55, 15, 2);
    view.navigate_clear();
    view.set_html_no_js(&page("0", "six ten"));
    assert!(!view.has_selection());
}

#[test]
fn a_selection_is_not_left_to_the_same_word_of_another_line() {
    let mut view = WebView::new_headless(400, 300);
    view.set_html("<body style='margin:0;font:20px/30px serif'><div></div><p style=margin:0>line one<br>line two<br>line six");
    press(&mut view, 15, 45, 2);
    assert_eq!(view.selected_text().as_deref(), Some("line"));
    view.execute_js(&["document.querySelector('div').style.height = '30px'".into()]);
    view.relayout();
    assert_eq!(view.renderer.selection().unwrap().ay, 75);
}

#[test]
fn presses_that_waited_are_not_a_double_click() {
    let mut view = WebView::new_headless(400, 300);
    view.set_html_no_js("<body style='margin:0;font:20px/30px serif'><p style=margin:0>one two</p>");
    for (times, selected) in [([1000, 4000], None), ([9000, 9200], Some("two"))] {
        for time in times {
            view.set_press_time(time);
            press(&mut view, 55, 15, 1);
        }
        assert_eq!(view.selected_text().as_deref(), selected);
    }
}

#[test]
fn secondary_buttons_cannot_complete_a_primary_press() {
    let mut page = view();
    page.execute_js(&[String::from(r#"
        document.addEventListener('mousedown', () => console.log('pressed'));
        document.addEventListener('mouseup', () => console.log('released'));
        document.addEventListener('pointercancel', () => console.log('cancelled'));
    "#)]);
    for mask in [2, 0, 4, 0, 1, 3, 0, 0, 1, 5, 0] {
        assert_eq!(page.primary_pointer_target(5, 8, 0, mask, 100), None);
    }
    page.handle_mouse_move_at_viewport(95, 8, 0);
    assert!(!page.has_selection());
    assert_eq!(page.primary_pointer_target(5, 8, 0, 1, 200), None);
    assert!(page.primary_pointer_target(5, 8, 0, 0, 210).is_some());
    assert!(!page.has_selection());
    let log = page.js_console().join("\n");
    assert_eq!(log.matches("pressed").count(), 3, "{log}");
    assert_eq!(log.matches("cancelled").count(), 2, "{log}");
    assert_eq!(log.matches("released").count(), 1, "{log}");
}
