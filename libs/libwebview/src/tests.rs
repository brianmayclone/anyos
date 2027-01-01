//! Tests of a whole view: loading, input, forms and drawing.
use super::*;
use crate::layout::BoxType;

fn find_node_by_id(dom: &dom::Dom, id_value: &str) -> usize {
    dom.nodes
        .iter()
        .position(|node| {
            matches!(
                &node.node_type,
                dom::NodeType::Element { attrs, .. }
                    if attrs.iter().any(|a| a.name == "id" && a.value == id_value)
            )
        })
        .expect("node id")
}

fn find_layout_box_by_node<'a>(bx: &'a LayoutBox, node_id: usize) -> Option<&'a LayoutBox> {
    if bx.node_id == Some(node_id) {
        return Some(bx);
    }
    bx.children
        .iter()
        .find_map(|child| find_layout_box_by_node(child, node_id))
}

fn visible_text_children<'a>(bx: &'a LayoutBox) -> impl Iterator<Item = &'a LayoutBox> {
    bx.children.iter().filter(|child| {
        child
            .text
            .as_ref()
            .map(|text| !text.is_empty())
            .unwrap_or(false)
    })
}

#[test]
fn first_body_block_quirky_margins() {
    for doctype in ["", "<!doctype html>"] {
        let check = |before: &str, tag: &str, css: &str, y: i32| {
            let html = alloc::format!("{doctype}<html><body>{before}<{tag} id=test style='{css}'>abc</{tag}></body></html>");
            let mut view = WebView::new_headless(1365, 900);
            view.set_html_no_js(&html);
            let (x, top, width, _) = view.node_bounds(view.find_node_by_id("test").unwrap()).unwrap();
            assert_eq!((x, top, width), (8, y, 1349), "{html}");
        };
        check("", "div", "margin-top:20px", 20);
        for (tag, margin) in [("pre", 13), ("p", 16), ("h1", 21)] {
            let first = if doctype.is_empty() { 8 } else { margin };
            check("", tag, "margin-top:none", first);
            check("", tag, "margin-block:auto", 8);
            check("", tag, &alloc::format!("margin-top:{margin}px"), margin);
            for before in ["", "<div style='display:none'>hidden</div>"] { check(before, tag, "", first); }
            check("<div style='height:10px'></div>", tag, "", 18 + margin);
        }
    }
}

#[test]
fn script_changes_first_quirky_margin() {
    let mut view = WebView::new_headless(1365, 900);
    view.set_html_no_js("<html><body><p id=test>abc</p></body></html>");
    let id = view.find_node_by_id("test").unwrap();
    assert_eq!(view.node_bounds(id).unwrap().1, 8);
    view.execute_js(&["var p=document.getElementById('test'); p.style.marginTop='30px'".into()]);
    assert_eq!(view.node_bounds(id).unwrap().1, 30);
    view.execute_js(&["p.style.marginTop='16px'".into()]);
    assert_eq!(view.node_bounds(id).unwrap().1, 16);
}

#[test]
fn explicit_background_icon_size_is_preserved() {
    let mut view = WebView::new_headless(300, 120);
    view.set_html_no_js(
        "<a id='brand' style='display:inline-block;width:40px;height:17px;background-image:url(icon.svg);background-position:50% 50%;background-size:40px 20px'></a>"
    );
    let id = find_node_by_id(view.dom().unwrap(), "brand");
    let s = view.resolved_style_ref(id).unwrap();
    assert!(matches!(s.backdrop.background_size, crate::style::BackgroundSizeVal::Explicit(40, 20)));
    assert_eq!((s.backdrop.background_position_x, s.backdrop.background_position_y), (5000, 5000));
    assert!(s.backdrop.background_position_x_is_percent && s.backdrop.background_position_y_is_percent);
}

#[test]
fn background_position_uses_remaining_space_for_percentages_and_keywords() {
    for (position, x, y) in [
        ("center", 30, 15),
        ("25% 80%", 15, 24),
        ("right bottom", 60, 30),
        ("6px 3px", 6, 3),
        ("5000px 0px", 5000, 0),
    ] {
        let mut view = WebView::new_headless(120, 80);
        view.set_html_no_js(&alloc::format!(
            "<style>body{{margin:0}}</style><body><div style='width:80px;height:40px;background-image:url(icon.png);background-size:20px 10px;background-repeat:no-repeat;background-position:{position}'></div></body>"
        ));
        view.add_image("icon.png", alloc::vec![0xffaabbcc; 200], 20, 10);
        view.relayout();
        view.render_viewport_at(0);
        let mut pixels = alloc::vec![0; 120 * 80];
        view.snapshot_viewport_pixels(&mut pixels, 120, 80, 0);
        for (i, px) in pixels.iter().enumerate() {
            let inside = (x..x+20).contains(&(i%120)) && (y..y+10).contains(&(i/120));
            assert_eq!(*px == 0xffaabbcc, inside, "{position} pixel {i}");
        }
    }
}

/// Colors at some points of a page 100 pixels wide and 40 high.
#[cfg(test)]
fn painted(css: &str, points: &[(usize, usize)]) -> Vec<u32> {
    let mut view = WebView::new_headless(100, 40);
    view.set_html_no_js(&alloc::format!(
        "<style>body{{margin:0;background:#fff}}div{{width:80px;height:40px;box-sizing:border-box;{css}}}</style><body><div></div></body>"
    ));
    assert!(!css.contains("url(") || css.ends_with("background:blue") || view.style_image_urls().any(|(_, src, _)| src == "a.png"), "{css}");
    view.add_image("a.png", alloc::vec![0xffff0000; 200], 20, 10);
    view.relayout();
    view.render_viewport_at(0);
    let mut pixels = alloc::vec![0; 100 * 40];
    view.snapshot_viewport_pixels(&mut pixels, 100, 40, 0);
    points.iter().map(|(x, y)| pixels[y * 100 + x] & 0xffffff).collect()
}

#[test]
fn borders_with_depth_have_shades_and_slanted_corners() {
    // Top, right, bottom and left; then the two strokes at the top.
    let sides = [(40, 1), (78, 20), (40, 38), (1, 20)];
    let strokes = [(40, 1), (40, 4), (40, 35), (40, 38)];
    let (dark, light) = (0x2c2c2c, 0xd4d4d4);
    for (css, points, expected) in [
        ("border:6px inset gray", sides, [dark, light, light, dark]),
        ("border:6px outset gray", sides, [light, dark, dark, light]),
        ("border:6px groove gray", strokes, [dark, light, dark, light]),
        ("border:6px ridge gray", strokes, [light, dark, light, dark]),
        // Without a colour of its own the depth stays visible.
        ("border:6px inset", sides, [0x9a9a9a, 0xeeeeee, 0xeeeeee, 0x9a9a9a]),
        ("border:6px double red", [(40, 1), (40, 2), (40, 3), (40, 4)], [0xff0000, 0xffffff, 0xffffff, 0xff0000]),
        // The corner belongs to both sides, divided along its diagonal.
        ("border:8px inset gray", [(75, 1), (78, 5), (2, 38), (1, 34)], [dark, light, light, dark]),
    ] {
        assert_eq!(painted(css, &points), expected, "{css}");
    }
}

