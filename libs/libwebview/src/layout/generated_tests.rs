//! Text in boxes of generated content.
use crate::layout::{BoxType, LayoutBox};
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

#[test]
fn lengths_in_line_heights_and_letters() {
    let mut page = crate::WebView::new_headless(400, 300);
    page.set_html_no_js("<style>html{line-height:20px}body{margin:0}div{min-height:1lh}#b{line-height:2;font-size:15px}\
        #c{min-height:2lh;line-height:10px}#e{height:.5rlh}#f{height:calc(1lh + 1px)}#g{height:4ch;min-height:0;font-size:10px}</style>\
        <body><div id=a></div><div id=b></div><div id=c></div><div id=d style='height:3lh;line-height:7px'></div>\
        <div id=e style='min-height:0'></div><div id=f></div><div id=g></div><div id=h style='min-height:0;height:50dvh'></div></body>");
    let dom = page.dom().unwrap();
    let height = |name: &str| {
        let id = (0..dom.nodes.len()).find(|&id| dom.attr(id, "id") == Some(name)).unwrap();
        page.node_bounds(id).map_or(0, |bounds| bounds.3)
    };
    assert_eq!(["a", "b", "c", "d", "e", "f", "g", "h"].map(height), [20, 30, 20, 21, 10, 21, 20, 150]);
}

#[test]
fn an_empty_inline_block_makes_a_line() {
    let mut page = crate::WebView::new_headless(400, 300);
    page.set_html_no_js("<style>body{margin:0;line-height:20px}.a::before{content:'';display:inline-block}.b::before{content:''}\
        i{display:inline-block}</style><body><div class=a id=a></div><div class=b id=b></div><div id=c><i></i></div>\
        <div id=d><span></span></div></body>");
    let dom = page.dom().unwrap();
    let height = |name: &str| {
        let id = (0..dom.nodes.len()).find(|&id| dom.attr(id, "id") == Some(name)).unwrap();
        page.node_bounds(id).map_or(0, |bounds| bounds.3)
    };
    assert_eq!(["a", "b", "c", "d"].map(height), [20, 0, 20, 0]);
}

#[test]
fn a_share_of_the_width_does_not_widen_the_box_that_shrinks() {
    let width = |css: &str| {
        let mut page = WebView::new_headless(400, 300);
        page.set_html_no_js(&alloc::format!("<style>div{{display:flex}}a{{{css}}}</style><div><a>zz</a></div>"));
        page.execute_js(&["console.log(document.querySelector('a').offsetWidth)".into()]);
        page.js_console().join("")
    };
    let text = width("");
    for parent in ["display:flex;flex-direction:column", "display:flex", "display:block"] {
        for share in ["width:100%", "width:calc(100% - 4px)", "min-width:100%", "max-width:50%"] {
            let made = alloc::format!("{parent}}}a::after{{content:'';display:inline-block;height:3px;{share}");
            assert_eq!(width(&made), text, "{made}");
        }
    }
}

#[test]
fn the_arrow_of_a_menu_stays_beside_its_text() {
    let mut page = WebView::new_headless(400, 300);
    page.set_html_no_js("<style>a{float:left;font-size:20px}i{display:inline-block;box-sizing:border-box;width:0;height:0;margin-left:2px;\
        border:4px solid transparent;border-top-color:red}</style><a>zz <i></i></a>");
    page.execute_js(&["const [a,i]=['a','i'].map(n=>document.querySelector(n).getBoundingClientRect());\
        console.log(a.right===i.right,i.left>20,a.height<40)".into()]);
    assert_eq!(page.js_console().join(""), "true true true");
}

#[test]
fn auto_takes_back_the_alignment_of_an_item() {
    assert_eq!(super::columns::tests::places("<style>p{margin:0;height:9px;justify-self:center;align-self:end}</style>\
        <div style='display:grid;height:20px'><p id=a style='justify-self:auto;align-self:auto'></p></div>\
        <div style='display:grid;height:20px'><p id=b style='place-self:auto'></p></div>"), "0,0,620,9 0,20,620,9");
}

