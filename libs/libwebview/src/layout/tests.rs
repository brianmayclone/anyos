use super::*;

#[test]
fn floats_among_inline_content() {
    // Place of each box in the paragraph as Chrome shows it.
    for (html, expected) in [
        ("<a><i></i><b></b><i></i></a>", &[(0, 0), (240, 0), (40, 0)][..]),
        ("<i></i><b class=l></b><i></i>", &[(60, 0), (0, 0), (100, 0)]),
        ("<i></i><b class='l t'></b><i></i><i></i><i></i><i></i><i></i><i></i><i></i>",
            &[(60, 0), (0, 0), (100, 0), (140, 0), (180, 0), (220, 0), (260, 0), (60, 20), (100, 20)]),
        ("<i></i><i></i><b style='width:250px'></b><i></i>", &[(0, 0), (40, 0), (50, 20), (80, 0)]),
        ("<i></i><br><i></i><b></b><i></i>", &[(0, 0), (0, 20), (240, 20), (40, 20)]),
        ("<i></i><b></b><b style='clear:both'></b>", &[(0, 0), (240, 0), (240, 30)]),
        ("<div style='text-align:center'><i></i><b class=l></b><i></i></div>", &[(140, 0), (0, 0), (180, 0)]),
    ] {
        let mut view = crate::WebView::new_headless(900, 547);
        view.set_html_no_js(&format!("<style>body {{ margin:0 }} section {{ width:300px; font:16px/20px monospace }}
            i {{ display:inline-block; vertical-align:top; width:40px; height:20px }} b {{ float:right; width:60px; height:30px }}
            .l {{ float:left }} .t {{ height:50px }}</style><section>{html}</section>"));
        let dom = view.dom().unwrap();
        let places: Vec<(i32, i32)> = (0..dom.nodes.len())
            .filter(|&id| matches!(dom.tag(id), Some(crate::dom::Tag::I | crate::dom::Tag::B)))
            .filter_map(|id| view.node_bounds(id)).map(|(x, y, _, _)| (x, y)).collect();
        assert_eq!(places, expected, "{html}");
    }
}

#[test]
fn positioned_drawings_take_the_width_there_is() {
    let mut page = crate::WebView::new_headless(400, 300);
    page.set_html_no_js("<style>div{position:relative;width:200px;height:30px}svg{position:absolute}</style>\
        <div><svg viewBox='0 0 40 20'></svg></div><div><svg viewBox='0 0 40 20' style='inset:0'></svg></div>\
        <div><svg style='inset:0'></svg></div><div><svg viewBox='0 0 40 20' style='left:20px;margin-right:10px'></svg></div>\
        <div><svg viewBox='0 0 40 20' style='height:100%'></svg></div>");
    let dom = page.dom().unwrap();
    let sizes: Vec<_> = (0..dom.nodes.len()).filter(|&id| dom.tag(id) == Some(Tag::Svg))
        .filter_map(|id| page.node_bounds(id)).map(|(_, _, w, h)| (w, h)).collect();
    assert_eq!(sizes, [(200, 100), (200, 100), (300, 150), (170, 85), (60, 30)]);
}

#[test]
fn positioned_children_of_flex_and_grid_containers() {
    // Boxes as Chrome computes them.
    for (container, child, expected) in [
        ("display:flex", "", (54, 11, 32, 20)),
        ("display:flex", "right:16px", (544, 11, 32, 20)),
        ("display:flex", "left:5px;top:7px", (9, 8, 32, 20)),
        ("display:flex;justify-content:center;align-items:center", "", (265, 32, 32, 20)),
        ("display:flex;justify-content:center;align-items:center", "bottom:4px", (265, 56, 32, 20)),
        ("display:flex;justify-content:space-between", "align-self:center", (54, 32, 32, 20)),
        ("display:flex;flex-direction:row-reverse", "", (476, 11, 32, 20)),
        ("display:flex;flex-direction:column;align-items:center", "", (265, 11, 32, 20)),
        ("display:grid;justify-items:center;align-items:end", "", (282, 60, 32, 20)),
        ("display:grid;justify-items:center;align-items:end", "display:flex;right:16px", (544, 60, 32, 20)),
    ] {
        let mut view = crate::WebView::new_headless(900, 547);
        view.set_html_no_js(&format!(r#"<style>body {{ margin:0 }}
            #b {{ position:relative; width:594px; height:80px; padding:10px 84px 6px 50px; box-sizing:border-box }}
            #d {{ position:absolute; margin:1px 2px 0 4px }} i {{ display:block; width:32px; height:20px }}</style>
            <div id=b style="{container}"><b>x</b><div id=d style="{child}"><i></i></div></div>"#));
        let dom = view.dom().unwrap();
        let node = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some("d")).unwrap();
        assert_eq!(view.node_bounds(node), Some(expected), "{container} / {child}");
    }
}

#[test]
fn absolute_flex_uses_positioned_ancestor_through_narrow_wrapper() {
    let mut view = crate::WebView::new_headless(900, 547);
    view.set_html_no_js(r#"<style>
        body { margin:0 }
        header { position:relative; width:540px; height:80px; margin-left:20px }
        section { width:1px }
        nav { display:flex; position:absolute; right:8px; top:6px; gap:12px }
        a { width:80px; height:40px }
        </style>
        <header><section><nav id="nav"><a id="login">Sign in</a><a id="menu">Menu</a></nav></section></header>"#);
    let dom = view.dom().unwrap();
    for (id, x, width) in [("nav", 380, 172), ("login", 380, 80), ("menu", 472, 80)] {
        let node = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some(id)).unwrap();
        assert_eq!(view.node_bounds(node), Some((x, 6, width, 40)), "{id}");
    }
}

#[test]
fn fit_content_preserves_inline_auto_margins_and_capped_child() {
    let mut view = crate::WebView::new_headless(900, 547);
    view.set_html_no_js(r#"<style>
        body { margin:0 }
        section { position:fixed; left:0; right:0; margin:auto;
                  width:fit-content; min-width:506px; max-width:800px }
        section { box-sizing:border-box; height:100%; max-height:52px }
        section * { box-sizing:inherit }
        form { display:inline-flex; margin:auto; width:100%; max-width:400px;
               height:100%; min-height:40px; padding-right:10px }
        span { width:900px }
        </style>
        <section id="panel"><form id="query"><span></span></form></section>"#);
    let dom = view.dom().unwrap();
    for (id, width) in [("panel", 506), ("query", 400)] {
        let node = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some(id)).unwrap();
        let (x, _, w, h) = view.node_bounds(node).unwrap();
        assert_eq!((x, w, h), (197, width, 52), "{id}");
    }
}

#[test]
fn positioned_boxes_are_as_wide_as_their_content_asks() {
    let mut view = crate::WebView::new_headless(1100, 800);
    view.set_html_no_js(r#"<style>
        body { margin:0 }
        .o { position:fixed; left:50%; top:0; width:max-content; padding:56px; max-width:1036px; margin:auto }
        .o > div { display:flex; flex-direction:column; height:20px }
        .f { display:flex; flex-direction:column } .f i { width:20px; height:10px } #w { flex-flow:wrap }
        </style>
        <div class=o id=a><div style="width:min(902px, calc(100vw - 96px))"></div></div>
        <div class=o id=b><div style="width:calc(100vw - 96px)"></div></div>
        <div class=o id=c style="position:absolute;width:fit-content"><div style="width:300px"></div></div>
        <div style="width:100px"><div id=d style="width:max-content"><div style="width:300px;height:1px"></div></div></div>
        <div class=f id=w><i></i><i id=e></i></div>"#);
    let dom = view.dom().unwrap();
    let bounds = |id: &str| {
        let node = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some(id)).unwrap();
        view.node_bounds(node).unwrap()
    };
    assert_eq!(["a", "b", "c", "d"].map(|id| bounds(id).2), [1014, 1116, 412, 300]);
    assert_eq!(bounds("e").0, 20, "flex-flow without a direction means a row");
}

#[test]
fn widths_of_blocks_flex_items_and_fieldsets() {
    // Left edge and width of every <b>, <legend> and <p>, as Chrome shows them.
    for (html, expected) in [
        ("<b style='margin:0 -10px'></b>", &[(-10, 620)][..]),
        ("<b style='margin-right:-10px'></b>", &[(0, 610)]),
        ("<div style='display:flex'><b style='flex:1;display:flex'><p></p><p></p></b></div>", &[(0, 800), (0, 400), (400, 400)]),
        ("<div style='display:flex'><b style='flex:1;min-width:0;display:flex'><p></p><p></p></b></div>",
            &[(0, 600), (0, 400), (400, 400)]),
        ("<div style='display:flex'><b style='flex:0 0 auto;min-width:100%;display:flex'><p></p><p></p></b></div>",
            &[(0, 800), (0, 400), (400, 400)]),
        ("<div style='display:flex;justify-content:center'><p></p><p></p></div>", &[(-100, 400), (300, 400)]),
        ("<div style='display:flex;justify-content:flex-end'><p></p><p></p></div>", &[(-200, 400), (200, 400)]),
        ("<div style='display:flex;justify-content:space-around'><p></p><p></p></div>", &[(0, 400), (400, 400)]),
        ("<div style='display:flex;flex-direction:column;align-items:center'><p style='width:700px'></p></div>", &[(-50, 700)]),
        ("<b style='float:left;max-width:20%'><i></i><i></i><i></i><i></i><i></i></b>", &[(0, 120)]),
        ("<b style='display:inline-block;min-width:50%'>x</b>", &[(0, 300)]),
        ("<fieldset><legend><i></i></legend></fieldset>", &[(16, 34)]),
        ("<fieldset style='display:flex;border:0;margin:0;padding:0'><legend><i></i></legend><b><i></i></b></fieldset>",
            &[(0, 34), (0, 30)]),
    ] {
        let mut view = crate::WebView::new_headless(900, 547);
        view.set_html_no_js(&format!("<style>body {{ margin:0; width:600px; font:16px/20px monospace }} b {{ display:block }}
            p {{ width:400px; height:10px; margin:0; flex:0 0 auto }} i {{ display:inline-block; width:30px; height:10px }}</style>{html}"));
        let dom = view.dom().unwrap();
        let places: Vec<(i32, i32)> = (0..dom.nodes.len())
            .filter(|&id| matches!(dom.tag(id), Some(Tag::B | Tag::P | Tag::Legend)))
            .filter_map(|id| view.node_bounds(id)).map(|(x, _, w, _)| (x, w)).collect();
        assert_eq!(places, expected, "{html}");
    }
}

#[test]
fn escaped_class_names_select() {
    let mut view = crate::WebView::new_headless(900, 547);
    view.set_html_no_js("<style>body { margin:0; width:600px } .\\32 xl\\:a { width:1px } .p > .\\32 xl\\:b { width:2px }
        .x,.\\32 xl\\:c,.y { width:3px } .g { &.\\32 n { width:4px } } .a\\,b { width:5px } .\\[ { width:6px } .z { width:7px }</style>
        <b class='2xl:a'></b><div class=p><b class='2xl:b'></b></div><b class='2xl:c'></b><b class='g 2n'></b><b class='a,b'></b>
        <b class='['></b><b class=z></b><style>b { display:block }</style>");
    let dom = view.dom().unwrap();
    let widths: Vec<i32> = (0..dom.nodes.len()).filter(|&id| dom.tag(id) == Some(Tag::B))
        .filter_map(|id| view.node_bounds(id)).map(|place| place.2).collect();
    assert_eq!(widths, [1, 2, 3, 4, 5, 6, 7]);
}

#[test]
fn sizes_compare_percentages_with_the_container() {
    // Left edge and size of the box in a section of 240 by 100 pixels.
    for (style, expected) in [
        ("width:min(100%,400px)", (0, 240, 20)),
        ("width:max(100%,400px)", (0, 400, 20)),
        ("width:clamp(100px,50%,110px)", (0, 110, 20)),
        ("max-width:min(50%,500px)", (0, 120, 20)),
        ("width:calc(min(100%,400px) - 40px)", (0, 200, 20)),
        ("width:calc(-1 * max(-50%,-500px))", (0, 120, 20)),
        ("width:min(min(100%,400px),max(10%,230px))", (0, 230, 20)),
        ("height:min(50%,400px)", (0, 240, 50)),
        ("padding-top:calc(10% + 5px)", (0, 240, 49)),
        ("padding-block:max(5%,3px)", (0, 240, 44)),
        ("margin:0 min(10%,100px)", (24, 192, 20)),
        ("position:absolute;inset:min(10%,30px)", (24, 192, 80)),
        ("position:absolute;width:100%;left:0", (0, 240, 20)),
    ] {
        let mut view = crate::WebView::new_headless(900, 547);
        view.set_html_no_js(&format!("<style>* {{ box-sizing:border-box }} body {{ margin:0; font:16px/20px monospace }}
            section {{ position:relative; width:240px; height:100px }}</style><section><div style='{style}'>a</div></section>"));
        let dom = view.dom().unwrap();
        let id = (0..dom.nodes.len()).find(|&id| dom.tag(id) == Some(Tag::Div)).unwrap();
        let (x, _, w, h) = view.node_bounds(id).unwrap();
        assert_eq!((x, w, h), expected, "{style}");
    }
    // The content follows when the container turns out to be wider.
    let mut view = crate::WebView::new_headless(900, 547);
    view.set_html_no_js("<style>body { margin:0; position:relative; width:600px } section { width:95px }
        div { position:absolute; left:0; width:100% }</style><section><div><p>a</p></div></section>");
    let dom = view.dom().unwrap();
    let id = (0..dom.nodes.len()).find(|&id| dom.tag(id) == Some(Tag::P)).unwrap();
    assert_eq!(view.node_bounds(id).unwrap().2, 600);
}