#[test]
fn attributes_of_a_rule_give_it_a_flat_line_in_their_colour() {
    for (html, top, bottom) in [
        ("<hr>", 0x9a9a9a, 0xeeeeee),
        ("<hr noshade>", 0x808080, 0x808080),
        ("<hr color=red>", 0xff0000, 0xff0000),
        ("<style>hr{border:0;border-top:1px solid #0000ff}</style><hr color=red>", 0x0000ff, 0xffffff),
    ] {
        let mut view = WebView::new_headless(40, 20);
        view.set_html_no_js(&alloc::format!("<style>body{{margin:0;background:#fff}}hr{{margin:0}}</style>{html}"));
        view.render_viewport_at(0);
        let mut pixels = alloc::vec![0; 40 * 20];
        view.snapshot_viewport_pixels(&mut pixels, 40, 20, 0);
        assert_eq!([pixels[20] & 0xffffff, pixels[60] & 0xffffff], [top, bottom], "{html}");
    }
}

#[test]
fn contents_are_cut_off_at_the_inner_edge_of_the_border() {
    let colors = |css: &str, points: &[(usize, usize)]| {
        let mut view = WebView::new_headless(100, 60);
        view.set_html_no_js(&alloc::format!("<style>body{{margin:0;background:#fff}} #a{{width:80px;height:40px;box-sizing:border-box;{css}}}\
            #b{{width:200px;height:200px;margin:-9px;background:#00f}}</style><div id=a><div id=b></div></div>"));
        view.render_viewport_at(0);
        let mut pixels = alloc::vec![0; 100 * 60];
        view.snapshot_viewport_pixels(&mut pixels, 100, 60, 0);
        points.iter().map(|(x, y)| pixels[y * 100 + x] & 0xffffff).collect::<Vec<u32>>()
    };
    let (red, blue, white) = (0xff0000, 0x0000ff, 0xffffff);
    let at = [(2, 20), (40, 2), (77, 20), (40, 37), (40, 20), (90, 20), (40, 50)];
    let inside = [red, red, red, red, blue, white, white];
    for css in ["overflow:hidden", "overflow:clip", "contain:paint", "contain:strict", "contain:layout style paint"] {
        assert_eq!(colors(&alloc::format!("border:4px solid red;{css}"), &at), inside, "{css}");
    }
    for css in ["contain:layout", "contain:paint;contain:none", "contain:strict;contain:size"] {
        assert_eq!(colors(css, &[(90, 20)]), [blue], "{css}");
    }
    // The inner edge of a round border is round as well: 20 less 4 pixels.
    assert_eq!(colors("border:4px solid red;border-radius:20px;overflow:hidden", &[(7, 7), (10, 10), (20, 5)]), [red, blue, blue]);
}

#[test]
fn layered_backgrounds_and_masks_follow_their_shorthands() {
    let (red, blue, green, white) = (0xff0000, 0x0000ff, 0x008000, 0xffffff);
    for (css, points, colors) in [
        ("background:url(a.png)", [(1, 1), (79, 39), (81, 1)], [red, red, white]),
        ("background:blue url(a.png) repeat-y right", [(1, 1), (70, 1), (70, 39)], [blue, red, red]),
        ("background:url(a.png) right 10px bottom 5px no-repeat", [(69, 34), (71, 34), (69, 36)], [red, white, white]),
        ("background:url(a.png) 0 0/50% auto no-repeat", [(39, 19), (41, 19), (39, 21)], [red, white, white]),
        ("background:url(a.png) no-repeat,linear-gradient(blue,blue) 100% 0/10px 10px no-repeat green",
            [(1, 1), (75, 5), (40, 30)], [red, blue, green]),
        ("background:url(a.png);background:blue", [(1, 1), (40, 20), (79, 39)], [blue; 3]),
        ("background:blue;mask:url(a.png) center/20px no-repeat", [(40, 20), (28, 20), (40, 10)], [blue, white, white]),
        ("background:blue;-webkit-mask:url(a.png) 0 0/10px 10px repeat-x", [(1, 1), (79, 9), (1, 11)], [blue, blue, white]),
        // Several masks join, the first one on top.
        ("background:blue;mask:linear-gradient(red,red) 0 0/10px 100% no-repeat,linear-gradient(red,red) 100% 0/10px 100% no-repeat",
            [(5, 20), (40, 20), (75, 20)], [blue, white, blue]),
        ("background:blue;mask:linear-gradient(red,red) 0 0/50px 100% no-repeat exclude,linear-gradient(red,red) 100% 0/50px 100% no-repeat",
            [(5, 20), (40, 20), (75, 20)], [blue, white, blue]),
        ("background:blue;mask:linear-gradient(red,red) 0 0/50px 100% no-repeat,linear-gradient(red,red);mask-composite:intersect",
            [(5, 20), (40, 20), (75, 20)], [blue, blue, white]),
        ("background:blue;-webkit-mask:linear-gradient(red,red),linear-gradient(red,red) 0 0/50px 100% no-repeat;-webkit-mask-composite:source-out",
            [(5, 20), (40, 20), (75, 20)], [white, white, blue]),
        // The usual way to paint a border with a gradient.
        ("padding:4px;background:blue;mask:linear-gradient(#fff 0 0) content-box,linear-gradient(#fff 0 0);mask-composite:exclude",
            [(2, 20), (40, 20), (40, 2)], [blue, white, blue]),
        ("padding:10px;background:url(a.png) content-box no-repeat", [(1, 1), (11, 11), (31, 11)], [white, red, white]),
        ("background:linear-gradient(90deg,red 50%,blue 50%)", [(1, 1), (30, 1), (60, 1)], [red, red, blue]),
        // Each layer has its own area, the color that of the lowest one.
        ("border:4px solid transparent;background:linear-gradient(red,red) padding-box,linear-gradient(blue,blue) border-box",
            [(40, 20), (2, 20), (40, 38)], [red, blue, blue]),
        ("border:4px solid transparent;border-radius:12px;background:linear-gradient(red,red) padding-box,blue border-box",
            [(40, 20), (2, 20), (0, 0)], [red, blue, white]),
    ] {
        assert_eq!(painted(css, &points), colors, "{css}");
    }
}

#[test]
fn shadows_leave_out_the_box_and_follow_their_offset() {
    let (red, white) = (0xff0000, 0xffffff);
    for (css, points, colors) in [
        ("width:40px;height:20px;box-shadow:0 4px red", [(10, 10), (10, 22), (45, 10)], [white, red, white]),
        ("width:40px;height:20px;margin:4px;box-shadow:0 0 0 2px red", [(20, 10), (3, 10), (20, 25)], [white, red, red]),
        ("box-shadow:inset 0 -3px red", [(10, 38), (10, 1), (1, 20)], [red, white, white]),
        ("border:2px solid white;box-shadow:inset 3px 0 red", [(3, 20), (1, 20), (77, 20)], [red, white, white]),
    ] {
        assert_eq!(painted(css, &points), colors, "{css}");
    }
}