#[test]
fn a_box_without_a_width_underlines_with_its_shadow() {
    // The trick of libreoffice.org, as Chrome paints it.
    let mut page = WebView::new_headless(300, 100);
    page.set_html_no_js("<style>body{margin:0}p{margin:0;font-size:20px;overflow:hidden}p::after{content:'';display:inline-block;\
        vertical-align:bottom;height:3px;box-shadow:-300px 300px 0 300px #00ff00}</style><p>zz</p>");
    let height = page.layout_root_ref().unwrap().children[0].height;
    page.render_viewport_at(0);
    let mut pixels = alloc::vec![0u32; 300 * 100];
    page.snapshot_viewport_pixels(&mut pixels, 300, 100, 0);
    let green = |x: i32, y: i32| pixels[(y * 300 + x) as usize] & 0xFFFFFF == 0x00FF00;
    assert_eq!([height - 4, height - 3, height - 1].map(|y| green(2, y)), [false, true, true]);
    assert!(!green(200, height - 1));
}

#[test]
fn floats_know_the_sides_of_the_text_direction() {
    let left_of = |outer: &str, rule: &str| {
        let mut view = crate::WebView::new_headless(300, 200);
        view.set_html_no_js(&alloc::format!(
            "<style>body{{margin:0}} div{{width:300px}} b{{{rule};width:50px;height:10px}}</style><div {outer}><b id=t></b></div>"
        ));
        view.relayout();
        let dom = view.dom().unwrap();
        let id = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some("t")).unwrap();
        view.node_bounds(id).unwrap().0
    };
    assert_eq!(left_of("", "float:inline-start"), 0);
    assert_eq!(left_of("", "float:inline-end"), 250);
    assert_eq!(left_of("style='direction:rtl'", "float:inline-start"), 250);
    assert_eq!(left_of("style='direction:rtl'", "float:inline-end"), 0);
}

/// The colour of a background that is clipped to the text belongs to the
/// letters. It must not fill the box behind them.
#[test]
fn a_background_clipped_to_text_leaves_the_box_empty() {
    let corner = |html: &str| {
        let mut view = crate::WebView::new_headless(200, 60);
        view.set_html_no_js(&alloc::format!(
            "<style>body{{margin:0;background:#fff}} .t{{background-color:#f00;color:transparent;background-clip:text;font-size:30px}}\
             .g{{background-image:linear-gradient(to right,#00f,#00f)}}</style>{html}"
        ));
        view.relayout();
        view.render_viewport_at(0);
        let mut pixels = alloc::vec![0u32; 200 * 60];
        view.snapshot_viewport_pixels(&mut pixels, 200, 60, 0);
        pixels[200 + 1]
    };
    for html in ["<div class=t>&nbsp;x</div>", "<span class=t>&nbsp;x</span>", "<span class='t g'>&nbsp;x</span>", "<div class='t g'>&nbsp;x</div>"] {
        assert_eq!(corner(html) & 0xffffff, 0xffffff, "{html}");
    }
}

/// The answers of Chrome. Consent dialogs keep their buttons in view this way.
#[test]
fn flexible_rows_share_the_greatest_height() {
    let mut view = WebView::new_headless(400, 700);
    view.set_html_no_js(
        "<style>body{margin:0}main{display:grid;max-height:300px;width:200px;grid-template-rows:minmax(50px,1fr) min-content;overflow:auto}\
         #a{overflow:hidden}</style><main><div id=a><div style='height:400px'></div></div><div id=b style='height:40px'></div></main>",
    );
    let place = |id: &str| {
        let node = node_by_id(&view, id);
        let (_, y, _, height) = view.node_bounds(node).unwrap();
        (y, height)
    };
    assert_eq!((place("a"), place("b")), ((0, 260), (260, 40)));
}

#[test]
fn a_select_never_falls_apart_in_a_line() {
    let mut view = WebView::new_headless(400, 200);
    view.set_html_no_js("<style>select{display:inline}</style><select id=s><option>a<option>b<option>c<option>d</select>");
    let node = node_by_id(&view, "s");
    let (_, _, width, height) = view.node_bounds(node).unwrap();
    assert!(height < 30 && width > 15, "{width} x {height}");
}

