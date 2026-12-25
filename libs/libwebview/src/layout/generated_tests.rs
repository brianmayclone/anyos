//! Text in boxes of generated content.
use crate::layout::LayoutBox;
use crate::WebView;
use alloc::string::String;

/// Place and size of the text „zz“ in its box, and the size of the box.
fn text_in_box(css: &str) -> ([i32; 3], [i32; 2]) {
    fn find(bx: &LayoutBox) -> Option<(&LayoutBox, &LayoutBox)> {
        bx.children.iter().find_map(|child| if child.text.as_deref() == Some("zz") { Some((bx, child)) } else { find(child) })
    }
    let mut page = WebView::new_headless(400, 300);
    page.set_html_no_js(&alloc::format!(
        "<style>body{{margin:0}}p{{position:relative;margin:0;font-size:20px}}p::before{{content:'zz';{css}}}</style><p>x</p>"
    ));
    let (bx, text) = find(page.layout_root_ref().unwrap()).unwrap();
    ([text.x, text.y, text.width], [bx.width, bx.height])
}

#[test]
fn text_align_and_indent_count_in_generated_boxes() {
    let ([x, _, width], _) = text_in_box("position:absolute;width:100px");
    assert_eq!(x, 0);
    assert!(width > 0 && width < 90);
    let left = |css: &str| text_in_box(css).0[0];
    assert_eq!(left("position:absolute;width:100px;text-align:center"), (100 - width) / 2);
    assert_eq!(left("position:absolute;left:0;right:100px;text-align:right"), 300 - width);
    assert_eq!(left("display:block;width:100px;text-align:right"), 100 - width);
    assert_eq!(left("position:absolute;width:0;text-indent:-15px"), -15);
    assert_eq!(text_in_box("position:absolute;text-indent:10px").1[0], width + 10);
}

#[test]
fn generated_flex_and_grid_boxes_place_their_text() {
    for css in ["display:flex;align-items:center;justify-content:center", "display:grid;place-items:center"] {
        let ([x, y, width], size) = text_in_box(&alloc::format!("position:absolute;width:100px;height:80px;{css}"));
        assert_eq!(size, [100, 80]);
        assert_eq!(x, (100 - width) / 2, "{css}");
        assert!((25..35).contains(&y), "{css} {y}");
    }
}

#[test]
fn text_and_generated_content_have_the_shadows_of_the_page() {
    fn collect(bx: &LayoutBox, out: &mut alloc::vec::Vec<(String, i32, Option<u32>)>) {
        if let Some(text) = &bx.text {
            out.extend(bx.text_shadows.iter().map(|shadow| (text.clone(), shadow.blur, shadow.color)));
        }
        bx.children.iter().for_each(|child| collect(child, out));
    }
    let mut page = WebView::new_headless(400, 300);
    page.set_html_no_js("<style>p{text-shadow:1px 1px 4px} b{text-shadow:0 1px red} i{text-shadow:none} p::before{content:'g'}</style><p>a<b>b</b><i>c</i></p>");
    let mut out = alloc::vec::Vec::new();
    collect(page.layout_root_ref().unwrap(), &mut out);
    assert_eq!(out, [("g".into(), 4, None), ("a".into(), 4, None), ("b".into(), 0, Some(0xFFFF0000))]);
}

#[test]
fn text_in_a_slot_has_the_lines_of_the_box_around_the_slot() {
    let mut page = crate::WebView::new_headless(400, 300);
    page.set_html_no_js("<body style='margin:0'><x-a id=a style='display:block;line-height:40px'>word</x-a></body>");
    page.execute_js(&[alloc::string::String::from(
        "document.getElementById('a').attachShadow({mode:'open'}).innerHTML = '<div id=b style=\"line-height:10px\"><slot></slot></div>'",
    )]);
    let dom = page.dom().unwrap();
    let host = (0..dom.nodes.len()).find(|&id| dom.attr(id, "id") == Some("a")).unwrap();
    assert_eq!(page.node_bounds(host).unwrap().3, 10);
}