/// Grey values beside a white box as Chrome paints them.
#[test]
fn blurred_shadows_fade_like_a_gaussian() {
    for (css, distances, expected) in [
        ("0 0 40px rgba(0,0,0,.3)", [1, 13, 25, 37, 46], [218, 235, 247, 253, 255]),
        ("0 4px 24px 8px rgba(0,0,0,.2)", [1, 10, 19, 28, 37], [218, 232, 245, 253, 255]),
        ("0 0 4px rgba(0,0,0,.5)", [1, 4, 7, 10, 13], [203, 249, 255, 255, 255]),
    ] {
        for radius in [0, 12] {
            let css = alloc::format!("position:absolute;left:50px;top:-50px;width:100px;height:120px;\
                    background:#fff;border-radius:{radius}px;box-shadow:{css}");
            let points = distances.map(|distance| (50 - distance, 14));
            for (shown, wanted) in painted(&css, &points).into_iter().zip(expected) {
                assert!((shown as u8).abs_diff(wanted) <= 1, "{css}: {} instead of {wanted}", shown as u8);
            }
        }
    }
}

#[test]
fn inline_elements_paint_one_box_per_line() {
    let mut view = WebView::new_headless(200, 200);
    view.set_html_no_js(
        "<style>body{margin:0;font-size:16px}b{border:2px solid red;padding:3px 5px;margin:0 7px}</style>\
             <p id=p style='width:90px;margin:0'>x <b id=b>eins zwei drei vier</b> y</p>",
    );
    let id = find_node_by_id(view.dom().unwrap(), "b");
    let block = find_node_by_id(view.dom().unwrap(), "p");
    let block = find_layout_box_by_node(view.layout_root_ref().unwrap(), block).unwrap();
    let parts: Vec<_> = block.children.iter()
        .flat_map(|line| line.children.iter().filter(|child| child.node_id == Some(id) && child.text.is_none()))
        .collect();
    assert!(parts.len() > 1);
    let last = parts.len() - 1;
    for (i, part) in parts.iter().enumerate() {
        assert_eq!((part.border_left_width, part.border_right_width),
            (if i == 0 { 2 } else { 0 }, if i == last { 2 } else { 0 }));
        assert_eq!((part.border_top_width, part.padding.top), (2, 3));
        assert!(part.width > 7);
    }
}

#[test]
fn scripts_read_custom_properties_and_styles_of_new_elements() {
    let mut view = WebView::new_headless(300, 100);
    view.set_html_no_js("<style>:root{--w:#fff;--none:initial;--empty: ;--on:var(--empty) 7px;--off:var(--none) 8px}\
            .m{--own: calc( 1px + 2px );color:rgb(1,2,3);display:flex}</style><p id=p></p>");
    view.relayout();
    view.execute_js(&[String::from("const g = (e, p) => '[' + getComputedStyle(e).getPropertyValue(p) + ']';\
            const p = document.getElementById('p'), m = document.createElement('div'); m.className = 'm'; p.append(m);\
            console.log(g(p, '--w'), g(p, '--none'), g(p, '--on'), g(p, '--off'), g(p, '--own'));\
            console.log(g(m, '--own'), g(m, '--w'), g(m, 'color'), g(m, 'display'));")]);
    assert_eq!(view.js_console().join(" "),
        "[#fff] [] [7px] [] [] [calc( 1px + 2px )] [#fff] [rgb(1, 2, 3)] [flex]");
}

#[test]
fn sixteenths_of_a_rem_are_whole_pixels() {
    for (css, width) in [
        ("width:.0625rem", 1), ("width:.8125rem", 13), ("width:1.1875em", 19), ("width:2.3125rem", 37),
        ("width:0;margin-left:-.3125rem;padding-left:.6875rem", 11),
        ("width:0;border-left:.0625rem solid", 1), ("width:0;border-left:.2px solid", 1),
        ("width:0;border-left:1.9px solid", 1), ("width:0;border-left:0 solid", 0),
    ] {
        let mut view = WebView::new_headless(300, 100);
        view.set_html_no_js(&alloc::format!("<div id=a style='{css}'></div>"));
        let id = find_node_by_id(view.dom().unwrap(), "a");
        assert_eq!(find_layout_box_by_node(view.layout_root_ref().unwrap(), id).unwrap().width, width, "{css}");
    }
}

#[test]
fn lines_only_end_at_opportunities_and_show_an_ellipsis() {
    let lines = |css: &str, html: &str| {
        let mut view = WebView::new_headless(300, 200);
        view.set_html_no_js(&alloc::format!(
            "<style>body{{margin:0;font-size:16px}}p{{margin:0;width:120px;{css}}}</style><p id=p>{html}</p>"));
        let id = find_node_by_id(view.dom().unwrap(), "p");
        let block = find_layout_box_by_node(view.layout_root_ref().unwrap(), id).unwrap();
        block.children.iter().filter(|line| line.box_type == BoxType::LineBox).map(|line| {
            line.children.iter().filter_map(|run| run.text.as_deref()).collect::<String>()
        }).collect::<Vec<_>>()
    };
    // Elements do not separate words.
    assert_eq!(lines("", "eins zwei<b>drei</b><i>vier</i>"), ["eins", "zweidreivier"]);
    assert_eq!(lines("white-space:nowrap", "<a>eins zwei drei </a><b>vier fünf</b>").len(), 1);
    let cut = lines("white-space:nowrap;overflow:hidden;text-overflow:ellipsis", "<a>eins zwei drei </a><b>vier fünf</b>");
    assert!(cut.len() == 1 && cut[0].ends_with('…') && cut[0].starts_with("eins"), "{cut:?}");
    assert_eq!(lines("overflow:hidden;text-overflow:ellipsis", "kurz"), ["kurz"]);
    // Spaces at the ends take no room.
    for text in ["\n kurz\n ", "<i> kurz</i> ", "kurz <!-- --> "] {
        assert_eq!(lines("float:left;width:auto;white-space:nowrap;overflow:hidden;text-overflow:ellipsis", text), ["kurz"]);
    }
}

