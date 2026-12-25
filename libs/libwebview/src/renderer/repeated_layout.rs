//! Exercise the pure style, layout and tile stages with a constructed tree.
//! No WebView, script execution, GUI or network is involved.
use super::{DisplayList, ImageCache};
use crate::{
    css,
    dom::{Attr, Dom, NodeType, Tag},
    layout, style,
};
use std::time::Instant;

fn element(dom: &mut Dom, parent: Option<usize>, tag: Tag, classes: &str) -> usize {
    let mut attrs = Vec::new();
    if !classes.is_empty() {
        attrs.push(Attr {
            name: "class".into(),
            value: classes.into(),
        });
    }
    dom.add_node(NodeType::Element { tag, attrs }, parent)
}

fn fixture(
    rows: usize,
    repeated: usize,
    sibling: bool,
) -> (Dom, style::PreparedStylesheets, usize) {
    let mut dom = Dom::new();
    let html = element(&mut dom, None, Tag::Html, "");
    let body = element(&mut dom, Some(html), Tag::Body, "page");
    let list = element(&mut dom, Some(body), Tag::Ol, "cards");
    let mut first = 0;
    for i in 0..rows {
        let row = element(&mut dom, Some(list), Tag::Li, "row");
        if i == 0 {
            first = row;
        }
        let block = element(&mut dom, Some(row), Tag::Div, "panel");
        let text = element(&mut dom, Some(block), Tag::Span, "text");
        dom.add_node(
            NodeType::Text(format!("Document section {} of {}", i + 1, rows)),
            Some(text),
        );
    }
    let mut css = String::from(
        "body,ol,li {margin:0;padding:0}
        li {background-color:#223344} li.active {background-color:#ab234f}
        .panel {height:30px} .cards .text {font-size:14px;color:#eeffee}",
    );
    for i in 0..repeated {
        css.push_str(&format!(".page .cards .row .panel .text {{ color:rgb({},200,180); font-size:14px; padding-left:1px }}",i+20));
    }
    if sibling {
        css.push_str(".active ~ .row {color:red} li:nth-child(70) {background-color:#778899}");
    }
    let sheet = css::parse_stylesheet(&css);
    (
        dom,
        style::PreparedStylesheets::prepare(&[&sheet], 768, 256),
        first,
    )
}

fn sample(
    dom: &Dom,
    styles: &style::PreparedStylesheets,
    list: &mut DisplayList,
) -> ([u128; 4], i32, Vec<u32>) {
    let mut pixels = vec![0xffffffffu32; 768 * 256];
    let images = ImageCache::new();
    let t = Instant::now();
    let (resolved, mut pseudo) =
        style::resolve_styles_prepared(dom, styles, 768, 256, &mut Vec::new());
    let a = t.elapsed().as_micros();
    let t = Instant::now();
    let root = layout::layout(dom, &resolved, &mut pseudo, 768, 256, &images);
    let b = t.elapsed().as_micros();
    let t = Instant::now();
    list.rebuild(&root, None);
    let c = t.elapsed().as_micros();
    let t = Instant::now();
    list.rasterize_tile(&images, pixels.as_mut_ptr(), 768, 256, 0, 256);
    let d = t.elapsed().as_micros();
    ([a, b, c, d], root.height, pixels)
}

#[test]
#[ignore = "isolated release timing probe"]
fn stages() {
    for (count, rules, sibling) in [(640, 0, false), (640, 24, false), (400, 8, true)] {
        let (mut dom, styles, first) = fixture(count, rules, sibling);
        let mut times = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
        let mut digest = [0u64; 2];
        let mut list = DisplayList::new();
        for i in 0..15 {
            dom.set_attr(
                first,
                "class",
                if i % 2 == 0 { "row" } else { "row active" },
            );
            let (sample, h, pixels) = sample(&dom, &styles, &mut list);
            let d = pixels
                .iter()
                .fold(h as u64, |a, b| a.wrapping_mul(31).wrapping_add(*b as u64));
            if i >= 2 {
                assert_eq!(digest[i % 2], d);
                for (ts, t) in times.iter_mut().zip(sample) {
                    ts.push(t);
                }
            }
            digest[i % 2] = d;
        }
        let median = times.map(|mut t| {
            t.sort_unstable();
            t[6]
        });
        println!(
            "rows={count} rules={rules} sibling={sibling} median_us={median:?} digest={digest:x?}"
        );
    }
}

#[test]
fn scrolling_bands_reuse_storage_without_stale_draw_commands() {
    let (mut dom, styles, first) = fixture(160, 3, true);
    let mut list = DisplayList::new();
    let images = ImageCache::new();
    let pixels = |list: &DisplayList, start| {
        let mut tile = vec![0xffff_ffff; 768 * 256];
        list.rasterize_tile(&images, tile.as_mut_ptr(), 768, 256, start, start + 256);
        tile
    };
    let mut first_pixels = None;
    for class in ["row", "row active", "row"] {
        dom.set_attr(first, "class", class);
        let (resolved, mut pseudo) =
            style::resolve_styles_prepared(&dom, &styles, 768, 256, &mut Vec::new());
        let root = layout::layout(&dom, &resolved, &mut pseudo, 768, 256, &images);
        let mut full = DisplayList::new();
        full.rebuild(&root, None);
        for y in [0, 256, 4096, 1024, 0] {
            list.rebuild(&root, Some((y, y + 256)));
            assert_eq!(list.tile_cmds.len(), 1);
            let actual = pixels(&list, y);
            assert!(pixels(&full, y) == actual, "mismatch in band {y}");
            if y == 0 {
                let initial = first_pixels.get_or_insert_with(|| actual.clone());
                assert_eq!(actual == *initial, class == "row");
            }
        }
        list.rebuild(&root, None);
        assert!(pixels(&list, 1024) == pixels(&full, 1024));
    }
}

#[test]
fn sibling_positions_track_insertions_text_and_hidden_list_items() {
    let (mut dom, _, first) = fixture(25, 0, false);
    let list = dom.get(first).parent.unwrap();
    let second = dom.get(list).children[1];
    let last = *dom.get(list).children.last().unwrap();
    dom.set_attr(list, "start", "7");
    dom.set_attr(first, "class", "row active");
    let text = dom.add_node(NodeType::Text("  ".into()), None);
    dom.insert_before(list, text, second);
    let css = css::parse_stylesheet(
        "
        li {list-style-type:decimal}
        .active{display:none}
        li.active ~ li {color:#010203}
        .active + li {background-color:#112233}
        li:nth-child(2) {padding-left:12px}
        li:nth-last-child(1) {padding-right:17px}
        .cards:hover .panel {height:28px}
    ",
    );
    let prepared = style::PreparedStylesheets::prepare(&[&css], 768, 256);
    let mut state = style::SelectorState::default();
    state.hovered_node = Some(last);
    let (resolved, mut pseudo) = style::resolve_styles_prepared_with_state(
        &dom,
        &prepared,
        768,
        256,
        &mut Vec::new(),
        &state,
    );
    assert_eq!(resolved[second].padding_left, 12);
    assert_eq!(resolved[last].padding_right, 17);
    assert_eq!(resolved[last].color, 0xff010203);
    assert_eq!(resolved[second].background_color, 0xff112233);
    assert_eq!(resolved[dom.get(second).children[0]].height, Some(28));
    let root = layout::layout(&dom, &resolved, &mut pseudo, 768, 256, &ImageCache::new());
    let first_visible = &root.children[0].children[0];
    assert_eq!(first_visible.node_id, Some(second));
    assert_eq!(first_visible.list_marker, Some(layout::markers::Mark::Text("8. ".into())));

    dom.remove_child(list, first);
    dom.append_child(list, first);
    let (next, _) = style::resolve_styles_prepared(&dom, &prepared, 768, 256, &mut Vec::new());
    assert_eq!(next[second].padding_left, 0);
    assert_eq!(next[first].padding_right, 17);
    assert_ne!(next[last].color, 0xff010203);
    assert_ne!(next[second].background_color, 0xff112233);
    assert_ne!(next[dom.get(second).children[0]].height, Some(28));
}

#[test]
fn cascade_preserves_important_layer_order_and_local_variables() {
    let (dom, _, first) = fixture(20, 0, false);
    let sheet = css::parse_stylesheet(
        "
        @layer base { .row {color:#010203!important; background-color:#000}
            .row {--space: 9px} }
        @layer override { .row {color:#334455!important;background-color:#778899} }
        .row {padding-top:var(--space)}
    ",
    );
    let (styles, _) = style::resolve_styles(&dom, &[&sheet], 768, 256, &mut Vec::new());
    assert_eq!(styles[first].color, 0xff010203);
    assert_eq!(styles[first].background_color, 0xff778899);
    assert_eq!(styles[first].padding_top, 9);
}

#[test]
fn parent_first_and_child_first_inheritance_agree() {
    let mut dom = Dom::new();
    let body = element(&mut dom, None, Tag::Body, "");
    let late_child = element(&mut dom, Some(body), Tag::Span, "label");
    let later_parent = element(&mut dom, Some(body), Tag::Div, "panel");
    let sheet = css::parse_stylesheet(
        ".panel {color:#116699; font-family:Arial; line-height:31px}
         .label {font-size:20px} .exact {line-height:0}",
    );
    let ordered = element(&mut dom, Some(later_parent), Tag::Span, "label");
    let exact = element(&mut dom, Some(later_parent), Tag::Span, "label exact");
    let (a, _) = style::resolve_styles(&dom, &[&sheet], 768, 256, &mut Vec::new());
    dom.append_child(later_parent, late_child);
    let (b, _) = style::resolve_styles(&dom, &[&sheet], 768, 256, &mut Vec::new());
    for id in [ordered, late_child] {
        assert_eq!(b[id].color, 0xff116699);
        assert_eq!(b[id].font_family, a[ordered].font_family);
        assert_eq!(b[id].line_height, a[ordered].line_height);
    }
    assert_eq!(a[exact].line_height, 0);
    assert_eq!(b[exact].line_height, 0);
}

#[test]
fn native_controls_only_draw_editable_text_once() {
    let mut view = crate::WebView::new_headless(400, 180);
    view.set_html_no_js(r#"<body>
        <input type=search placeholder="Enter query" style="appearance:none;background:transparent">
        <input value="typed value">
    </body>"#);
    let mut list = DisplayList::new();
    for headless in [false, true] {
        list.headless = headless;
        list.rebuild(view.layout_root_ref().unwrap(), None);
        for expected in ["Enter query", "typed value"] {
            let count = list.cmds.iter().filter(|cmd| {
                matches!(&cmd.kind, super::DrawKind::Text { text, .. } if text == expected)
            }).count();
            assert_eq!(count, headless as usize);
        }
    }
}

/// A tile keeps its pixels only while everything it shows is the same.
#[test]
fn tile_signature_follows_commands_images_and_selection() {
    let (mut dom, styles, first) = fixture(40, 0, false);
    let mut images = ImageCache::new();
    let mut signatures = |dom: &Dom, clear, selection| {
        let (resolved, mut pseudo) = style::resolve_styles_prepared(dom, &styles, 768, 256, &mut Vec::new());
        let root = layout::layout(dom, &resolved, &mut pseudo, 768, 256, &images);
        let mut list = DisplayList::new();
        list.rebuild(&root, None);
        [0, 512].map(|top| list.tile_signature(&images, 768, top, top + 256, clear, selection))
    };
    let before = signatures(&dom, 0xffff_ffff, None);
    assert_eq!(before, signatures(&dom, 0xffff_ffff, None));
    assert_ne!(before, signatures(&dom, 0xff00_0000, None));
    let selection = super::display_list::TextSelection { ax: 0, ay: 0, fx: 50, fy: 20 };
    assert_ne!(before, signatures(&dom, 0xffff_ffff, Some(selection)));
    dom.set_attr(first, "class", "row active");
    let after = signatures(&dom, 0xffff_ffff, None);
    assert_ne!(before[0], after[0]);
    assert_eq!(before[1], after[1]);

    let mut list = DisplayList::new();
    let command = |src: &str| super::types::DrawKind::Image {
        src: src.into(), radii: [0; 4], intrinsic_scale: [1000; 2], object_fit: style::ObjectFit::Fill,
        object_position_x: 0, object_position_x_is_percent: false,
        object_position_y: 0, object_position_y_is_percent: false,
    };
    list.cmds.push(super::types::DrawCmd {
        x: 0, y: 0, w: 2, h: 2, src_x: 0, src_y: 0, src_w: 2, src_h: 2, kind: command("a"),
        clip: None, masks: Vec::new(), rounded_clips: Vec::new(), opacity: 255, colors: None, rotation: None,
    });
    let missing = list.tile_signature(&images, 2, 0, 2, 0, None);
    images.add("a".into(), vec![1; 4], 2, 2);
    let shown = list.tile_signature(&images, 2, 0, 2, 0, None);
    images.add("a".into(), vec![2; 4], 2, 2);
    let replaced = list.tile_signature(&images, 2, 0, 2, 0, None);
    assert!(missing != shown && shown != replaced);
    assert_eq!(replaced, list.tile_signature(&images, 2, 0, 2, 0, None));
}
