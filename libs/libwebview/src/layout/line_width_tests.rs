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
    // The words have whole widths here.
    let script = "(() => { const s = document.querySelector('span'), p = document.querySelector('p'), w = s.offsetWidth;
        return [0, 1, 2, 5].map(less => { p.style.width = w - less + 'px'; return p.offsetHeight / 20 }).join() })()";
    assert_eq!(eval("<span>aaaa bbbb cccc</span><p style='margin:0'>aaaa bbbb cccc</p>", script), "1,2,2,2");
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

#[test]
fn a_flex_container_in_a_line_stands_on_its_first_item() {
    let script = "[...document.querySelectorAll('i')].map(i => i.getBoundingClientRect().top - document.querySelector('p').getBoundingClientRect().top).join()";
    // The item ends 10 px above the container, so the container hangs lower.
    assert_eq!(eval("<style>i{height:40px;padding:0 0 10px}b{width:10px;height:30px;flex:none}</style>
        <p style='margin:0'><u style='display:inline-block;width:5px;height:60px'></u><i style='display:inline-flex'><b></b></i><i style='display:inline-block'></i></p>", script), "30,10");
}

#[test]
fn spaced_letters_between_elements_fit_the_box_that_shrinks_to_them() {
    let script = "[...document.querySelectorAll('section div')].map(d => d.offsetHeight / 20).join()";
    assert_eq!(eval("<style>section{display:flex;letter-spacing:1.5px}</style>
        <section><div>a <b>b</b> <i>c</i> d</div><div>aa bb</div></section>", script), "1,1");
}

#[test]
fn many_short_texts_do_not_lose_the_fractions_of_their_widths() {
    // Each letter is 7.5 px wide here.
    let script = "[...document.querySelectorAll('div')].map(d => d.offsetWidth + 'x' + d.offsetHeight / 20).join()";
    assert_eq!(eval("<style>div{float:left;font-size:15px}</style><div>a<b>b</b><i>c</i><u>d</u></div><div>a <b>b</b> <i>c</i></div>", script), "30x1,38x1");
}

#[test]
fn letters_have_the_fraction_of_their_size() {
    // Letters are half as wide as high here: 7.8 px at 15.6 px.
    let script = "[...document.querySelectorAll('b')].map(b => getComputedStyle(b).fontSize + ' ' + b.offsetWidth).join()";
    assert_eq!(eval("<style>b{float:left;clear:both}section{font-size:13px}</style><b style='font-size:15.6px'>0123456789</b>
        <section><b style='font-size:1.2em'>0123456789</b></section><b style='font-size:.8125rem'>0123456789</b>", script),
        "15.6px 78,15.6px 78,13px 65");
}

#[test]
fn a_share_of_an_unknown_height_does_not_move_text() {
    let script = "['a', 'b', 'c'].map(id => document.getElementById(id).getBoundingClientRect().top).join()";
    assert_eq!(eval("<style>div{width:300px}i{position:relative}</style>
        <div>z<i id='a' style='top:50%'>a</i><i id='b' style='bottom:10%'>b</i><i id='c' style='top:7px'>c</i></div>", script), "0,0,7");
}

#[test]
fn a_line_before_a_forced_break_is_not_justified() {
    // The offsets of the last word of each line that a paragraph ends with.
    let script = "[...document.querySelectorAll('b')].map(b => b.offsetLeft - b.parentNode.offsetLeft).join()";
    let plain = eval("<div style='width:200px'>aaaa bbbb cccc dddd eeee <b>f</b><br>gg</div><div style='width:200px'>aaaa bbbb cccc dddd eeee <b>f</b><p>gg</p></div>", script);
    let justified = eval("<div style='width:200px;text-align:justify'>aaaa bbbb cccc dddd eeee <b>f</b><br>gg</div>
        <div style='width:200px;text-align:justify'>aaaa bbbb cccc dddd eeee <b>f</b><p>gg</p></div>", script);
    assert_eq!(justified, plain);
}

#[test]
fn a_box_without_width_hides_its_content() {
    for (style, shown) in [("width:0;overflow:hidden", false), ("width:0", true), ("height:0;overflow:hidden", false)] {
        let mut page = WebView::new_headless(200, 100);
        page.set_html_no_js(&alloc::format!("<body style='margin:0;background:white'><div style='{style}'><i style='display:block;width:50px;height:50px;background:red'></i></div>"));
        let mut pixels = alloc::vec![0u32; 200 * 100];
        page.render_viewport_at(0);
        page.snapshot_viewport_pixels(&mut pixels, 200, 100, 0);
        assert_eq!(pixels[20 * 200 + 20] == 0xFFFF0000, shown, "{style}");
    }
}

#[test]
fn a_layout_happens_although_scripts_only_changed_colors() {
    let mut page = WebView::new_headless(400, 300);
    page.set_html_no_js("<style>b{display:block;height:10px}b:hover{height:50px}</style><b>x</b><i>y</i>");
    let node = |page: &WebView, tag| (0..page.dom().unwrap().nodes.len()).find(|&n| page.dom().unwrap().tag(n) == Some(tag)).unwrap();
    let (bold, italic) = (node(&page, crate::dom::Tag::B), node(&page, crate::dom::Tag::I));
    for change in ["style.color='red'", "style.opacity=.5"] {
        page.set_hovered_node(None);
        // A script that ran on the worker leaves its changes behind.
        let real = italic as i64;
        let (name, value) = change[6..].split_once('=').unwrap();
        page.js_runtime.mutations.push(crate::js::DomMutation::SetStyleProperty {
            node_id: real, property: name.into(), value: value.trim_matches('\'').into(),
        });
        page.set_hovered_node(Some(bold));
        assert_eq!(page.node_bounds(bold).unwrap().3, 50, "{change}");
    }
}