#[test]
fn declared_shadow_trees_render_and_are_taken_over_by_scripts() {
    let mut view = WebView::new_headless(300, 200);
    view.set_html_no_js("<x-a id=a><template shadowrootmode=open><style>b{display:block;width:90px}</style>\
            <b><!--m--><slot></slot></b></template>text</x-a><template id=t shadowrootmode=no><i></i></template>");
    let width = |view: &WebView| {
        let dom = view.dom().unwrap();
        let bold = (0..dom.nodes.len()).find(|&id| dom.tag(id) == Some(dom::Tag::B)).unwrap();
        find_layout_box_by_node(view.layout_root_ref().unwrap(), bold).map(|bx| (bx.width, bx.height > 10))
    };
    assert_eq!(width(&view), Some((90, true)));
    view.execute_js(&[String::from("
            const a = document.getElementById('a'), root = a.shadowRoot;
            console.log(root.mode, root.host === a, root.querySelectorAll('b').length, a.childNodes.length,
                root.querySelector('b').firstChild.nodeType, document.querySelectorAll('b, template').length);
            const same = a.attachShadow({mode: 'open'});
            console.log(same === root, root.childNodes.length);
        ")]);
    assert_eq!(view.js_console(), ["open true 1 1 8 1", "true 0"]);
}

#[test]
fn stretched_lines_and_items_place_their_children() {
    let mut view = WebView::new_headless(600, 400);
    view.set_html_no_js(r#"<style>body{margin:0}div{display:flex}b{display:block;width:10px;height:10px}</style>
            <div style="flex-wrap:wrap;height:80px"><b></b><div id=a style="flex-wrap:wrap;align-items:center"><b id=b></b></div></div>
            <div><b style="height:100px"></b><div id=c style="flex-direction:column"><b></b><b id=d style="margin-top:auto"></b></div></div>
            <div style="flex-wrap:wrap;height:60px;width:20px;align-content:space-between"><b></b><b></b><b id=e></b></div>
            <p id=f style="margin:0;white-space:pre-line;line-height:20px">x  y
            z</p>"#);
    let rect = |name: &str| {
        let dom = view.dom().unwrap();
        view.node_bounds((0..dom.nodes.len()).find(|&id| dom.attr(id, "id") == Some(name)).unwrap()).unwrap()
    };
    assert_eq!(rect("a"), (10, 0, 10, 80));
    assert_eq!(rect("b"), (10, 35, 10, 10));
    assert_eq!(rect("c"), (10, 80, 10, 100));
    assert_eq!(rect("d"), (10, 170, 10, 10));
    assert_eq!(rect("e"), (0, 230, 10, 10));
    assert_eq!(rect("f").3, 40);
}

#[test]
fn inline_boxes_ignore_their_width_but_items_take_it() {
    let mut view = WebView::new_headless(600, 200);
    view.set_html_no_js(r#"<style>s{width:7px;height:9px}</style><div style="display:flex">
            <div id=a><a style="display:inline-block"><s>long label</s></a></div><s id=b>x</s>
            <div id=c><p style="display:inline-flex"><s>x</s></p></div></div>"#);
    let width = |name: &str| {
        let dom = view.dom().unwrap();
        let id = (0..dom.nodes.len()).find(|&id| dom.attr(id, "id") == Some(name)).unwrap();
        find_layout_box_by_node(view.layout_root_ref().unwrap(), id).unwrap().width
    };
    assert!(width("a") > 40, "{}", width("a"));
    assert_eq!((width("b"), width("c")), (7, 7));
}

#[test]
fn positioned_boxes_refer_to_their_inline_element() {
    let html = r#"<style>body{margin:0;font:16px/20px Ahem} i{position:absolute} s{text-decoration:none}</style>
            <p style="margin:0">ab<span style="position:relative">cd<i id=a style="left:0;top:100%;width:100%;height:3px"></i
            ></span><span style="position:relative"><i id=b style="right:-10px;top:2px;width:5px;height:5px"></i></span
            >ef<s><i id=c style="display:block;width:4px;height:4px"></i></s>gh</p>"#;
    fn place(bx: &LayoutBox, id: usize, x: i32, y: i32) -> Option<[i32; 4]> {
        let (x, y) = (x + bx.x, y + bx.y);
        if bx.node_id == Some(id) {
            return Some([x, y, bx.width, bx.height]);
        }
        bx.children.iter().find_map(|child| place(child, id, x, y))
    }
    let mut view = WebView::new_headless(400, 200);
    view.set_html_no_js(html);
    let rect = |view: &WebView, name: &str| {
        let dom = view.dom().unwrap();
        let id = (0..dom.nodes.len()).find(|&id| dom.attr(id, "id") == Some(name)).unwrap();
        place(view.layout_root_ref().unwrap(), id, 0, 0).unwrap()
    };
    let [x, y, width, height] = rect(&view, "a");
    assert!(x > 0 && width > 0 && (14..=22).contains(&y), "{x} {y} {width}");
    assert_eq!(height, 3);
    assert_eq!(rect(&view, "b")[0], x + width + 10 - 5);
    // The static position of a block is below the text before it.
    assert_eq!(rect(&view, "c"), [0, 20, 4, 4]);
}

#[test]
fn logical_sizes_and_edges_follow_the_physical_ones() {
    let mut view = WebView::new_headless(600, 200);
    view.set_html_no_js("<style>body{margin:0}#a{inline-size:10px;min-inline-size:50%;padding-inline:8px 16px;\
            margin-block:3px 5px;border-inline-end:4px solid red;border-block-width:1px 2px;border-block-style:solid}\
            #f{float:right;width:40px}#f td{padding:0}#f i{display:block;width:100px}</style>\
            <div id=a></div><table id=f cellspacing=0><tr><td><i></i></table>");
    let dom = view.dom().unwrap();
    let find = |id| find_layout_box_by_node(view.layout_root_ref().unwrap(), find_node_by_id(dom, id)).unwrap();
    let a = find("a");
    assert_eq!((a.width, a.height, a.y), (300 + 24 + 4, 3, 0));
    // A table is never narrower than its content.
    assert_eq!((find("f").x, find("f").width), (500, 100));
}

#[test]
fn generated_content_is_a_flex_item() {
    let mut view = WebView::new_headless(300, 100);
    view.set_html_no_js(
        "<style>body{margin:0}div{display:flex;gap:10px;width:300px}i{width:50px;height:10px}\
             .a::before{content:'';width:16px;height:16px;margin-right:4px}\
             .b{justify-content:space-between}.b::before,.b::after{content:''}</style>\
             <div class=a><i id=a></i></div><div class=b><i id=b></i></div>",
    );
    let x = |name| {
        let id = find_node_by_id(view.dom().unwrap(), name);
        find_layout_box_by_node(view.layout_root_ref().unwrap(), id).unwrap().x
    };
    assert_eq!((x("a"), x("b")), (30, 125));
}

#[test]
fn negative_text_indent_only_offsets_the_first_line() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_no_js(
        "<a id='brand' style='display:inline-block;width:90px;overflow:hidden;text-indent:-10000px'>Logo<br>Next</a>"
    );
    let id = find_node_by_id(view.dom().unwrap(), "brand");
    let link = find_layout_box_by_node(view.layout_root_ref().unwrap(), id).unwrap();
    let mut text = link.children.iter().flat_map(visible_text_children);
    assert_eq!(text.next().unwrap().x, -10000);
    assert_eq!(text.next().unwrap().x, 0);
}

#[test]
fn dark_canvas_restyles_default_body_text() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_no_js("<html><body><h1 id='heading'>Heading</h1><p id='explicit' style='color:#123456'>Explicit</p></body></html>");
    view.execute_js(&[String::from("document.documentElement.style.setProperty('color-scheme', 'dark')")]);
    view.relayout();
    let dom = view.dom().unwrap();
    let heading = find_node_by_id(dom, "heading");
    let explicit = find_node_by_id(dom, "explicit");
    assert_eq!(view.resolved_style_ref(heading).unwrap().color, 0xFFFFFFFF);
    assert_eq!(view.resolved_style_ref(explicit).unwrap().color, 0xFF123456);
}

#[test]
fn unknown_keywords_leave_the_earlier_value() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_no_js("<style>p{white-space:pre-wrap;white-space:-moz-pre-wrap!important;white-space:-o-pre-wrap;\
            text-align:right;text-align:middle;display:flex;display:-ms-flexbox}button{display:inline}</style><p id=p>a</p><button id=b>b</button>");
    let style = |id| view.resolved_style_ref(find_node_by_id(view.dom().unwrap(), id)).unwrap();
    let p = style("p");
    assert!(p.white_space == style::WhiteSpace::PreWrap && p.text_align == style::TextAlignVal::Right);
    assert!(p.display == style::Display::Flex && style("b").display == style::Display::InlineBlock);
}

#[test]
fn link_matches_what_has_an_address() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_no_js("<style>a:link,a:visited{color:#010203}#c a:any-link{color:#040506}a:not(:link){color:#070809}</style>\
            <a id=a href=x>a</a><a id=b>b</a><p id=c><a id=d href=y>d</a></p>");
    let color = |view: &WebView, id| view.resolved_style_ref(find_node_by_id(view.dom().unwrap(), id)).unwrap().color & 0xFFFFFF;
    assert_eq!(["a", "b", "d"].map(|id| color(&view, id)), [0x010203, 0x070809, 0x040506]);
    view.execute_js(&[String::from("a.removeAttribute('href');b.href='z'")]);
    view.relayout();
    assert_eq!(["a", "b", "d"].map(|id| color(&view, id)), [0x070809, 0x010203, 0x040506]);
}

#[test]
fn light_dark_follows_the_scheme_of_the_element() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_no_js("<style>:root{color-scheme:light;--c:light-dark(rgb(1, 2, 3), var(--d));--d:#040506}\
            p{background:light-dark(#111111,#222222);border:1px solid light-dark(#333333,#444444);color:var(--c)}\
            #i{color-scheme:dark}#x{background-color:light-dark(red)}</style>\
            <main><p id=p>a</p><p id=i><b id=b style='background-color:LIGHT-DARK(#111111, #222222)'>b</b></p><u id=x>c</u></main>");
    let look = |view: &WebView, id| {
        let style = view.resolved_style_ref(find_node_by_id(view.dom().unwrap(), id)).unwrap();
        (style.background_color & 0xFFFFFF, style.color & 0xFFFFFF)
    };
    assert_eq!(look(&view, "p"), (0x111111, 0x010203));
    assert_eq!(look(&view, "i"), (0x222222, 0x040506));
    assert_eq!(look(&view, "b").0, 0x222222);
    assert_eq!(view.resolved_style_ref(find_node_by_id(view.dom().unwrap(), "x")).unwrap().background_color, 0);
    view.execute_js(&[String::from("document.documentElement.style.colorScheme = 'dark'")]);
    view.relayout();
    assert_eq!(look(&view, "p"), (0x222222, 0x040506));
}