fn node_by_id(view: &WebView, id: &str) -> usize {
    let dom = view.dom().unwrap();
    (0..dom.nodes.len()).find(|&node| dom.attr(node, "id") == Some(id)).unwrap()
}

/// A picture without a size of its own fills the box around it.
#[test]
fn a_generated_picture_fits_the_width_of_its_box() {
    fn picture(bx: &LayoutBox) -> Option<(&LayoutBox, &LayoutBox)> {
        bx.children.iter().find_map(|child| if child.image_src.is_some() { Some((bx, child)) } else { picture(child) })
    }
    let mut view = WebView::new_headless(400, 300);
    view.add_ratio_only_svg("d.svg", alloc::vec![0; 200 * 100], 200, 100);
    view.set_html_no_js(
        "<style>p{font-size:20px}p::before{content:url(d.svg);display:inline-block;width:1em;padding-right:6px}</style><p>x</p>",
    );
    view.relayout();
    let (line, picture) = picture(view.layout_root_ref().unwrap()).unwrap();
    assert_eq!((picture.width, picture.height, line.baseline), (20, 10, 10));
    fn widths(bx: &LayoutBox, out: &mut Vec<i32>) {
        out.extend((bx.box_type == BoxType::InlineBlock).then_some(bx.width));
        bx.children.iter().for_each(|child| widths(child, out));
    }
    let mut found = Vec::new();
    widths(view.layout_root_ref().unwrap(), &mut found);
    assert_eq!(found, [26]);
}

/// The answers of Chrome for a box that a consent dialog moves into view.
#[test]
fn the_property_scale_also_scales_a_translation() {
    let place = |rule: &str| {
        let mut view = WebView::new_headless(400, 300);
        view.set_html_no_js(&alloc::format!(
            "<style>body{{margin:0}}#a{{position:absolute;left:300px;top:0;width:100px;height:40px;{rule}}}</style><div id=a></div>"
        ));
        view.relayout();
        // Without the scaling itself, only moved.
        view.node_bounds(node_by_id(&view, "a")).unwrap().0
    };
    assert_eq!(place("scale:.5;transform:translate(-200px,0)"), 200);
    assert_eq!(place("scale:.5;translate:-200px 0"), 100);
    assert_eq!(place("transform:translate(-200px,0) scale(.5)"), 100);
}

/// The answer of Chrome for the footer of a page with a table around it.
#[test]
fn children_without_a_place_stand_below_the_rows_of_their_table() {
    let places = crate::layout::columns::tests::places(
        "<style>#t{display:table;width:200px}#r{display:table-row}#r>i{display:table-cell;height:50px}\
         b{position:absolute;width:20px;height:10px}</style>\
         <div id=t style='position:relative'><b id=a></b><div id=r><i></i></div><b id=b style='margin-top:4px'></b><b id=c style='top:3px'></b></div>",
    );
    assert_eq!(places.replace("0,0,200,50 0,0,20,10 0,0,200,50 ", ""), "0,54,20,10 0,3,20,10");
}

/// The mark behind a link that goes on in the next line, as in Chrome.
#[test]
fn an_absolute_box_after_a_wrapped_element_follows_its_last_line() {
    let mut view = WebView::new_headless(400, 300);
    view.set_html_no_js(
        "<!DOCTYPE html><style>body{margin:0;font:16px/20px Arial;width:200px}b{display:inline-block;width:60px;height:10px}\
         a{padding-right:18px}a::after{content:'';position:absolute;width:10px;height:10px;background:red}</style>\
         <body><b></b> <a><b></b> <b></b></a>",
    );
    view.relayout();
    fn find(bx: &LayoutBox, x: i32, y: i32) -> Option<(i32, i32)> {
        let (x, y) = (x + bx.x, y + bx.y);
        if (bx.width, bx.height, bx.is_out_of_flow) == (10, 10, true) { return Some((x, y)) }
        bx.children.iter().find_map(|child| find(child, x, y))
    }
    let (x, y) = find(view.layout_root_ref().unwrap(), 0, 0).unwrap();
    assert_eq!((x, y >= 20), (60, true), "{y}");
}

