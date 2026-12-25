//! Which width a line may take, and which width its text asks for.
use crate::WebView;
use alloc::string::String;

fn eval(html: &str, script: &str) -> String {
    let mut page = WebView::new_headless(400, 300);
    page.set_html_no_js(&alloc::format!("<style>body{{margin:0;font-size:20px;line-height:20px}}</style>{html}"));
    page.execute_js(&[alloc::format!("console.log({script})")]);
    page.js_console().join("|")
}

#[test]
fn a_line_exceeds_its_box_by_rounding_only() {
    let script = "(() => { const s = document.querySelector('span'), p = document.querySelector('p'), w = s.offsetWidth;
        return [0, 1, 2, 5].map(less => { p.style.width = w - less + 'px'; return p.offsetHeight / 20 }).join() })()";
    assert_eq!(eval("<span>aaaa bbbb cccc</span><p style='margin:0'>aaaa bbbb cccc</p>", script), "1,1,2,2");
}

#[test]
fn preformatted_text_keeps_its_longest_line_when_shrunk() {
    let script = "(() => { const [a, b] = document.querySelectorAll('b'); return a.offsetWidth > 100 && a.offsetWidth === b.offsetWidth })()";
    assert_eq!(eval("<style>b{position:absolute;white-space:pre}</style><b>aaaa bbbb cccc dddd</b>
        <div style='position:relative;width:20px'><b>aaaa bbbb cccc dddd\naaaa</b></div>", script), "true");
}

#[test]
fn positioned_boxes_are_never_narrower_than_their_longest_word() {
    let script = "[...document.querySelectorAll('b')].map(b => b.offsetWidth - document.querySelector('span').offsetWidth).join()";
    assert_eq!(eval("<style>b{position:absolute}</style><span>bbbbbbbb</span>
        <div style='position:relative;width:20px'><b>a bbbbbbbb c</b><b style='left:5px;padding:0 3px'>a bbbbbbbb c</b></div>", script), "0,6");
}