#[test]
fn links_without_a_colour_can_be_read_in_both_schemes() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_no_js("<style>.d{color-scheme:dark}.c{color:#123456}</style><a id=l href=x>l</a>\
            <p class=d><a id=d href=x>d</a><a id=c class=c href=x>c</a><a id=n>n</a></p>");
    let color = |id| view.resolved_style_ref(find_node_by_id(view.dom().unwrap(), id)).unwrap().color & 0xFFFFFF;
    assert_eq!(["l", "d", "c"].map(color), [0x0000EE, 0x9E9EFF, 0x123456]);
    assert_ne!(color("n"), 0x9E9EFF);
}

#[test]
fn the_page_background_comes_from_html_then_body_then_the_embedder() {
    let color = |html: &str| {
        let dom = html::parse(html);
        let (styles, _) = style::resolve_styles(&dom, &[], 640, 480, &mut Vec::new());
        resolve_root_background_color(&dom, &styles, 0xFF181818)
    };
    assert_eq!(color("<html><body>x"), 0xFF181818);
    assert_eq!(color("<html><body style='background:#123456'>x"), 0xFF123456);
    assert_eq!(color("<html style='background:#abcdef'><body style='background:#123456'>x"), 0xFFABCDEF);
}

#[test]
fn dark_canvas_defaults_preserve_author_colors() {
    let dom = html::parse(
        "<html style='color-scheme:dark'><body><p id='plain'>plain</p><p id='colored' style='color:#123456'>colored</p></body></html>",
    );
    let (styles, _) = style::resolve_styles(&dom, &[], 640, 480, &mut Vec::new());
    assert_eq!(resolve_root_background_color(&dom, &styles, 0xFFFFFFFF), 0xFF1C1B22);
    assert_eq!(styles[find_node_by_id(&dom, "plain")].color, 0xFFFFFFFF);
    assert_eq!(styles[find_node_by_id(&dom, "colored")].color, 0xFF123456);

    let dom = html::parse("<html style='color-scheme:dark;color:black;background:white'><body><p id='plain'>plain</p></body></html>");
    let (styles, _) = style::resolve_styles(&dom, &[], 640, 480, &mut Vec::new());
    assert_eq!(resolve_root_background_color(&dom, &styles, 0xFFFFFFFF), 0xFFFFFFFF);
    assert_eq!(styles[find_node_by_id(&dom, "plain")].color, 0xFF000000);
}

#[test]
fn navigation_drops_old_styles_and_per_node_effects() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_dom_only("<div id='card' style='width:100px;height:20px'>first</div>");
    view.relayout();
    let card = find_node_by_id(view.dom().unwrap(), "card");
    let old_styles = Arc::downgrade(&view.prev_styles);
    // Model the last animation tick before a navigation. Node indices
    // are local to the document and can immediately be recycled.
    view.anim_overrides.push((card, css::parse_inline_style("width: 1px")));
    view.scroll_offsets.push((card, 450, 0));
    view.navigate_clear();
    assert!(old_styles.upgrade().is_none());
    assert!(view.scroll_offsets.is_empty());
    view.set_html_dom_only("<div id='card' style='width:300px;height:20px'>second</div>");
    view.relayout();
    assert_eq!(view.node_bounds(card).unwrap().2, 300);
}

#[test]
fn inline_wrap_discards_space_after_overwide_word() {
    let mut wv = WebView::new(220, 160);
    wv.set_url("https://example.test/");
    wv.set_html_no_js(
        r#"
            <html><body>
              <div id="item"><a id="topic">abcdefghij &amp; xyz</a></div>
            </body></html>
            "#,
    );
    wv.add_stylesheet(
        r#"
            body { margin: 0; }
            #item { width: 80px; }
            #topic {
                display: block;
                width: 80px;
                font-family: Ahem;
                font-size: 10px;
                line-height: 12px;
            }
            "#,
    );
    wv.relayout();

    let topic = {
        let dom = wv.dom().expect("dom");
        find_node_by_id(dom, "topic")
    };
    let root = wv.layout_root_ref().expect("layout root");
    let bx = find_layout_box_by_node(root, topic).expect("topic layout box");
    let lines: Vec<&LayoutBox> = bx
        .children
        .iter()
        .filter(|child| child.box_type == BoxType::LineBox)
        .collect();
    assert!(lines.len() >= 2, "expected wrapped inline content");

    for line in lines {
        if let Some(first) = visible_text_children(line).next() {
            assert_ne!(first.text.as_deref(), Some(" "));
        }
        let mut prev_end = i32::MIN;
        for child in visible_text_children(line).filter(|child| {
            child
                .text
                .as_ref()
                .map(|text| !text.trim().is_empty())
                .unwrap_or(false)
        }) {
            assert!(
                child.x >= prev_end,
                "text run {:?} overlaps previous run on the same line",
                child.text
            );
            prev_end = child.x + child.width;
        }
    }
}