/// `align` on a block moves a table, `text-align` also moves the text in it.
#[test]
fn tables_keep_their_text_when_an_attribute_moves_them() {
    for (around, left, text) in [("<div align=center>", 150, false), ("<center>", 150, false), ("<div style='text-align:center'>", 0, true),
        ("<div align=center><div style='text-align:right'>", 150, true)] {
        let mut view = WebView::new_headless(400, 300);
        view.set_html_no_js(&alloc::format!("<!DOCTYPE html><style>body{{margin:0}}</style>{around}<table id=t width=100><tr><td>x</table>"));
        view.relayout();
        let id = node_by_id(&view, "t");
        assert_eq!(view.resolved_style_ref(id).unwrap().text_align_set, text, "{around}");
        if !around.contains("right") {
            assert_eq!(view.node_bounds(id).unwrap().0, left, "{around}");
        }
    }
}

#[test]
fn inline_elements_hand_their_opacity_to_their_parts() {
    fn parts(bx: &crate::LayoutBox, under: i32, out: &mut Vec<(String, i32)>) {
        let own = bx.opacity * under / 255;
        out.extend(bx.text.clone().map(|text| (text, own)));
        if bx.bg_color != 0 {
            out.push((String::from("box"), own));
        }
        bx.children.iter().for_each(|child| parts(child, own, out));
    }
    let mut view = crate::WebView::new_headless(620, 300);
    view.set_html("<body>One<span id=o style='opacity:0'>two<a href=x>three</a><code style='background:red'>four</code></span> <span style='opacity:.5'>five<b style='opacity:.5'>six</b></span>");
    let mut found = Vec::new();
    parts(view.layout_root_ref().unwrap(), 255, &mut found);
    let of = |found: &[(String, i32)], text: &str| found.iter().find(|(part, _)| part == text).unwrap().1;
    for (text, opacity) in [("One", 255), ("two", 0), ("three", 0), ("four", 0), ("box", 0), ("five", 127), ("six", 63)] {
        assert_eq!(of(&found, text), opacity, "{text}");
    }
    view.eval_js_for_devtools("document.getElementById('o').style.opacity='1'");
    view.tick_visual_only(16);
    let mut found = Vec::new();
    parts(view.layout_root_ref().unwrap(), 255, &mut found);
    for text in ["two", "three", "four", "box"] {
        assert_eq!(of(&found, text), 255, "{text}");
    }
}

/// A stretched item has a definite height (Flexbox, section 9.8).
#[test]
fn offsets_in_stretched_items_may_be_a_share_of_their_height() {
    let mut view = WebView::new_headless(400, 900);
    view.set_html_no_js(
        "<style>body{margin:0}.r{display:flex}.g{display:grid;grid-template-columns:100px 200px}.a{height:200px;width:100px}
         .c{position:relative;top:50%;height:40px}</style>
         <div class=r><div class=a></div><div><div class=c id=flex></div></div></div>
         <div class=g><div class=a></div><div><div class=c id=grid style='top:auto;bottom:50%'></div></div></div>
         <div class=r style='height:200px'><div><div class=c id=fixed></div></div></div>
         <div class=r><div class=a></div><div style='align-self:flex-start'><div class=c id=top></div></div></div>
         <div class=r><div><div class=c id=only style='height:80px'></div></div></div>
         <div class=g><div><div class=c id=cell style='height:80px'></div></div></div>
         <div style='display:-webkit-flex'><i id=old style='width:30px;height:9px'></i></div>",
    );
    let place = |id: &str| view.node_bounds(node_by_id(&view, id)).unwrap();
    assert_eq!(["flex", "grid", "fixed", "top", "only", "cell"].map(|id| place(id).1), [100, 100, 500, 600, 840, 920]);
    assert_eq!((place("old").2, place("old").3), (30, 9), "-webkit-flex is flex");
}