#[test]
fn flex_item_max_content_honors_descendant_min_width() {
    let mut wv = WebView::new(320, 160);
    wv.set_url("https://example.test/");
    wv.set_html_no_js(
        r#"
            <html><body>
              <ul id="bar">
                <li id="item">
                  <button id="nav-button" class="nav_btn">
                    <span>X</span>
                  </button>
                </li>
              </ul>
            </body></html>
            "#,
    );
    wv.add_stylesheet(
        r#"
            body { margin: 0; }
            #bar {
                display: flex;
                width: 120px;
                margin: 0;
                padding: 0;
                list-style: none;
            }
            #item { margin-left: 32px; }
            .nav_btn {
                display: flex;
                flex-direction: column;
                width: 100%;
                min-width: 48px;
                height: 48px;
                padding: 0;
                border: 0;
            }
            "#,
    );
    wv.relayout();

    let (bar, item, button) = {
        let dom = wv.dom().expect("dom");
        (
            find_node_by_id(dom, "bar"),
            find_node_by_id(dom, "item"),
            find_node_by_id(dom, "nav-button"),
        )
    };
    let style = wv.resolved_style_ref(button).expect("button style");
    assert_eq!(style.min_width, 48);
    assert!(matches!(style.display, Display::Flex));
    assert_eq!(style.width_pct, Some(10_000));

    let root = wv.layout_root_ref().expect("layout root");
    let bar_bx = find_layout_box_by_node(root, bar).expect("bar layout box");
    let item_bx = find_layout_box_by_node(root, item).expect("item layout box");
    let bx = find_layout_box_by_node(root, button).expect("button layout box");
    assert_eq!(bar_bx.width, 120);
    assert_eq!(item_bx.width, 48);
    assert_eq!(bx.width, 48);
}

#[test]
fn progress_control_respects_author_size_and_value_ratio() {
    let mut wv = WebView::new(500, 160);
    wv.set_url("https://browserbench.org/Speedometer3.1/");
    wv.set_html_no_js(
        r#"
            <html><body>
              <div id="track"><progress id="progress-completed" max="580" value="290"></progress></div>
            </body></html>
            "#,
    );
    wv.add_stylesheet(
        r#"
            body { margin: 0; }
            #track { width: 400px; }
            #progress-completed {
                width: 100%;
                height: 6px;
                appearance: none;
                border: none;
            }
            "#,
    );
    wv.relayout();

    let progress = {
        let dom = wv.dom().expect("dom");
        find_node_by_id(dom, "progress-completed")
    };
    let root = wv.layout_root_ref().expect("layout root");
    let bx = find_layout_box_by_node(root, progress).expect("progress layout box");

    assert!(matches!(bx.form_field, Some(FormFieldKind::Progress)));
    assert_eq!(bx.width, 400);
    assert_eq!(bx.height, 6);
    assert_eq!(bx.form.value.as_deref(), Some("500"));
}

#[test]
fn js_inserted_elements_are_restyled_against_external_css() {
    let mut wv = WebView::new(800, 600);
    wv.set_url("https://example.test/");
    wv.set_html_no_js("<html><body><div id=\"root\"></div></body></html>");
    wv.add_stylesheet(
        r#"
            .text-white { color: #fff; }
            .surface { background-color: #020617; }
            .hero { font-size: 48px; display: flex; }
            "#,
    );
    wv.relayout();

    assert!(wv.execute_js(&[String::from(
        r#"
            const el = document.createElement('h1');
            el.id = 'hero';
            el.className = 'text-white surface hero';
            el.textContent = 'CoreVM';
            document.getElementById('root').appendChild(el);
            "#,
    )]));

    let hero = {
        let dom = wv.dom().expect("dom");
        find_node_by_id(dom, "hero")
    };
    let style = wv.resolved_style_ref(hero).expect("computed style");

    assert_eq!(style.color, 0xFFFFFFFF);
    assert_eq!(style.background_color, 0xFF020617);
    assert_eq!(style.font_size.px(), 48);
    assert!(matches!(style.display, Display::Flex));
}

#[test]
fn author_layered_css_overrides_browser_defaults() {
    let mut wv = WebView::new(1280, 900);
    wv.set_url("https://example.test/");
    wv.set_html_no_js(
        r##"<html><body class="text-white"><h1 id="hero" class="text-8xl">CoreVM</h1><a id="link" href="#">Link</a></body></html>"##,
    );
    wv.add_stylesheet(
        r#"
            @layer theme {
                :root { --text-8xl: 6rem; --color-white: #fff; }
            }
            @layer base {
                h1, h2, h3, h4, h5, h6 { font-size: inherit; font-weight: inherit; }
                a { color: inherit; text-decoration: inherit; }
            }
            @layer utilities {
                .text-8xl { font-size: var(--text-8xl); }
                .text-white { color: var(--color-white); }
            }
            "#,
    );
    wv.relayout();

    let (hero, link) = {
        let dom = wv.dom().expect("dom");
        (find_node_by_id(dom, "hero"), find_node_by_id(dom, "link"))
    };
    let hero_style = wv.resolved_style_ref(hero).expect("hero style");
    let link_style = wv.resolved_style_ref(link).expect("link style");

    assert_eq!(hero_style.font_size.px(), 96);
    assert_eq!(link_style.color, 0xFFFFFFFF);
    assert!(matches!(link_style.text_decoration, style::TextDeco::None));
}

#[test]
fn hidden_controls_follow_tree_order_and_disabled_fieldsets() {
    let mut wv = WebView::new(800, 600);
    wv.set_html_no_js(
        r#"<form id="lookup">
                <fieldset disabled>
                    <legend><input type="hidden" name="a" value="first"></legend>
                    <legend><input type="hidden" name="skip" value="second"></legend>
                    <input type="hidden" name="skip" value="disabled">
                </fieldset>
                <input type="hidden" name="skip" form="missing">
                <input type="hidden" name="skip" disabled>
                <template><input type="hidden" name="skip"></template>
                <datalist><input type="hidden" name="skip"></datalist>
                <button id="submit" name="a" value="go">Go</button>
                <div style="display:none"><input type="HIDDEN" name="a" value="last"></div>
            </form>
            <input form="lookup" type="hidden" name="external">"#,
    );
    let submit = find_node_by_id(wv.dom().unwrap(), "submit");
    let data = wv.collect_form_data_for_node(submit);
    let pairs: Vec<_> = data.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    assert_eq!(
        pairs,
        [("a", "first"), ("a", "go"), ("a", "last"), ("external", "")]
    );
}

#[test]
fn named_form_target_includes_hidden_frames_and_submitter_overrides() {
    let mut view = WebView::new(800, 600);
    view.set_html_no_js(r#"
        <template><iframe name="answer"></iframe></template>
        <iframe name="Answer"></iframe>
        <iframe name="answer" hidden id="first"></iframe>
        <iframe name="answer"></iframe>
        <iframe name="other" id="second"></iframe>
        <iframe name="_self"></iframe>
        <form id="f" target="answer">
          <input id="text" formtarget="other">
          <button id="empty" formtarget=""></button>
          <button id="same" formtarget="_self"></button>
        </form>
        <button id="external" form="f" formtarget="other"></button>"#);
    let id = |name| find_node_by_id(view.dom().unwrap(), name);
    for name in ["f", "text"] {
        assert_eq!(view.form_target_frame(id(name)), Some(id("first")));
    }
    assert_eq!(view.form_target_frame(id("external")), Some(id("second")));
    for name in ["empty", "same"] {
        assert_eq!(view.form_target_frame(id(name)), None);
    }
}

#[test]
fn controls_can_be_associated_with_form_attribute() {
    let mut wv = WebView::new(800, 600);
    wv.set_url("https://example.test/");
    wv.set_html_no_js(
        r#"
            <html><body>
              <form id="search" action="/search"></form>
              <input id="q" name="q" form="search" value="test">
              <button id="go" form="search">Search</button>
            </body></html>
            "#,
    );

    let dom = wv.dom().expect("dom");
    let form = find_node_by_id(dom, "search");
    let input = find_node_by_id(dom, "q");
    let button = find_node_by_id(dom, "go");

    assert_eq!(WebView::find_form_for_node_in_dom(dom, input), Some(form));
    assert_eq!(WebView::find_form_for_node_in_dom(dom, button), Some(form));
    assert_eq!(
        wv.form_action_for_node(button),
        Some((
            String::from("/search"),
            String::from("GET"),
            String::from("application/x-www-form-urlencoded"),
        ))
    );
}

#[test]
fn only_real_submit_buttons_submit_forms() {
    let mut wv = WebView::new(800, 600);
    wv.set_url("https://example.test/");
    wv.set_html_no_js(
        r#"
            <html><body>
              <form id="f" action="/search">
                <input id="plain" type="button" value="Plain">
                <button id="button" type="button">No submit</button>
                <button id="submit">Submit</button>
              </form>
            </body></html>
            "#,
    );
    wv.relayout();

    let dom = wv.dom().expect("dom");
    let plain = find_node_by_id(dom, "plain");
    let button = find_node_by_id(dom, "button");
    let submit = find_node_by_id(dom, "submit");

    assert!(!wv.node_is_submit_button(plain));
    assert!(!wv.node_is_submit_button(button));
    assert!(wv.node_is_submit_button(submit));
}

#[test]
fn search_input_respects_author_chrome() {
    let mut view = WebView::new_headless(800, 600);
    view.set_html_no_js(r#"<body>
          <input type=search id=plain>
          <input type=search id=custom style="-webkit-appearance:none;background:transparent">
          <input type=search id=rounded style="display:block;border-radius:6px">
          <input type=search id=solid style="background-color:#ffeedd">
        </body>"#);
    view.relayout();
    let dom = view.dom().unwrap();
    let root = view.layout_root_ref().unwrap();
    for id in ["plain", "custom", "rounded", "solid"] {
        let bx = find_layout_box_by_node(root, find_node_by_id(dom, id)).unwrap();
        assert!(matches!(bx.form_field, Some(FormFieldKind::TextInput)));
        assert_eq!(bx.native_look, id == "plain", "{id}");
    }
}

#[test]
fn block_textarea_keeps_resolved_width() {
    let mut view = WebView::new_headless(900, 547);
    view.set_html_no_js(r#"<style>
            section {width:420px}
            textarea {display:block; box-sizing:border-box; padding:4px; border:2px solid teal}
            #fill {width:100%}
            #part {width:calc(50% - 10px)}
            #bound {width:100%; max-width:320px}
            #grow {flex:1; min-width:0}
        </style><body><section>
          <textarea id=fill name=q rows=1></textarea>
          <textarea id=part></textarea>
          <textarea id=bound></textarea>
          <div style="display:flex"><textarea id=grow></textarea><div style="width:60px"></div></div>
        </section></body>"#);
    view.relayout();
    let dom = view.dom().unwrap();
    let root = view.layout_root_ref().unwrap();
    for (id, width) in [("fill", 420), ("part", 200), ("bound", 320), ("grow", 360)] {
        let bx = find_layout_box_by_node(root, find_node_by_id(dom, id)).unwrap();
        assert_eq!(bx.width, width, "{id}");
    }
}

#[test]
fn search_textarea_is_single_line_submit_control() {
    let mut wv = WebView::new(800, 600);
    wv.set_url("https://www.google.de/");
    wv.set_html_no_js(
        r#"
            <html><body>
              <form id="f" action="/search">
                <textarea id="q" name="q" rows="1"></textarea>
                <input id="go" type="submit" value="Google Suche">
              </form>
            </body></html>
            "#,
    );
    wv.relayout();

    let dom = wv.dom().expect("dom");
    let q = find_node_by_id(dom, "q");
    let root = wv.layout_root_ref().expect("layout root");
    let bx = find_layout_box_by_node(root, q).expect("query layout box");

    assert!(matches!(bx.form_field, Some(FormFieldKind::TextInput)));
    assert!(!bx.form.is_search);
    assert!(bx.height <= 40);
}

#[test]
fn nested_control_hover_enters_and_leaves_each_boundary_once() {
    let mut view = WebView::new_headless(300, 240);
    view.set_html_no_js(r#"<div id="bar"><span id="one">a</span><span id="two">b</span></div>"#);
    view.execute_js(&[String::from(r#"
            for (const id of ['bar','one','two']) {
                const el = document.getElementById(id);
                el.addEventListener('mouseenter', e => console.log('+'+e.target.id));
                el.addEventListener('mouseleave', e => console.log('-'+e.target.id));
            }
        "#)]);
    let dom = view.dom().unwrap();
    let find = |name| (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some(name)).unwrap();
    let (one, two) = (Some(find("one")), Some(find("two")));
    let at = hover::MouseAt { x: 1, y: 1, scroll: 0, pressed: false, clicks: 0 };
    for target in [one, two, None] {
        view.move_mouse(target, at);
    }
    assert_eq!(view.js_console().join(" "), "+bar +one -one +two -two -bar");
}

#[test]
fn dynamic_hover_state_restyles_cache_and_matches_ancestors() {
    let mut wv = WebView::new(800, 600);
    wv.set_url("https://example.test/");
    wv.set_html_no_js(
        r#"
            <html><body>
              <div id="menu">
                <span id="item">Products</span>
                <div id="panel">Mega menu</div>
              </div>
            </body></html>
            "#,
    );
    wv.add_stylesheet(
        r#"
            #panel { display: none; }
            #menu:hover #panel { display: block; }
            "#,
    );
    wv.relayout();

    let (item, panel) = {
        let dom = wv.dom().expect("dom");
        (find_node_by_id(dom, "item"), find_node_by_id(dom, "panel"))
    };

    assert!(matches!(
        wv.resolved_style_ref(panel).expect("panel before").display,
        Display::None
    ));

    assert!(wv.set_hovered_node(Some(item)));

    assert!(matches!(
        wv.resolved_style_ref(panel).expect("panel after").display,
        Display::Block
    ));
}

#[test]
fn icon_button_keeps_its_label_and_does_not_navigate_to_a_script_url() {
    let mut view = WebView::new_headless(400, 200);
    view.set_html_no_js(r#"<style>body{margin:0}
          #icon{display:block;width:20px;height:20px;position:relative}
          #icon::after{position:absolute;top:100%;content:attr(aria-label);white-space:nowrap;padding:10px 15px}
        </style><body><a id=icon href=" JaVaScRiPt:void(0)" aria-label="Settings and Quick Links"></a>
        <a id=article href="/javascript:guide">Guide</a></body>"#);
    let dom = view.dom().unwrap();
    let icon = find_node_by_id(dom, "icon");
    let bx = find_layout_box_by_node(view.layout_root.as_ref().unwrap(), icon).unwrap();
    let label = bx.children.iter().find(|c| c.is_out_of_flow).unwrap();
    assert!(label.width > 100);
    assert_eq!(view.link_url_for_node(icon), None);
    assert_eq!(view.link_url_for_node(find_node_by_id(dom,"article")), Some("/javascript:guide"));
}

#[test]
fn out_of_flow_generated_backplate_does_not_push_siblings_on_button_update() {
    let mut view = WebView::new_headless(400, 240);
    view.set_html_no_js(r#"<style>body{margin:0}
            #row{position:relative;height:136px}
            #row::before{content:'';position:absolute;inset:0;background:red;z-index:-1}
            #prev{position:absolute;top:50%;height:20px;width:20px}
            #prev.off{pointer-events:none}
            #pane{height:136px;overflow:hidden}
        </style><body><div id=row><div id=nav><div id=prev class=off></div></div><div id=pane></div></div></body>"#);
    let pane = find_node_by_id(view.dom().unwrap(), "pane");
    let check = |view: &WebView| {
        let root = view.layout_root.as_ref().unwrap();
        assert_eq!(find_layout_box_by_node(root, pane).unwrap().y, 0);
        assert_eq!(view.hit_test_node_viewport(80, 60, 0), Some(pane));
    };
    check(&view);
    assert!(view.execute_js(&[String::from("document.getElementById('prev').className='on'")]));
    check(&view);
}

#[test]
fn fixed_dialog_keeps_viewport_geometry_after_wrapper_mutation() {
    let mut view = WebView::new_headless(900, 600);
    view.set_html_no_js(r#"<html><body style="margin:0"><div id="article" style="height:12000px"></div><div id="wrap">
            <div id="shade" style="position:fixed;top:0;left:0;width:100%;height:100%"></div>
            <div id="dialog" style="position:fixed;top:15%;left:0;right:0;margin:0 auto;width:600px;height:340px"></div>
        </div></body></html>"#);
    view.relayout();
    let dom = view.dom().unwrap();
    let dialog = find_node_by_id(dom, "dialog");
    let shade = find_node_by_id(dom, "shade");
    let check = |view: &WebView| {
        let root = view.layout_root.as_ref().unwrap();
        let panel = find_layout_box_by_node(root, dialog).unwrap();
        assert_eq!((panel.x, panel.y), (150, 90));
        assert_eq!(find_layout_box_by_node(root, shade).unwrap().height, 600);
        assert_eq!(view.hit_test_node_viewport(350, 200, 0), Some(dialog));
    };
    check(&view);
    assert!(view.execute_js(&[String::from(
        "document.getElementById('wrap').style.height='1px'",
    )]));
    check(&view);
    // A structural change in a sibling can also rebuild all children.
    assert!(view.execute_js(&[String::from(
        "document.getElementById('article').innerHTML='<p>Title</p>';
             document.getElementById('wrap').style.height='2px'",
    )]));
    check(&view);
}

#[test]
fn wheel_scrolls_fixed_dialog_and_moves_hit_targets() {
    let mut view = WebView::new(500, 300);
    view.set_html_no_js(r#"<html><body>
            <div id="modal" style="position:fixed;top:0;left:0;width:400px;height:300px;overflow-y:auto">
              <div id="first" style="height:450px"></div>
              <div id="last" style="height:50px"></div>
            </div></body></html>"#);
    view.relayout();
    let dom = view.dom().unwrap();
    let first = find_node_by_id(dom, "first");
    let last = find_node_by_id(dom, "last");
    let modal = find_node_by_id(dom, "modal");
    assert_eq!(view.hit_test_node_viewport(40, 280, 0), Some(first));
    assert!(!view.scroll_overflow_at(470, 280, 60));
    assert!(view.scroll_overflow_at(40, 280, 600));
    assert_eq!(view.current_scroll_offsets_for_node(modal), (200, 0));
    assert_eq!(view.hit_test_node_viewport(40, 280, 0), Some(last));
    assert!(!view.scroll_overflow_at(40, 280, 60));
    assert!(view.scroll_overflow_at(40, 280, -600));
    assert_eq!(view.hit_test_node_viewport(40, 280, 0), Some(first));
}

#[test]
fn wheel_scrolls_retained_overflow_while_script_worker_owns_document() {
    let mut view = WebView::new_headless(500, 300);
    view.set_html_no_js(r#"<body>
            <div style="position:fixed;top:0;left:0;width:400px;height:300px;overflow:auto">
              <div id="first" style="height:450px"></div>
              <div id="last" style="height:50px"></div>
            </div></body>"#);
    let first = find_node_by_id(view.dom().unwrap(), "first");
    let last = find_node_by_id(view.dom().unwrap(), "last");
    let worker = view.take_js_execution_state().unwrap();
    assert_eq!(view.hit_test_node_viewport(40, 280, 0), Some(first));
    assert!(!view.scroll_overflow_at(470, 280, 60));
    assert!(view.scroll_overflow_at(40, 280, 600));
    assert_eq!(view.hit_test_node_viewport(40, 280, 0), Some(last));
    view.finish_js_execution_state(worker);
    assert_eq!(view.hit_test_node_viewport(40, 280, 0), Some(last));
    assert!(view.scroll_overflow_at(40, 280, -600));
    assert_eq!(view.hit_test_node_viewport(40, 280, 0), Some(first));
}

#[test]
fn pointer_events_none_hit_testing_passes_through_overlay() {
    let mut wv = WebView::new(800, 600);
    wv.set_url("https://example.test/");
    wv.set_html_no_js(
        r#"
            <html><body>
              <div id="under"></div>
              <div id="cover"><span id="cover-child"></span></div>
            </body></html>
            "#,
    );
    wv.add_stylesheet(
        r#"
            body { margin: 0; }
            #under, #cover {
              position: absolute;
              left: 0;
              top: 0;
              width: 120px;
              height: 120px;
            }
            #under { background: #0a0; }
            #cover { pointer-events: none; z-index: 10; background: rgba(0, 0, 0, .4); }
            #cover-child { display: block; width: 100%; height: 100%; }
            "#,
    );
    wv.relayout();

    let (under, cover_child) = {
        let dom = wv.dom().expect("dom");
        (
            find_node_by_id(dom, "under"),
            find_node_by_id(dom, "cover-child"),
        )
    };

    assert!(matches!(
        wv.resolved_style_ref(cover_child)
            .expect("cover child style")
            .pointer_events,
        style::PointerEventsVal::None
    ));
    assert_eq!(wv.hit_test_node_viewport(10, 10, 0), Some(under));
}
