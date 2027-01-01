//! Geometry and pixels for fixed-width layouts, responsive images and text.
use crate::{layout::LayoutBox, WebView};
use std::time::Instant;

fn rect(view: &WebView, id: &str) -> (i32, i32, i32, i32) {
    let dom = view.dom().unwrap();
    let node = (0..dom.nodes.len())
        .find(|&n| dom.attr(n, "id") == Some(id))
        .unwrap();
    view.node_bounds(node).unwrap()
}

fn text_rect(b: &LayoutBox, text: &str) -> Option<(i32, i32, i32, i32)> {
    if b.text.as_deref() == Some(text) {
        return Some((b.x, b.y, b.width, b.height));
    }
    let (x, y, w, h) = b.children.iter().find_map(|c| text_rect(c, text))?;
    Some((b.x + x, b.y + y, w, h))
}

#[test]
fn forced_breaks_preserve_empty_lines_without_inflating_collapsed_boxes() {
    let mut view = WebView::new_headless(300, 180);
    view.set_html_no_js(r#"<style>body,p{margin:0;font:14px/17px Arial}
        #collapsed{height:0;overflow:hidden}
        #zero{line-height:0}
    </style><p id=blank><br></p><p id=pair>one<br><br>three</p>
        <p id=zero><br></p><p id=collapsed><br></p><p id=end>done</p>"#);
    assert_eq!(rect(&view, "blank").3, 17);
    assert_eq!(rect(&view, "pair").3, 51);
    assert_eq!(rect(&view, "zero").3, 0);
    assert_eq!(rect(&view, "collapsed").3, 0);
    assert_eq!(rect(&view, "end").1, 68);
}

#[test]
fn a_space_before_a_break_hangs_over_the_end_of_a_full_line() {
    let mut view = WebView::new_headless(300, 180);
    view.set_html_no_js(r#"<style>body{margin:0;font:14px/20px Arial}
        div{width:102px} i{display:inline-block;width:50px;height:20px;vertical-align:top}
    </style><div id=a><i></i><i></i> <br><i></i></div>
        <div id=b><i></i><i></i> <i id=next></i></div>
        <div id=c><i></i><i></i> <span><br></span><br><i></i></div>"#);
    assert_eq!(rect(&view, "a").3, 40);
    assert_eq!(rect(&view, "b").3, 40);
    assert_eq!(rect(&view, "next").0, 0);
    // The second break makes an empty line.
    assert_eq!(rect(&view, "c").3, 60);
}

#[test]
fn stylesheet_arrival_survives_pending_script_mutations() {
    use crate::js::DomMutation;
    for kind in 0..3 {
        let mut view = WebView::new_headless(300, 180);
        view.set_html_no_js("<div id=target>Settings</div>");
        let dom = view.dom().unwrap();
        let node = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some("target")).unwrap();
        view.add_stylesheet("#target{width:128px;background-image:url(icon.png)}");
        view.js_runtime.mutations.push(match kind {
            0 => DomMutation::SetScrollTop { node_id: node as i64, value: 0, smooth: None },
            1 => DomMutation::SetCookie { value: "test=1".into() },
            _ => DomMutation::SetStyleProperty {
                node_id: node as i64, property: "height".into(), value: "40px".into(),
            },
        });
        view.relayout();
        assert_eq!(rect(&view, "target").2, 128, "mutation case {kind}");
        assert!(matches!(&view.resolved_style_ref(node).unwrap().backdrop.background_image,
            crate::style::BackgroundImageVal::Url(url) if url == "icon.png"));
    }
}

#[test]
fn absolute_inline_label_starts_after_icon_and_own_margin() {
    let mut view = WebView::new_headless(300, 180);
    view.set_html_no_js(r#"<style>body{margin:0}
      main{position:relative;padding-left:8px}
      span{display:inline-block;height:17px}
      #icon{width:20px}
      #label{position:absolute;margin-left:12px}
      #end{position:absolute;right:2px;width:10px}
    </style><main><span id=icon></span><span id=label>Settings</span><span id=end></span></main>"#);
    assert_eq!(rect(&view, "icon").0, 8);
    assert_eq!(rect(&view, "label").0, 40);
    assert_eq!(rect(&view, "end").0, 288);
}

#[test]
fn explicit_table_width_bounds_auto_columns_with_percentage_controls() {
    let mut view = WebView::new_headless(1280, 720);
    view.set_html_no_js(r#"<style>
        table { width: 350px; border-collapse: collapse }
        input { width: calc(100% - 2rem); min-width: 5rem }
    </style><table id="table"><tr>
        <td>A label with several words</td><td>A longer description to wrap in the middle column</td>
        <td id="end"><input></td></tr></table>
        <table id="short"><tr><td>A</td><td id="last">B</td></tr></table>"#);
    for (table, cell) in [("table", "end"), ("short", "last")] {
        let (x, _, width, _) = rect(&view, table);
        let (cell_x, _, cell_width, _) = rect(&view, cell);
        assert!((x + width - cell_x - cell_width).abs() <= 2, "{table} width {width}, last cell {cell_x} + {cell_width}");
    }
}

#[test]
fn padded_panel_centers_inline_blocks_and_flex_rows() {
    let mut view = WebView::new_headless(1000, 500);
    view.set_html_no_js(
        r#"<style>
        body { margin: 0 }
        article { position:absolute; width: 800px; height:310px; top:10px; left: 79px;
            padding:15px; border:6px solid black; text-align:center }
        section { display:flex; justify-content:center }
        a { display:block; width:60px; height:40px }
        </style><body><article id="p"><div id="d">TITLE</div>
        <section id="s"><a id="button"></a></section>BODY</article></body>"#,
    );
    assert_eq!(rect(&view, "p"), (79, 10, 842, 352));
    for id in ["d", "s", "button"] {
        let (x, _, w, _) = rect(&view, id);
        assert_eq!(x + w / 2, 500, "center of {id}, x={x}, w={w}");
    }
    for text in ["TITLE", "BODY"] {
        let (x, _, w, _) = text_rect(view.layout_root_ref().unwrap(), text).unwrap();
        assert_eq!(x + w / 2, 500, "center of {text}");
    }
}

#[test]
fn single_source_density_corrects_intrinsic_dimensions() {
    let mut view = WebView::new_headless(800, 600);
    view.set_html_no_js(
        r#"<style>body{margin:0}</style><body>
        <img id="icon" srcset="icon.png 2x">
        <img id="wide" width="48" srcset="icon.png 2x">
        <img id="retina" srcset="icon.png 1.5x"></body>"#,
    );
    view.add_image("icon.png", vec![0xffff0000; 72 * 36], 72, 36);
    view.relayout();
    for (name, width) in [("icon", 36), ("wide", 48), ("retina", 48)] {
        let (_, _, w, h) = rect(&view, name);
        assert_eq!((w, h), (width, width / 2), "{name}");
    }
}

#[test]
fn border_only_rule_inserts_no_default_center_line() {
    let mut view = WebView::new_headless(150, 80);
    view.set_html_no_js(r#"<style>body{margin:0}hr{border:2px solid red; width:70px; margin:0 auto}</style><body><hr id="rule"></body>"#);
    assert_eq!(rect(&view, "rule"), (38, 0, 74, 4));
    let mut pixels = vec![0; 150 * 80];
    view.snapshot_viewport_pixels(&mut pixels, 150, 80, 0);
    for y in 0..4 {
        assert_eq!(pixels[y * 150 + 75], 0xffff0000);
    }
}

#[test]
#[ignore = "host timing probe"]
fn deep_block_relayout() {
    let mut page = String::from("<style>body{margin:0}div{padding-left:1px}</style><body>");
    for _ in 0..32 {
        page.push_str(&"<div>".repeat(48));
        page.push_str("title");
        page.push_str(&"</div>".repeat(48));
    }
    let mut view = WebView::new_headless(800, 1400);
    view.set_html_no_js(&page);
    let mut samples = Vec::new();
    view.relayout();
    for _ in 0..21 {
        let start = Instant::now();
        view.relayout();
        samples.push(start.elapsed().as_micros());
    }
    samples.sort_unstable();
    println!(
        "deep layout median {} us, p95 {} us",
        samples[10], samples[19]
    );
}

#[test]
#[ignore = "host timing probe"]
fn nested_inline_relayout() {
    let page = format!(
        "<style>body{{margin:0}}span{{display:inline-block}}</style><body>{}</body>",
        "<div>start <span>label <span>key</span></span></div>".repeat(240)
    );
    let mut view = WebView::new_headless(800, 1400);
    view.set_html_no_js(&page);
    let mut samples = Vec::new();
    view.relayout();
    for _ in 0..21 {
        let start = Instant::now();
        view.relayout();
        samples.push(start.elapsed().as_micros());
    }
    samples.sort_unstable();
    println!(
        "nested inline median {} us, p95 {} us",
        samples[10], samples[19]
    );
}

#[test]
fn explicit_line_advance_is_independent_of_glyph_height() {
    let mut view = WebView::new_headless(400, 200);
    view.set_html_no_js("<style>body{margin:0}div{font-size:30px;line-height:20px}</style><body><div id='d'>Hello<br>World</div><div id='next'>next</div></body>");
    let hello = text_rect(view.layout_root_ref().unwrap(), "Hello").unwrap();
    let world = text_rect(view.layout_root_ref().unwrap(), "World").unwrap();
    assert_eq!(hello.1, -5);
    assert_eq!(world.1 - hello.1, 20);
    assert_eq!(rect(&view, "d").3, 40);
    assert_eq!(rect(&view, "next").1, 40);
}

#[test]
fn image_arrival_invalidates_visible_tiles_before_pending_relayout() {
    for worker_active in [false, true] {
        let mut view = WebView::new_headless(160, 90);
        view.set_html_no_js(
            r#"<style>body{margin:0}img{width:80px;height:60px}</style>
            <body><img src="photo"><img src="photo" width="80" height="60"></body>"#,
        );
        let mut pixels = vec![0; 160 * 90];
        view.render_viewport_at(0);
        view.snapshot_viewport_pixels(&mut pixels, 160, 90, 0);
        let color = 0xff1155cc;
        assert_ne!(pixels[20 * 160 + 20], color);

        let worker = worker_active.then(|| view.take_js_execution_state().unwrap());
        let layout = view.add_image_and_get_layout_effect("photo", vec![color; 16], 4, 4);
        assert_eq!(layout, !worker_active);
        view.render_scroll_frame_at(0);
        view.snapshot_viewport_pixels(&mut pixels, 160, 90, 0);
        for x in [20, 100] {
            assert_eq!(pixels[20 * 160 + x], color, "x={x}, worker={worker_active}");
        }
        if let Some(worker) = worker {
            assert!(view.finish_js_execution_state(worker));
        }
    }
}

#[test]
fn image_grid_spanning_two_rows_does_not_leave_holes() {
    for gap in ["gap", "grid-gap"] {
        let mut view = WebView::new_headless(620, 480);
        view.set_html_no_js(&format!(
            r#"<style>body{{margin:0}}main{{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));
            grid-template-areas:"lead lead second" "lead lead third";{gap}:10px}}
            #lead{{grid-area:lead}}#second{{grid-area:second}}#third{{grid-area:third}}
            img{{display:block;width:100%;height:auto}}</style><body><main id="grid">
            <article id="lead"><img src="a" width="1000" height="1000"></article>
            <article id="second"><img src="b" width="600" height="600"></article>
            <article id="third"><img src="c" width="600" height="600"></article></main></body>"#
        ));
        assert_eq!(rect(&view, "lead"), (0, 0, 410, 410));
        assert_eq!(rect(&view, "third"), (420, 210, 200, 200));
        assert_eq!(rect(&view, "grid"), (0, 0, 620, 410));
    }
}

#[test]
fn spanning_item_contributes_only_uncovered_height_to_auto_rows() {
    let mut view = WebView::new_headless(400, 400);
    view.set_html_no_js(
        r#"<style>body{margin:0}main{display:grid;grid-template-columns:100px 100px;
        grid-template-rows:40px auto auto;gap:12px 0}
        #lead{grid-row:1/4;grid-column:1;height:225px}
        #side{grid-row:2;grid-column:2;height:20px}</style>
        <body><main id="grid"><div id="lead"></div><div id="side"></div></main></body>"#,
    );
    assert_eq!(rect(&view, "side").1, 52);
    assert_eq!(rect(&view, "grid").3, 225);
}

#[test]
fn inset_clips_background_descendants_and_hits_without_leaking_into_siblings() {
    let mut view = WebView::new_headless(180, 110);
    view.set_html_no_js(
        r#"<style>body{margin:0}main{width:160px;height:80px;background-color:#0055cc;
            clip-path:inset(25% 8px 10px 12.5%)}article{width:70px;height:80px;background-color:#00aa44}
            #hide{height:1px;background:red;overflow:hidden;clip-path:inset(50%)}
            #hide div{height:90px;background:red}#next{height:20px;background:#ff9900}
        </style><body><main><article id="child"></article></main>
        <div id="hide"><div></div></div><div id="next"></div></body>"#,
    );
    let mut pixels = vec![0; 180 * 110];
    view.snapshot_viewport_pixels(&mut pixels, 180, 110, 0);
    for &(x, y, color) in &[
        (19, 20, 0xffffffff),
        (20, 20, 0xff00aa44),
        (100, 19, 0xffffffff),
        (151, 69, 0xff0055cc),
        (152, 69, 0xffffffff),
        (100, 70, 0xffffffff),
        (80, 80, 0xffffffff),
        (80, 81, 0xffff9900),
    ] {
        assert_eq!(pixels[y * 180 + x], color, "pixel ({x},{y})");
    }
    let inside = view.hit_test_node_viewport(20, 20, 0).unwrap();
    assert_eq!(view.dom().unwrap().attr(inside, "id"), Some("child"));
    assert_ne!(view.hit_test_node_viewport(19, 20, 0), Some(inside));
}

#[test]
fn inset_edges_take_sums_and_variables() {
    let mut view = WebView::new_headless(120, 60);
    view.set_html_no_js(
        r#"<style>body{margin:0;--gap:.5rem}div{width:100px;height:50px;background:#0055cc;--out:calc(var(--gap) * -1);
            clip-path:inset(calc((1rem / 2) + 2px) calc(10% + 5px) calc( var(--gap) + 2px ) var(--out))}</style><div></div>"#,
    );
    let mut pixels = vec![0; 120 * 60];
    view.snapshot_viewport_pixels(&mut pixels, 120, 60, 0);
    let blue = |x: usize, y: usize| pixels[y * 120 + x] == 0xff0055cc;
    assert_eq!([(0, 9), (0, 10), (84, 10), (85, 10), (0, 39), (0, 40)].map(|(x, y)| blue(x, y)), [false, true, true, false, true, false]);
}

/// Repeat a captured document without network or script timing noise. The
/// environment variable lists the HTML file followed by CSS in source order.
#[test]
#[ignore = "host timing probe with local document capture"]
fn captured_document_relayout() {
    let Some(files) = std::env::var_os("SURF_LAYOUT_FIXTURE") else {
        return;
    };
    let mut files = std::env::split_paths(&files);
    let html = std::fs::read_to_string(files.next().unwrap()).unwrap();
    let sheets: Vec<_> = files.map(|p| std::fs::read_to_string(p).unwrap()).collect();
    let mut times = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    let mut reference = None;
    for _ in 0..9 {
        let mut view = WebView::new_headless(1088, 670);
        let start = Instant::now();
        view.set_html_dom_only(&html);
        times[0].push(start.elapsed().as_micros());
        let start = Instant::now();
        for sheet in &sheets {
            view.add_stylesheet(sheet);
        }
        times[1].push(start.elapsed().as_micros());
        let start = Instant::now();
        view.relayout();
        times[2].push(start.elapsed().as_micros());
        while view.deferred_full_layout_pending {
            view.upgrade_deferred_layout();
        }
        let start = Instant::now();
        view.relayout();
        times[3].push(start.elapsed().as_micros());
        let mut pixels = vec![0; 1088 * 670];
        view.snapshot_viewport_pixels(&mut pixels, 1088, 670, 0);
        let digest = pixels.iter().fold(0u64, |acc, &pixel| {
            acc.wrapping_mul(31).wrapping_add(pixel as u64)
        });
        let stamp = (
            view.dom().unwrap().nodes.len(),
            view.total_height_val,
            digest,
        );
        assert_eq!(*reference.get_or_insert(stamp), stamp);
    }
    let medians = times.map(|mut samples| {
        samples.sort_unstable();
        samples[4]
    });
    println!(
        "nodes/height/checksum {:?}, median µs [HTML, CSS, first layout, cached layout] {:?}",
        reference.unwrap(),
        medians
    );
}

#[test]
fn compact_document_cached_reflow_keeps_the_unstyled_tail_pending() {
    let mut view = WebView::new_headless(400, 300);
    view.set_html_no_js(&format!(
        "<style>body{{margin:0}}div{{height:1px}}</style><body>{}<div id='last'></div></body>",
        "<div></div>".repeat(2499)
    ));
    assert!(view.deferred_full_layout_pending);
    view.relayout();
    assert!(view.deferred_full_layout_pending);
    view.upgrade_deferred_layout();
    assert!(!view.deferred_full_layout_pending);
    assert_eq!(rect(&view, "last"), (0, 2499, 400, 1));
}

#[test]
fn fixed_banner_at_the_end_of_a_long_document_needs_no_scrolling() {
    let mut view = WebView::new_headless(400, 300);
    view.set_html_no_js(&format!(
        "<style>body{{margin:0}}p{{height:10px;margin:0}}#outer{{position:fixed;width:100%;height:100%}}
        #outer div{{position:fixed;top:15px;left:8px;width:210px;height:110px}}</style><body>{}<main><section id=outer><div id=panel></div></section></main></body>",
        "<p></p>".repeat(2400)
    ));
    assert!(view.has_deferred_layout());
    assert!(view.complete_deferred_layout());
    assert!(!view.has_deferred_layout() && !view.complete_deferred_layout());
    assert_eq!(view.total_height(), 24000);
    assert_eq!(rect(&view, "panel"), (8, 15, 210, 110));
    let panel = view.hit_test_node_viewport(20, 20, 0).unwrap();
    assert_eq!(view.dom().unwrap().attr(panel, "id"), Some("panel"));
}

#[test]
fn height_only_progressive_reflow_reuses_a_complete_cascade() {
    let mut view = WebView::new_headless(400, 300);
    view.set_html_no_js(&format!(
        "<style>body{{margin:0}}div{{height:10px}}</style><body>{}</body>",
        "<div></div>".repeat(1950)
    ));
    let styles = view.resolved_styles_cache.clone();
    assert!(view.deferred_full_layout_pending);
    view.upgrade_deferred_layout();
    assert!(std::sync::Arc::ptr_eq(&styles, &view.resolved_styles_cache));
    assert!(view.total_height() >= 8192);
}

#[test]
fn selector_indexes_preserve_mixed_lists_and_pseudo_content() {
    let mut view = WebView::new_headless(400, 300);
    view.set_html_no_js(
        r#"<style>body{margin:0}
        div.card, [data-tag="ok"] {width:180px}
        article, .card::before {display:block; content:"a"; height:25px}
        [data-tag]::after, #other {display:block; content:"b"; height:15px}
        </style><body><div class="card" id="one" data-tag="ok"></div>
        <section id="two" data-tag="ok"></section></body>"#,
    );
    for (name, before) in [("one", Some("a")), ("two", None)] {
        let dom = view.dom().unwrap();
        let id = (0..dom.nodes.len())
            .find(|&n| dom.attr(n, "id") == Some(name))
            .unwrap();
        assert_eq!(rect(&view, name).2, 180);
        let pseudo = &view.resolved_pseudo_styles;
        assert_eq!(
            pseudo.before[id]
                .as_ref()
                .and_then(|s| s.generated.content.as_deref()),
            before
        );
        assert_eq!(
            pseudo.after[id].as_ref().and_then(|s| s.generated.content.as_deref()),
            Some("b")
        );
    }
}

#[test]
fn attribute_restyle_keeps_rules_and_invalidates_changed_inline_declarations() {
    let mut view = WebView::new_headless(400, 300);
    view.set_html_no_js(
        r#"<style id="rules">.wide {width:180px}</style>
        <body><div style="width:60px" id="one"></div></body>"#,
    );
    assert_eq!(rect(&view, "one").2, 60);
    view.execute_js(&[String::from(
        r#"
        const node = document.getElementById('one');
        node.className = 'wide';
        node.setAttribute('style','width:110px');
    "#,
    )]);
    assert_eq!(rect(&view, "one").2, 110);
    view.execute_js(&["node.removeAttribute('style');".into()]);
    assert_eq!(rect(&view, "one").2, 180);
    view.execute_js(&[
        "document.getElementById('rules').textContent = '.wide{width:230px}';".into(),
    ]);
    assert_eq!(rect(&view, "one").2, 230);
}

#[test]
fn selector_lists_use_the_strongest_matching_branch_for_each_target() {
    let mut view = WebView::new_headless(400, 300);
    view.set_html_no_js(
        r#"<style>
        .card, #a, #b {width:180px}
        div.card {width:70px}
        div::before, div::after {display:block}
        .card::before, #a::before, #b::after {content:"selected"}
        div.card::before {content:"normal"}
        </style><body><div class="card card" id="a"></div>
        <div class="card" id="b"></div></body>"#,
    );
    for (name, before, after) in [("a", "selected", None), ("b", "normal", Some("selected"))] {
        let dom = view.dom().unwrap();
        let id = (0..dom.nodes.len())
            .find(|&n| dom.attr(n, "id") == Some(name)).unwrap();
        assert_eq!(rect(&view, name).2, 180);
        let pseudo = &view.resolved_pseudo_styles;
        assert_eq!(pseudo.before[id].as_ref().and_then(|s| s.generated.content.as_deref()), Some(before));
        assert_eq!(pseudo.after[id].as_ref().and_then(|s| s.generated.content.as_deref()), after);
    }
}

#[test]
fn attributes_inside_functional_selectors_keep_their_conditions() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_no_js(r#"<style>
        body { margin: 0 }
        div { height: 24px }
        :where([data-theme=dark]) { background-color: #123456 }
        div:is([data-open], .selected) { width: 120px }
        div:has(span[data-kind=hot]) { height: 64px }
        </style><body>
        <div id="a"><span data-kind="cold">one</span></div>
        <div id="b" data-theme="dark" data-open><span data-kind="hot">two</span></div>
        <div id="c" class="selected"></div>
        </body>"#);
    assert_eq!(rect(&view, "a"), (0, 0, 640, 24));
    assert_eq!(rect(&view, "b"), (0, 24, 120, 64));
    assert_eq!(rect(&view, "c"), (0, 88, 120, 24));
    let mut pixels = vec![0; 640 * 480];
    view.snapshot_viewport_pixels(&mut pixels, 640, 480, 0);
    assert_eq!(pixels[639], 0xffffffff);
    assert_eq!(pixels[640 * 70 + 90], 0xff123456);
}

#[test]
fn style_media_lists_track_resizes_and_dom_mutations() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_dom_only(
        r#"<style>body{margin:0}div{height:20px}</style>
           <style media="print, screen and (orientation: portrait)">div{height:45px}</style>
           <style id="conditional" media="only screen and (min-width:800px)">div{height:60px}</style>
           <style media="only print">div{height:100px}</style>
           <body><div id="panel"></div></body>"#,
    );
    view.relayout();
    assert_eq!(rect(&view, "panel").3, 20);
    view.resize(480, 640);
    assert_eq!(rect(&view, "panel").3, 45);
    view.resize(800, 640);
    assert_eq!(rect(&view, "panel").3, 60);
    view.execute_js(&["document.getElementById('conditional').setAttribute('media','print')".into()]);
    assert_eq!(rect(&view, "panel").3, 20);
}

#[test]
fn grouped_css_tokens_preserve_boundaries_and_raw_values() {
    let mut view = WebView::new_headless(400, 200);
    view.set_html_no_js(
        r#"<style>/* marker */body{margin:0}#card{--size:33px !important;--size:12px;
           width:var(--size);background-image:url("https://example.invalid/a;b");}
           @media screen and (min-width:300px){#card{height:27px}}
           #card::after{content:"→;{}"}</style>
           <body><div id="card"></div></body>"#,
    );
    assert_eq!(rect(&view, "card"), (0, 0, 33, 27));
}

#[test]
fn rem_uses_the_cascaded_root_size_including_generated_content() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_no_js(
        r#"<style>html { font-size:62.5% } body { margin:0; font-size:1.4rem }
        article { width:15.6rem; padding-left:2rem }
        article::before { content:""; display:block; height:2rem }
        </style><body><article id="link"><div id="child" style="height:1rem"></div></article></body>"#,
    );
    assert_eq!(rect(&view, "link"), (0, 0, 176, 30));
    assert_eq!(rect(&view, "child"), (20, 20, 156, 10));
    let body = view.dom().unwrap().find_body().unwrap();
    assert_eq!(view.resolved_style_ref(body).unwrap().font_size.px(), 14);
}

#[test]
fn inherited_line_height_keeps_lengths_and_scales_unitless_numbers() {
    for count in [0, 2200] {
        let mut view = WebView::new_headless(640, 480);
        view.set_html_no_js(&format!(
            r#"<style>body{{margin:0}}section{{font-size:20px}}div{{font-size:12px}}</style>
            <body><section style="line-height:39px"><div id="px">label</div></section>
            <section style="line-height:1.5"><div id="ratio">label</div></section>
            <section style="line-height:150%"><div id="percent">label</div></section>
            <section style="line-height:0"><div id="zero">label</div></section>{}</body>"#,
            "<div></div>".repeat(count)
        ));
        assert_eq!(rect(&view, "px").3, 39);
        assert_eq!(rect(&view, "ratio").3, 18);
        assert_eq!(rect(&view, "percent").3, 30);
        assert_eq!(rect(&view, "zero").3, 0);
    }
}

#[test]
fn shrink_to_fit_accounts_for_collapsed_spaces_between_inline_siblings() {
    let mut view = WebView::new_headless(480, 200);
    view.set_html_no_js(
        r#"<style>body{margin:0}small{display:inline-block;font-size:16px;line-height:20px}</style>
        <body><small id="a">1234 <span>5678</span></small>
        <small id="b"><span>1234</span>  <span>5678</span></small>
        <small id="c">1234 <span> 5678</span></small></body>"#,
    );
    for id in ["a", "b", "c"] {
        let (_, _, w, h) = rect(&view, id);
        assert_eq!((w, h), (72, 20), "{id}");
    }
}

#[test]
fn fixed_and_absolute_sizes_are_clamped_before_centering() {
    let mut view = WebView::new_headless(1000, 600);
    view.set_html_no_js(
        r#"<style>body{margin:0}#bar{position:fixed;left:0;right:0;top:20%;margin:auto;
           width:90%;max-width:640px;height:100%;max-height:52px}
           #panel{position:absolute;left:0;right:0;margin:auto;top:0;padding:5px;
           width:calc(80% - 20px);height:calc(50% - 10px)}</style>
           <body><div id="bar"></div><div id="panel"></div></body>"#,
    );
    assert_eq!(rect(&view, "bar"), (180, 120, 640, 52));
    assert_eq!(rect(&view, "panel"), (105, 0, 790, 300));
}

#[test]
fn generated_text_stands_in_a_line_of_its_own_height() {
    for (css, wanted) in [
        ("line-height:50px", 50),
        ("font-size:40px;line-height:44px", 44),
        ("font-size:40px;line-height:0", 20),
        ("display:block;font-size:10px", 40),
        ("display:inline-block;font-size:30px;line-height:1", 30),
    ] {
        let mut view = WebView::new_headless(300, 200);
        view.set_html_no_js(&alloc::format!("<!doctype html><style>div{{font:16px/20px sans-serif}}div::before{{content:'x';{css}}}</style><div id=a>t</div>"));
        assert_eq!(rect(&view, "a").3, wanted, "{css}");
    }
}

#[test]
fn positioned_generated_content_paints_once_without_advancing_flow() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_no_js(
        r#"<style>body{margin:0}body::after{content:"badge";position:absolute;left:4px;top:3px;line-height:30px}
        section{position:relative;margin-left:10px;height:40px}
        section::before{content:"tag";position:absolute;right:5px;top:8px;width:50px;line-height:20px}
        section::after{content:"hidden";display:none}</style><body>
        <div></div>
        <section id="strip">label</section>
        <main id="next"></main>
        </body>"#,
    );
    assert_eq!(rect(&view, "strip"), (10, 0, 630, 40));
    assert_eq!(rect(&view, "next").1, 40);
    let root = view.layout_root_ref().unwrap();
    // The text stands in the middle of its line.
    let (x, y, _, height) = text_rect(root, "badge").unwrap();
    assert_eq!((x, y), (4, 3 + (30 - height) / 2));
    let (x, y, _, height) = text_rect(root, "tag").unwrap();
    assert_eq!((x, y), (585, 8 + (20 - height) / 2));
    assert!(text_rect(root, "hidden").is_none());
    assert_eq!(root.children.iter().filter(|b| b.is_out_of_flow).count(), 1);
}

#[test]
fn nonbreaking_spaces_survive_line_breaking_and_intrinsic_measurement() {
    let mut view = WebView::new_headless(480, 200);
    view.set_html_no_js(
        "<style>body{margin:0}div{width:32px;line-height:20px}</style>
         <body><div id='a'>12&nbsp;345</div><div id='b'>12\u{202f}345</div></body>",
    );
    for id in ["a", "b"] {
        assert_eq!(rect(&view, id).3, 20, "{id}");
    }
    let root = view.layout_root_ref().unwrap();
    assert!(text_rect(root, "12\u{a0}345").is_some());
    assert!(text_rect(root, "12\u{202f}345").is_some());
}

#[test]
fn grid_column_flow_fills_the_explicit_rows_and_keeps_overflowing_tracks() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_no_js(
        r#"<style>body{margin:0}section{display:grid;grid-auto-flow:column;width:100px;
        overflow-x:scroll;grid-auto-columns:150px;gap:10px;grid-template-rows:20px 20px}</style>
        <body><section><div id="a"></div><div id="b"></div>
        <div id="c"></div><div id="d"></div></section></body>"#,
    );
    assert_eq!(rect(&view, "a"), (0, 0, 150, 20));
    assert_eq!(rect(&view, "b"), (0, 30, 150, 20));
    assert_eq!(rect(&view, "c"), (160, 0, 150, 20));
    assert_eq!(rect(&view, "d"), (160, 30, 150, 20));
}

#[test]
fn negative_top_margin_collapses_through_empty_fixed_header_wrapper() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_no_js(
        r#"<style>body{margin:77px 0 0}
        header{position:fixed;top:0;left:0;width:100%;height:77px}
        section{margin-top:-77px;height:120px}footer{height:20px}</style>
        <body id="body"><div><header id="bar"></header></div><main id="main">
        <section id="hero"></section><footer id="footer"></footer></main></body>"#,
    );
    assert_eq!(rect(&view, "body"), (0, 0, 640, 140));
    assert_eq!(rect(&view, "bar"), (0, 0, 640, 77));
    assert_eq!(rect(&view, "main"), (0, 0, 640, 140));
    assert_eq!(rect(&view, "hero"), (0, 0, 640, 120));
    assert_eq!(rect(&view, "footer"), (0, 120, 640, 20));
}

#[test]
fn thin_padding_keeps_margins_inside() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_no_js(
        r#"<style>body{margin:0}div>div{margin:24px 0;height:20px}</style>
        <div id="thin" style="padding:0.05px 0"><div id="inner"></div></div>
        <div id="share" style="padding:0%"><div></div></div>
        <div id="none" style="padding:0"><div></div></div>"#,
    );
    assert_eq!(rect(&view, "thin"), (0, 0, 640, 68));
    assert_eq!(rect(&view, "inner"), (0, 24, 640, 20));
    assert_eq!(rect(&view, "share"), (0, 92, 640, 20));
    assert_eq!(rect(&view, "none"), (0, 136, 640, 20));
}

#[test]
fn clipping_leaves_the_baseline_of_inline_flex_alone() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_no_js(
        r#"<style>body{margin:0}span{overflow:hidden;align-items:center;height:32px}i{display:block;width:20px;height:20px}</style>
        <div id="flex"><span style="display:inline-flex"><i></i></span></div>
        <div id="block"><span style="display:inline-block"><i></i></span></div>"#,
    );
    assert_eq!(rect(&view, "flex").3, 32);
    assert!(rect(&view, "block").3 > 32);
}

#[test]
fn adjoining_margins_keep_both_extremes_and_ignore_relative_offsets() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_no_js(
        r#"<style>body{margin:20px 10px 0}main{margin-top:15px}
        section{position:relative;top:3px;margin-top:-8px;margin-bottom:12px;height:40px}
        article{height:30px;margin-top:-6px;margin-bottom:-10px}
        footer{margin-top:-4px;height:20px}</style>
        <body><main id="main"><section id="first"></section>
        <article id="second"></article><footer id="last"></footer></main></body>"#,
    );
    assert_eq!(rect(&view, "main"), (10, 12, 620, 86));
    assert_eq!(rect(&view, "first"), (10, 15, 620, 40));
    assert_eq!(rect(&view, "second"), (10, 58, 620, 30));
    assert_eq!(rect(&view, "last"), (10, 78, 620, 20));
}

#[test]
fn body_padding_and_auto_margins_preserve_the_initial_containing_block() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_no_js(
        r#"<style>body{max-width:320px;margin:12px auto;padding:10px}
        section{height:30px;margin-top:8px;background:#ff0000}
        article{position:absolute;left:2px;top:4px;width:7px;height:7px;background:#00ff00}</style>
        <body id="body"><section id="child"></section><article id="overlay"></article></body>"#,
    );
    assert_eq!(rect(&view, "body"), (150, 12, 340, 58));
    assert_eq!(rect(&view, "child"), (160, 30, 320, 30));
    assert_eq!(rect(&view, "overlay"), (2, 4, 7, 7));
    let mut pixels = vec![0; 640 * 480];
    view.snapshot_viewport_pixels(&mut pixels, 640, 480, 0);
    assert_eq!(pixels[30 * 640 + 160], 0xffff0000);
    assert_eq!(pixels[4 * 640 + 2], 0xff00ff00);
}

#[test]
fn default_body_margin_and_flow_root_bound_child_margins() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_no_js(
        r#"<style>main{display:flow-root}article{height:12px;margin-top:24px}</style>
        <body><main id="main"><article id="child"></article></main></body>"#,
    );
    assert_eq!(rect(&view, "main"), (8, 8, 624, 36));
    assert_eq!(rect(&view, "child"), (8, 32, 624, 12));
}

#[test]
fn elliptical_gradient_keeps_its_center_and_hint_across_clipped_tiles() {
    let mut view = WebView::new_headless(200, 400);
    view.set_html_no_js(
        r#"<style>body{margin:0}main{overflow:hidden;height:390px}
        div{height:512px;background:radial-gradient(ellipse 50% 100% at 50% 100%,#fff,25%,#000)}
        </style><body><main><div></div></main></body>"#,
    );
    let mut pixels = vec![0; 200 * 400];
    view.snapshot_viewport_pixels(&mut pixels, 200, 400, 0);
    // The midpoint is 128 px above the bottom of the full 512 px box.
    assert_eq!(pixels[384 * 200 + 100], 0xff7f7f7f);
    assert_eq!(pixels[384 * 200], 0xff000000);
    assert_eq!(pixels[100], 0xff000000);
    assert_eq!(pixels[396 * 200 + 100], 0xffffffff);
}

#[test]
fn viewport_math_in_custom_properties_tracks_resize_independently_of_parent_size() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_no_js(
        r#"<style>body{margin:0}main{width:200px;--card:calc((100vw - 40px) / 3)}
        #row{min-height:calc(var(--card) * 4 / 3);width:calc(50% + 10vw)}
        #box{height:clamp(20px,10vh,60px);width:calc(10vmin + 10vmax)}</style>
        <body><main><div id="row"></div><div id="box"></div></main></body>"#,
    );
    assert_eq!(rect(&view, "row"), (0, 0, 164, 267));
    assert_eq!(rect(&view, "box"), (0, 267, 112, 48));
    view.resize(760, 300);
    assert_eq!(rect(&view, "row"), (0, 0, 176, 320));
    assert_eq!(rect(&view, "box"), (0, 320, 106, 30));
}

#[test]
fn matching_media_blocks_keep_their_source_order_after_resize() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_no_js(
        r#"<style>body{margin:0}.panel{padding:10px;height:20px}
        @media(min-width:500px){.panel{padding:50px;height:40px}}
        .panel{padding:0}
        @media(min-width:500px){.panel{padding-top:5px}}
        @media(min-width:500px){.panel{padding-top:3px}}
        </style><body><div class="panel" id="panel"></div></body>"#,
    );
    assert_eq!(rect(&view, "panel"), (0, 0, 640, 43));
    view.resize(360, 480);
    assert_eq!(rect(&view, "panel"), (0, 0, 360, 20));
}

#[test]
fn class_and_id_case_are_preserved_in_leaf_and_ancestor_selectors() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_no_js(
        r#"<style>body{margin:0}.card_Xa{height:20px}.card_XA{height:80px}
        #Item{width:120px}#item{width:30px}
        .Grid #Item{margin-left:10px}.grid #Item{margin-left:50px}
        #Wrap .card_Xa{margin-top:5px}#wrap .card_Xa{margin-top:30px}
        </style><body><main id="Wrap" class="Grid">
        <div class="card_Xa" id="Item"></div></main></body>"#,
    );
    assert_eq!(rect(&view, "Item"), (10, 5, 120, 20));
}

#[test]
fn authored_utilities_own_dimensions_and_breakpoints() {
    for (width, expected) in [(390, 390), (980, 980), (1365, 1020)] {
        let mut view = WebView::new_headless(width, 500);
        view.set_html_no_js(
            r#"<style>
                body { margin: 0 }
                .px-8 { padding: 0 8px }
                @media (min-width: 1000px) {
                    .lg\:max-w-lg { max-width: 1020px }
                }
            </style>
            <body><div class="lg:max-w-lg" id="row"><div class="px-8">
              <div id="inner" style="height:16px"></div>
            </div></div></body>"#,
        );
        assert_eq!(rect(&view, "row").2, expected);
        assert_eq!(rect(&view, "inner"), (8, 0, expected - 16, 16));
    }
}

#[test]
fn unrelated_sheet_keeps_missing_utility_hints_below_inline_style() {
    let mut view = WebView::new_headless(800, 500);
    view.set_html_no_js(
        r#"<style>.unrelated { color: red }</style>
        <body><div class="max-w-lg h-8" style="height:17px" id="row"></div></body>"#,
    );
    let (_, _, w, h) = rect(&view, "row");
    assert_eq!((w, h), (512, 17));
}

#[test]
fn nested_flex_items_keep_unbreakable_labels_unless_min_width_is_reset() {
    let mut view = WebView::new_headless(800, 500);
    view.set_html_no_js(
        r#"<style>
          nav { display:flex; width:130px }
          a { display:flex }
          span { white-space:nowrap }
        </style>
        <body>
          <nav><a id="wide"><span>Long menu item</span></a><a id="next"><span>More information</span></a></nav>
          <nav><a id="reset" style="min-width:0"><span>Long menu item</span></a><a style="min-width:0"><span>More information</span></a></nav>
        </body>"#,
    );
    let (x, _, w, _) = rect(&view, "wide");
    assert!(w > 80);
    assert!(rect(&view, "next").0 >= x + w);
    assert!(rect(&view, "reset").2 < w);
}

#[test]
fn nested_row_counts_only_in_flow_flex_items_and_their_gaps() {
    let mut view = WebView::new_headless(800, 500);
    view.set_html_no_js(
        r#"<style>
          nav { display:flex; width:130px }
          div { display:flex; column-gap:10px }
          span { width:48px; height:12px }
        </style>
        <body><nav>
          <div id="wide"><span></span><span style="display:none"></span><span></span>
            <span style="position:absolute"></span><span style="position:fixed"></span>
          </div><div id="next"><span></span><span></span></div>
        </nav></body>"#,
    );
    let (x, _, w, _) = rect(&view, "wide");
    assert_eq!(w, 106);
    assert_eq!(rect(&view, "next").0, x + w);
}

#[test]
fn detached_image_events_continue_script_without_a_timer() {
    let mut view = WebView::new_headless(300, 180);
    view.set_html_dom_only("<body><p id='result'>waiting</p></body>");
    view.relayout();
    view.execute_js(&[String::from(r#"
        const probe = new Image();
        probe.onerror = () => {
            const photo = new Image();
            photo.onload = () => { document.getElementById('result').textContent = 'ready' };
            photo.src = 'photo.webp';
        };
        probe.src = 'data:image/avif;base64,AAAA';
    "#)]);
    view.image_finished("data:image/avif;base64,AAAA");
    assert_eq!(view.next_js_task_delay_ms(), Some(0));
    let mut job = view.take_js_execution_state().unwrap();
    assert_eq!(job.run_timers_with_budget(1, 1), 1);
    view.finish_js_execution_state(job);
    let job = view.take_js_execution_state().unwrap();
    view.add_image("photo.webp", vec![0xff445566; 4], 2, 2);
    view.image_finished("photo.webp");
    view.finish_js_execution_state(job);
    assert_eq!(view.next_js_task_delay_ms(), Some(0));
    view.run_timers_with_budget(1, 1);
    assert!(view.dom().unwrap().text_content(0).contains("ready"));
    assert!(!view.has_pending_js_work());
}

#[test]
fn image_cache_notifies_each_element_once_and_skips_stale_targets() {
    let mut view = WebView::new_headless(300, 180);
    view.set_html_dom_only("<body><p id='result'>waiting</p></body>");
    view.relayout();
    view.add_image("cached", vec![0xff445566; 4], 2, 2);
    view.execute_js(&[String::from(r#"
        var calls = 0;
        function record() { document.getElementById('result').textContent = '' + (++calls); }
        var a = new Image(); var b = new Image(); var c = new Image();
        a.onload = record;
        a.addEventListener('load', function() { record() });
        function obsolete() { calls += 100; record(); }
        b.onload = obsolete;
        b.addEventListener('load', obsolete);
        c.onload = record;
        a.src = 'cached'; b.src = 'cached'; c.src = 'cached';
    "#)]);
    assert!(view.has_decoded_image("cached"));
    view.notify_cached_images();
    assert!(view.has_pending_js_work());
    view.execute_js(&[String::from(r#"
        b.removeEventListener('load', obsolete);
        b.onload = record;
        c.src = 'new';
    "#)]);
    view.notify_cached_images();
    view.run_timers_with_budget(1, 8);
    assert_eq!(view.dom().unwrap().text_content(0), "3");
    view.notify_cached_images();
    assert!(!view.has_pending_js_work());
    view.execute_js(&[String::from("c.src = 'cached'")]);
    view.notify_cached_images();
    assert!(view.has_pending_js_work());
    view.navigate_clear();
    assert!(!view.has_pending_js_work());
}

#[test]
fn loaded_replaced_images_are_not_covered_by_generated_content() {
    let mut view = WebView::new_headless(160, 90);
    view.set_html_dom_only(r#"<style>
        body { margin:0 }
        div { position:relative; width:80px; height:40px }
        img { display:block; color:#aa3300; background-color:#aa3300 }
        img:not([src])::after { content:""; position:absolute; inset:0;
          width:100%;height:100%;display:block;background-color:currentColor }
        </style><body><div><img data-src="photo.webp" width="80" height="40"></div></body>"#);
    view.relayout();
    view.add_image("photo.webp", vec![0xff1277cc; 8], 4, 2);
    view.relayout();
    let mut pixels = vec![0; 160 * 90];
    view.snapshot_viewport_pixels(&mut pixels, 160, 90, 0);
    assert_eq!(pixels[20 * 160 + 40], 0xff1277cc);
}

#[test]
fn window_load_uses_current_handler_once_and_counts_connected_images() {
    let mut view = WebView::new_headless(300, 180);
    view.set_html_dom_only("<body><img src='x'><p id='result'>waiting</p></body>");
    view.relayout();
    view.execute_js(&[String::from(r#"
        window.calls = 0;
        window.onload = function() { window.calls += 100; };
        var detached = new Image();
        detached.src = 'x';
    "#)]);
    view.execute_js(&[String::from(r#"
        window.onload = function(e) {
            window.calls++;
            document.getElementById('result').textContent =
                e.type + '/' + (this === window) + '/' + (e.target === document)
                + '/' + document.images.length + '/' + window.calls;
        };
    "#)]);
    view.add_image("x", vec![0xff445566; 4], 2, 2);
    view.image_finished("x");
    assert!(!view.has_pending_js_work());
    view.js_runtime().queue_window_load();
    assert_eq!(view.next_js_task_delay_ms(), Some(0));
    let mut worker = view.take_js_execution_state().unwrap();
    assert_eq!(worker.run_timers_with_budget(1, 1), 1);
    view.finish_js_execution_state(worker);
    view.js_runtime().queue_window_load();
    assert!(!view.has_pending_js_work());
    assert_eq!(view.dom().unwrap().text_content(0), "load/true/true/1/1");
}

#[test]
fn noninvertible_scales_keep_flow_but_hide_descendants_and_links() {
    for (transform, hidden) in [
        ("scale(0)", true),
        ("scaleX(0)", true),
        ("scale(1,0)", true),
        ("none", false),
    ] {
        let mut view = WebView::new_headless(160, 90);
        view.set_html_no_js(&format!(
            r#"<style>body{{margin:0;background:blue}} section{{height:40px;transform:{transform}}}
            a{{display:block;background:lime;height:40px}}</style>
            <body><section><a href="/news"></a></section><div id=next>more</div></body>"#
        ));
        let mut pixels = vec![0; 160 * 90];
        view.snapshot_viewport_pixels(&mut pixels, 160, 90, 0);
        assert_eq!(rect(&view, "next").1, 40, "{transform}");
        let color = if hidden { 0xff0000ff } else { 0xff00ff00 };
        assert_eq!(pixels[10 * 160 + 10], color, "{transform}");
        assert_eq!(view.hit_test_link_viewport(10, 10, 0).is_none(), hidden, "{transform}");
    }
}

#[test]
fn nested_fixed_layers_preserve_tree_order_and_clip_hits() {
    for level in ["auto", "0"] {
        for (first, last, expected) in [
            ("<section><div id=f></div></section>", "<div id=flow></div>", "f"),
            ("<div id=f></div>", "<section><div id=g></div></section>", "g"),
            ("<section><div id=g></div></section>", "<div id=f></div>", "f"),
        ] {
            let mut view = WebView::new_headless(160, 90);
            view.set_html_no_js(&format!(
                r#"<style>body{{margin:0}} #flow{{height:90px;background:red}}
                #f,#g{{position:fixed;inset:0;background:blue;z-index:{level}}}
                #g{{background:lime}} header{{position:fixed;top:0;width:100%;height:10px;overflow:hidden;z-index:2}}
                span{{position:absolute;inset:0;height:90px}}
                </style><body>{first}{last}<header><span></span></header></body>"#
            ));
            let mut pixels = vec![0; 160 * 90];
            view.snapshot_viewport_pixels(&mut pixels, 160, 90, 0);
            let color = if expected == "f" { 0xff0000ff } else { 0xff00ff00 };
            assert_eq!(pixels[60 * 160 + 10], color, "{first} {last} {level}");
            let id = view.hit_test_node_viewport(10, 60, 0).unwrap();
            assert_eq!(view.dom().unwrap().attr(id, "id"), Some(expected), "{first} {last} {level}");
        }
    }
}

#[test]
fn fixed_backdrop_respects_later_positioned_news_cards() {
    for level in ["auto", "0", "2"] {
        let mut view = WebView::new_headless(160, 90);
        view.set_html_no_js(&format!(
            r#"<style>body{{margin:0}}
            #photo{{position:fixed;inset:0;background:blue;z-index:{level}}}
            #card{{position:absolute;top:50px;left:5px;width:80px;height:30px;background:lime}}
            #card::before{{content:"";position:absolute;inset:0;z-index:-1;background:red}}
            #card span{{display:block;width:100%;height:100%;background:lime;pointer-events:none}}
            </style><body><main><div><div id=photo></div></div>
            <section><div id=card><span></span></div></section></main></body>"#
        ));
        let mut pixels = vec![0; 160 * 90];
        view.snapshot_viewport_pixels(&mut pixels, 160, 90, 0);
        let raised = level == "2";
        assert_eq!(pixels[10 * 160 + 10], 0xff0000ff, "{level}");
        assert_eq!(pixels[60 * 160 + 10], if raised { 0xff0000ff } else { 0xff00ff00 }, "{level}");
        let id = view.hit_test_node_viewport(10, 60, 0).unwrap();
        assert_eq!(view.dom().unwrap().attr(id, "id"), Some(if raised { "photo" } else { "card" }), "{level}");
    }
}

#[test]
fn fixed_layers_share_paint_and_hit_order_across_plain_wrappers() {
    for (wrapper, top, color) in [
        ("", "bar", 0xff00ff00),
        ("position:relative;z-index:1", "photo", 0xff0000ff),
        ("opacity:.9", "photo", 0xff0000ff),
        ("visibility:hidden", "photo", 0xff0000ff),
    ] {
        let mut view = WebView::new_headless(160, 90);
        view.set_html_no_js(&format!(
            r#"<style>body{{margin:0}} #bar,#photo{{position:fixed;left:2px;top:2px;width:60px;height:40px}}
              #bar{{z-index:3;background:lime}} #photo{{z-index:2;background:blue}}</style>
            <body><section style="{wrapper}"><div><div id=bar></div></div></section>
            <section><div id=photo></div></section></body>"#
        ));
        let mut pixels = vec![0; 160 * 90];
        view.snapshot_viewport_pixels(&mut pixels, 160, 90, 0);
        assert_eq!(pixels[10 * 160 + 10], color, "{wrapper}");
        let id = view.hit_test_node_viewport(10, 10, 0).unwrap();
        assert_eq!(view.dom().unwrap().attr(id, "id"), Some(top), "{wrapper}");
    }
}

#[test]
fn generated_blocks_reserve_percentage_padding_for_media() {
    let mut view = WebView::new_headless(800, 600);
    view.set_html_no_js(r#"<style>
        body { margin:0 }
        div { position:relative; width:320px }
        div::before { display:block; content:""; padding-top:56.25% }
        #fixed::before { height:0 }
        #content::before { height:10px; padding-bottom:10% }
        #border::before { height:195px; box-sizing:border-box }
        span { position:absolute; inset:0 }
        </style><body><div id="auto"><span></span></div>
        <div id="fixed"></div><div id="content"></div><div id="border"></div></body>"#);
    for (name, height) in [("auto", 180), ("fixed", 180), ("content", 222), ("border", 195)] {
        assert_eq!(rect(&view, name).3, height, "{name}");
    }
}

#[test]
fn loaded_images_can_restore_inherited_visibility() {
    use crate::style::Visibility;
    let mut view = WebView::new_headless(300, 180);
    view.set_html_dom_only(r#"<style>
        .preview { visibility:hidden }
        .ready { visibility:inherit }
        .off { visibility:hidden }
        .off img { visibility:visible }
        .off .ready { visibility:inherit }
        </style><main><img id="photo" class="preview" src="picture" width="30" height="18">
        <div class="off"><img id="other" class="ready"></div></main>"#);
    view.relayout();
    let visibility = |view: &WebView, id: &str| {
        let dom = view.dom().unwrap();
        let node = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some(id)).unwrap();
        view.resolved_style_ref(node).unwrap().visibility
    };
    assert!(visibility(&view, "photo") == Visibility::Hidden);
    view.execute_js(&[String::from(r#"
        const image = document.getElementById('photo');
        image.onload = () => image.classList.add('ready');
    "#)]);
    view.add_image("picture", vec![0xff445566; 4], 2, 2);
    view.image_finished("picture");
    view.run_timers_with_budget(1, 8);
    assert!(visibility(&view, "photo") == Visibility::Visible);
    assert!(visibility(&view, "other") == Visibility::Hidden);
}

#[test]
fn body_load_handler_runs_once_on_window_and_can_be_replaced() {
    for (script, expected) in [
        ("function openPage(e){ location.replace('/' + e.type); }", Some("/load")),
        ("window.onload = () => location.replace('/other');", Some("/other")),
        ("window.onload = null;", None),
    ] {
        let mut view = WebView::new_headless(300, 180);
        view.set_html_dom_only(r#"<body onload="if (this===window) openPage(event)"></body>"#);
        assert_eq!(view.script_entries().len(), 1);
        view.execute_js(&[String::from(script)]);
        assert!(view.take_pending_navigation_requests().is_empty());
        view.js_runtime().queue_window_load();
        let mut worker = view.take_js_execution_state().unwrap();
        assert_eq!(worker.run_timers_with_budget(1, 1), 1);
        view.finish_js_execution_state(worker);
        let requests = view.take_pending_navigation_requests();
        assert_eq!(requests.first().map(|r| r.url.as_str()), expected);
        view.js_runtime().queue_window_load();
        assert!(!view.has_pending_js_work());
    }
}

#[test]
fn scripted_visibility_restores_descendants_and_keeps_hidden_siblings() {
    let mut view = WebView::new_headless(300, 180);
    view.set_html_dom_only(r#"<body style="margin:0;background:white">
        <div id="results" style="visibility:hidden">
            <div style="background:#16745c;height:60px"></div>
            <div style="visibility:hidden;background:red;height:60px"></div>
        </div></body>"#);
    view.relayout();
    view.execute_js(&[String::from("document.getElementById('results').style.visibility='visible';")]);
    let mut pixels = vec![0; 300 * 180];
    view.snapshot_viewport_pixels(&mut pixels, 300, 180, 0);
    assert_eq!(pixels[30 * 300 + 50], 0xff16745c);
    assert_eq!(pixels[90 * 300 + 50], 0xffffffff);
}

#[test]
fn fixed_dialog_covers_only_the_background_editor_until_dismissed() {
    let mut view = WebView::new(500, 300);
    view.set_html_dom_only(r#"<body style="margin:0;overflow:hidden">
        <input id="background" style="width:250px;height:40px">
        <div id="overlay" style="position:fixed;top:0;left:0;width:500px;height:300px;background:white">
          <div style="height:120px"></div>
          <input id="foreground" style="width:250px;height:40px">
        </div></body>"#);
    view.relayout();
    let control = |view: &WebView, id: &str| {
        let dom = view.dom().unwrap();
        view.form_controls().iter().find(|fc| dom.attr(fc.node_id, "id") == Some(id))
            .map(|fc| fc.control_id).unwrap()
    };
    let original = control(&view, "background");
    assert_eq!(view.hit_test_form_control_viewport(50, 20, 0), None);
    assert_eq!(view.hit_test_form_control_viewport(50, 140, 0), Some(control(&view, "foreground")));
    view.execute_js(&[String::from("document.getElementById('overlay').style.display='none';")]);
    assert_eq!(view.hit_test_form_control_viewport(50, 20, 0), Some(original));
}

#[test]
fn explicit_transparent_fields_leave_parent_visible() {
    let mut view = WebView::new_headless(300, 180);
    view.set_html_no_js(r#"<style>body{margin:0}form{background:#467812}
        textarea,input {display:block;width:220px;height:40px}
        #line,#search { background:transparent; border:none }
        </style><body><form><textarea id=line name=q rows=1></textarea>
        <input id=search type=search><input id=plain></form></body>"#);
    let mut pixels = vec![0; 300 * 180];
    view.snapshot_viewport_pixels(&mut pixels, 300, 180, 0);
    for id in ["line", "search", "plain"] {
        let (x, y, w, h) = rect(&view, id);
        let pixel = pixels[((y + h / 2) * 300 + x + w / 2) as usize];
        assert_eq!(pixel == 0xff467812, id != "plain", "{id}: {pixel:x}");
    }
}

#[test]
fn percentage_insets_on_empty_navigation_anchor_resolve_after_layout() {
    let mut view = WebView::new_headless(300, 180);
    view.set_html_no_js(r#"<style>body{margin:0}nav{position:relative;margin-top:80px}
       a{position:absolute;width:40px;height:40px;left:0;bottom:100%;margin-bottom:8px}
       </style><body><nav><a id=up href="/up"></a></nav><section id=feed>News</section></body>"#);
    assert_eq!(rect(&view, "feed").1, 80);
    assert_eq!(rect(&view, "up"), (0, 32, 40, 40));
    assert!(view.hit_test_link_viewport(10, 52, 0).is_some());
    assert!(view.hit_test_link_viewport(10, 84, 0).is_none());
}

#[test]
fn news_labels_clamp_before_flex_centering_and_keep_full_dom_text() {
    fn ellipses(b: &LayoutBox) -> usize {
        usize::from(b.text.as_deref().is_some_and(|s| s.ends_with('…')))
            + b.children.iter().map(ellipses).sum::<usize>()
    }
    for (css, lines) in [
        ("display:-webkit-box;-webkit-box-orient:vertical;-webkit-line-clamp:2", 2),
        ("display:block;line-clamp:1", 1),
        ("display:block;-webkit-line-clamp:2", 0),
        ("display:-webkit-box;-webkit-box-orient:vertical;-webkit-line-clamp:2;line-clamp:none", 0),
    ] {
        let mut view = WebView::new_headless(320, 180);
        view.set_html_no_js(&format!(r#"<style>body{{margin:0}}
        div{{display:flex;width:110px;height:48px;align-items:center}}
        span{{font-size:14px;line-height:20px;overflow:hidden;white-space:normal;{css}}}
        </style><body><div><span id=title>Heute über München und Köln weitere Nachrichten aus der Region</span></div></body>"#));
        let (_, y, _, h) = rect(&view, "title");
        if lines > 0 {
            assert_eq!((y, h), ((48 - lines * 20) / 2, lines * 20), "{css}");
        } else {
            assert!(h > 40, "{css} height {h}");
        }
        assert_eq!(ellipses(view.layout_root_ref().unwrap()), usize::from(lines > 0), "{css}");
        assert!(view.dom().unwrap().text_content(0).ends_with("Region"));
    }
}

#[test]
fn narrow_flex_labels_keep_their_anonymous_text_runs() {
    let mut view = WebView::new_headless(300, 180);
    view.set_html_no_js(
        "<style>nav{display:flex;width:48px;height:40px;align-items:center;white-space:nowrap}
         section{display:flex;flex-direction:column;height:10px}</style>
         <body><nav>Navigation</nav><section>Label</section></body>",
    );
    let root = view.layout_root_ref().unwrap();
    for label in ["Navigation", "Label"] {
        let (_, _, w, h) = text_rect(root, label).expect("flex text missing");
        assert!(w > 0 && h > 0);
    }
}

#[test]
fn intrinsic_grid_column_reserves_space_before_flexible_navigation() {
    let mut view = WebView::new_headless(886, 547);
    view.set_html_no_js(r#"<style>body{margin:0}
        header{display:grid;width:992px;padding:0 16px;column-gap:16px;
               grid-template-columns:auto minmax(0,1fr);
               grid-template-areas:"logo tools" "logo menu"}
        #logo{grid-area:logo;display:flex;flex-direction:column;margin:auto}
        #logo div{width:148px;height:120px}
        #tools{grid-area:tools;height:72px}
        #menu{grid-area:menu;height:48px;width:100%}
        </style><body><header><section id=logo><div></div></section>
        <div id=tools></div><nav id=menu></nav></header></body>"#);
    assert_eq!(rect(&view, "tools"), (180, 0, 828, 72));
    assert_eq!(rect(&view, "menu"), (180, 72, 828, 48));
}

#[test]
fn grid_tracks_start_inside_padding_and_border() {
    let mut view = WebView::new_headless(900, 547);
    view.set_html_no_js(r#"<style>body{margin:0}
        section{display:grid;justify-items:center;padding:0 96px}
        #logo{width:272px;height:92px}
        #grid{display:grid;border:3px solid green;padding:14px 24px 6px 12px}
        #nested{display:grid;padding:4px 5px 8px 7px}
        #tile{width:32px;height:27px}
        </style><body><section><div id=logo></div></section>
        <div id=grid><div id=nested><div id=tile></div></div></div>"#);
    assert_eq!(rect(&view, "logo"), (314, 0, 272, 92));
    assert_eq!(rect(&view, "grid"), (0, 92, 900, 65));
    assert_eq!(rect(&view, "nested"), (15, 109, 858, 39));
    assert_eq!(rect(&view, "tile"), (22, 113, 32, 27));
}

#[test]
fn has_relative_selectors_match_the_complete_chain() {
    let mut view = WebView::new_headless(900, 547);
    view.set_html_no_js(r#"<style>body{margin:0}
        section{display:flex;min-height:50px;border:1px solid black}
        .tray{display:none;height:106px}
        .tray:has(.items :first-child){display:block}
        article{height:10px}
        article:has(> .direct, > .box > .child){height:20px}
        aside{height:11px}
        aside:has(+ .next){height:23px}
        aside:has(~ .last){width:50px}
        </style><body>
        <section id=empty><div class=tray><div class=items></div></div></section>
        <section id=full><div class=tray><div class=items><span>X</span></div></div></section>
        <article id=one><div class=direct></div></article>
        <article id=two><div class=box><div class=child></div></div></article>
        <article id=deep><div><div class=direct></div></div></article>
        <aside id=before></aside> <div class=next></div>
        <aside id=middle></aside><div></div><div class=last></div>
        <aside id=after></aside></body>"#);
    for (id, h) in [("empty", 52), ("full", 108), ("one", 20), ("two", 20), ("deep", 10),
                    ("before", 23), ("middle", 11), ("after", 11)] {
        assert_eq!(rect(&view, id).3, h, "height of {id}");
    }
    assert_eq!(rect(&view, "before").2, 50);
    assert_eq!(rect(&view, "middle").2, 50);
    assert_eq!(rect(&view, "after").2, 900);
}

#[test]
fn explicit_radius_inheritance_preserves_corners() {
    let mut view = WebView::new_headless(900, 547);
    view.set_html_no_js(r#"<style>body{margin:0;background:#123456}
        section{border-radius:26px 18px 15px 11px;background:white;width:220px}
        #inner{height:52px;background:inherit;border-radius:inherit}
        #top{height:40px;border-top-right-radius:inherit}
        #plain{height:24px}
        </style><body><section><div id=inner></div><div id=top></div><div id=plain></div></section>"#);
    let dom = view.dom().unwrap();
    let radii = |id| {
        let n = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some(id)).unwrap();
        let style = view.resolved_style_ref(n).unwrap();
        [style.border_top_left_radius, style.border_top_right_radius,
         style.border_bottom_right_radius, style.border_bottom_left_radius]
    };
    assert_eq!(radii("inner"), [26, 18, 15, 11]);
    assert_eq!(radii("top"), [0, 18, 0, 0]);
    assert_eq!(radii("plain"), [0; 4]);
    let mut pixels = vec![0; 900 * 547];
    view.snapshot_viewport_pixels(&mut pixels, 900, 547, 0);
    assert_eq!(pixels[0], 0xff123456);
    assert_eq!(pixels[26 * 900 + 110], 0xffffffff);
}

#[test]
fn integer_zero_resets_flex_order_and_establishes_stacking_level() {
    let html = r#"<style>body{margin:0}footer{display:flex}
        footer div{width:80px;height:20px}
        #left{order:1}#center{order:2;position:relative;z-index:5}#right{order:3}
        @media only screen and (max-width:1210px){#center{order:0;z-index:0}}
        </style><body><footer><div id=left></div><div id=center></div><div id=right></div></footer>"#;
    for (width, x, z) in [(900, 0, 0), (1300, 80, 5)] {
        let mut view = WebView::new_headless(width, 547);
        view.set_html_no_js(html);
        assert_eq!(rect(&view, "center").0, x);
        let dom = view.dom().unwrap();
        let n = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some("center")).unwrap();
        let style = view.resolved_style_ref(n).unwrap();
        assert_eq!(style.z_index, z);
        assert!(!style.z_index_auto);
    }
}

#[test]
fn block_inside_inline_uses_its_margin_box_instead_of_line_height() {
    let html = r#"<!doctype html><style>
        body{margin:0;padding:41px 0 0 18px;font:14px/16px Arial}
        main{display:inline}#count{height:30px;margin-top:-28px}
        #results{display:inline-block;width:648px;height:60px;vertical-align:top}
        #thin{height:3px;width:50px}
        #tail{display:inline-block;vertical-align:top;width:22px;height:30px}
        </style><body><main><div id=count></div><div id=results></div><div id=thin></div><div id=tail></div></main></body>"#;
    let mut view = WebView::new_headless(900, 547);
    view.set_html_no_js(html);
    assert_eq!(rect(&view, "count").1, 13);
    assert_eq!(rect(&view, "results"), (18, 43, 648, 60));
    assert_eq!(rect(&view, "thin"), (18, 103, 50, 3));
    assert_eq!(rect(&view, "tail"), (18, 106, 22, 30));
}

#[test]
fn single_line_flex_centers_items_within_minimum_height() {
    let html = r#"<!doctype html><style>
        body{margin:0}a{display:inline-flex;align-items:center;min-height:44px;vertical-align:top}
        span{width:24px;height:18px}#pad,#border{padding:4px;border:2px solid}
        #border{box-sizing:border-box}#tall{height:60px}</style>
        <body><a id=plain><span id=label></span></a><a id=pad><span id=padded></span></a><a id=border><span id=bounded></span></a><a id=large><span id=tall></span></a></body>"#;
    let mut view = WebView::new_headless(900, 547);
    view.set_html_no_js(html);
    for (container, label, height, y) in [
        ("plain", "label", 44, 13),
        ("pad", "padded", 56, 19),
        ("border", "bounded", 44, 13),
        ("large", "tall", 60, 0),
    ] {
        assert_eq!(rect(&view, container).3, height, "{container}");
        assert_eq!(rect(&view, label).1, y, "{label}");
    }
}

#[test]
fn legacy_clip_rect_applies_to_positioned_paint_and_hits() {
    let html = r#"<!doctype html><style>
        body{margin:0;background:white}
        section,article{width:80px;height:60px;background:#ff0000}
        #plain,#skip:not(:focus){clip:rect(1px,1px,1px,1px)}
        #plain{background:#0000ff}
        #skip{position:absolute;top:0;left:0}
        #box{position:absolute;top:70px;left:10px;clip:rect(5px,auto,auto,10px)}
        #child{background:#00ff00}
        </style><body><section id=plain></section><section id=skip></section><section id=box><article id=child></article></section></body>"#;
    let mut view = WebView::new_headless(900, 547);
    view.set_html_no_js(html);
    let mut pixels = vec![0; 900 * 547];
    view.snapshot_viewport_pixels(&mut pixels, 900, 547, 0);
    for (x, y, id, color) in [
        (20, 20, Some("plain"), 0xff0000ff),
        (19, 75, None, 0xffffffff),
        (20, 74, None, 0xffffffff),
        (20, 75, Some("child"), 0xff00ff00),
        (89, 129, Some("child"), 0xff00ff00),
        (90, 130, None, 0xffffffff),
    ] {
        assert_eq!(pixels[y * 900 + x], color, "pixel ({x},{y})");
        let hit = view.hit_test_node_viewport(x as i32, y as i32, 0);
        assert_eq!(hit.and_then(|n| view.dom().unwrap().attr(n, "id")), id, "hit ({x},{y})");
    }
}

#[test]
fn element_content_image_keeps_its_intrinsic_size_and_replaces_text() {
    let mut view = WebView::new_headless(300, 180);
    view.set_html_no_js(r#"<style>body{margin:0}
        #tile{content:url(menu.svg)}
        #inline{content:url(menu.svg);width:12px;height:12px;vertical-align:top}
    </style><div id=tile>hidden text</div><span id=inline>original text</span>"#);
    assert_eq!(view.generated_image_urls().filter(|(_, s)| *s == "menu.svg").count(), 2);
    assert!(view.add_image_and_get_layout_effect("menu.svg", vec![0xff0080ff; 16 * 18], 16, 18));
    view.relayout();
    assert_eq!(rect(&view, "tile"), (0, 0, 16, 18));
    assert_eq!(rect(&view, "inline").2, 12);
    let mut pixels = vec![0; 300 * 180];
    view.snapshot_viewport_pixels(&mut pixels, 300, 180, 0);
    for id in ["tile", "inline"] {
        let (x, y, _, _) = rect(&view, id);
        assert_eq!(pixels[((y + 3) * 300 + x + 3) as usize], 0xff0080ff);
    }
    view.add_stylesheet("div#tile{content:url(new.svg)}");
    view.relayout();
    assert!(view.generated_image_urls().any(|(_, s)| s == "new.svg"));
    assert!(view.image_requires_layout_refresh("new.svg"));
}

#[test]
fn generated_sprite_keeps_intrinsic_size_before_scale_and_clip() {
    let mut view = WebView::new_headless(900, 547);
    view.set_html_no_js(r#"<!doctype html><style>
        body{margin:0}
        #frame{width:18px;height:18px;overflow:hidden}
        #frame::after{display:inline-block;position:relative;content:url(generated.svg);
            transform-origin:-48px 0;transform:scale(.5)}
        </style><body><div id=frame></div></body>"#);
    let mut sprite = vec![0xffff0000; 128 * 36];
    for row in sprite.chunks_mut(128) {
        row[48..84].fill(0xff0000ff);
    }
    let id = view.generated_image_urls().find(|(_, url)| *url == "generated.svg").unwrap().0;
    assert_eq!(view.dom().unwrap().attr(id, "id"), Some("frame"));
    assert!(view.image_requires_layout_refresh("generated.svg"));
    assert!(view.add_image_and_get_layout_effect("generated.svg", sprite, 128, 36));
    view.relayout();
    let mut pixels = vec![0; 900 * 547];
    view.snapshot_viewport_pixels(&mut pixels, 900, 547, 0);
    assert_eq!(pixels[2 * 900 + 2], 0xff0000ff);
    assert_eq!(pixels[15 * 900 + 15], 0xff0000ff);
    assert_eq!(pixels[19 * 900 + 19], 0xffffffff);
}

#[test]
fn svg_icon_and_label_share_a_line_unless_explicitly_block() {
    let mut view = WebView::new_headless(900, 547);
    view.set_html_no_js(
        r#"<style>
        body { margin:0 }
        a { display:inline-block; padding:0 8px; font:14px/30px Arial }
        svg { vertical-align:middle; margin-right:6px }
        #block { display:block }
        </style><a id="link"><svg width="16" height="16" id="pic"></svg>Search</a><a
        id="second"><svg width="16" height="16" id="block"></svg>Text</a>"#,
    );
    let (x, _, w, _) = rect(&view, "pic");
    let (text_x, _, _, _) = text_rect(view.layout_root_ref().unwrap(), "Search").unwrap();
    assert_eq!(rect(&view, "link").3, 30);
    assert_eq!(text_x, x + w + 6);
    assert_eq!(rect(&view, "second").3, 46);
}

#[test]
fn shrink_to_fit_uses_widest_inline_run_between_blocks() {
    let mut view = WebView::new_headless(900, 547);
    view.set_html_no_js(r#"<style>
        body{margin:0}form{display:inline-block}
        span{display:inline-block;width:36px;height:20px;vertical-align:top}
        #q{width:205px;margin:0 6px}#row{display:block;width:40px;height:4px}#wide{width:110px}
        </style><form id="link"><span></span><span id="q"></span><span id="three"></span><div id="row"></div><span id="wide"></span></form>"#);
    assert_eq!(rect(&view, "link"), (0, 0, 289, 44));
    assert_eq!(rect(&view, "q"), (42, 0, 205, 20));
    assert_eq!(rect(&view, "three"), (253, 0, 36, 20));
    assert_eq!(rect(&view, "row"), (0, 20, 40, 4));
    assert_eq!(rect(&view, "wide"), (0, 24, 110, 20));
}

#[test]
fn dynamic_dialog_cannot_wait_for_scrolling_to_the_end_of_the_document() {
    let mut view = WebView::new_headless(400, 300);
    view.set_html_no_js(&format!(
        "<style>body{{margin:0}}p{{height:10px;margin:0}}[role=dialog]{{position:fixed;top:15px;left:8px;width:210px;height:110px}}</style><body>{}</body>",
        "<p></p>".repeat(2400)
    ));
    assert!(view.deferred_full_layout_pending);
    view.execute_js(&[String::from("document.body.appendChild(document.createElement('span'));")]);
    assert!(view.deferred_full_layout_pending);
    view.execute_js(&[String::from(r#"
        const panel = document.createElement('div');
        panel.id = 'panel';
        panel.setAttribute('role','dialog');
        document.body.appendChild(panel);
    "#)]);
    assert_eq!(rect(&view, "panel"), (8, 15, 210, 110));
}


#[test]
fn promoting_existing_container_to_dialog_finishes_deferred_layout() {
    let mut view = WebView::new_headless(400, 300);
    view.set_html_no_js(&format!(
        "<style>body{{margin:0}}p{{height:10px;margin:0}}[role=dialog]{{position:fixed;top:15px;left:8px;width:210px;height:110px}}</style><body>{}</body>",
        "<p></p>".repeat(2400)
    ));
    assert!(view.deferred_full_layout_pending);
    view.execute_js(&[String::from("document.body.appendChild(document.createElement('span'));")]);
    assert!(view.deferred_full_layout_pending);
    view.execute_js(&[String::from(r#"
        const panel = document.createElement('div');
        panel.id = 'panel';
        document.body.appendChild(panel);
    "#)]);
    assert!(view.deferred_full_layout_pending);
    view.execute_js(&[String::from(r#"
        panel.setAttribute('role','dialog');
    "#)]);
    assert_eq!(rect(&view, "panel"), (8, 15, 210, 110));
}

#[test]
fn nested_float_extends_nearest_formatting_context_only() {
    let mut view = WebView::new_headless(400, 300);
    view.set_html_no_js(r#"<style>
        body{margin:0}section{display:flow-root}
        .item{float:left;width:100%;height:35px;margin-bottom:5px}
        #bounded{height:12px;overflow:hidden}
        </style><section id="outer"><div><div><div class="item"></div></div></div></section><section id="next"><div id="bounded"><div class="item"></div></div></section>"#);
    assert_eq!(rect(&view, "outer"), (0, 0, 400, 40));
    assert_eq!(rect(&view, "next"), (0, 40, 400, 12));
}

#[test]
fn stylesheet_sized_text_buttons_use_their_css_boxes() {
    let mut view = WebView::new_headless(400, 300);
    view.set_html_no_js(r#"<style>
        body{margin:0}section{width:270px}
        section button{display:inline-block;width:50%;height:42px;padding:12px 10px}
        #block{display:block;width:140px;height:40px;padding:2px}
        </style><section><button id="inline">Details</button></section><button id="block">Next</button><button id="plain">OK</button>"#);
    let (_, _, w, h) = rect(&view, "inline");
    assert_eq!((w, h), (135, 42));
    let (_, _, w, h) = rect(&view, "block");
    assert_eq!((w, h), (140, 40));
    // A line as high as the font with the default border and padding.
    assert_eq!(rect(&view, "plain").3, 19);
}

#[test]
fn computed_display_uses_committed_styles_for_dynamic_nodes() {
    let mut page = WebView::new_headless(400, 300);
    page.set_html_no_js("<style>.hidden{display:none}section{display:flex}</style><main></main>");
    page.execute_js(&[String::from(r#"
        const panel = document.createElement('section');
        panel.setAttribute('class','hidden');
        document.body.appendChild(panel);
    "#)]);
    page.execute_js(&[String::from(r#"
        console.log(getComputedStyle(panel).getPropertyValue('display'));
        panel.removeAttribute('class');
    "#)]);
    page.execute_js(&[String::from(r#"
        console.log(getComputedStyle(panel).display);
    "#)]);
    assert_eq!(page.js_console().join(" "), "none flex");
}

#[test]
fn column_flex_zero_shrink_preserves_fixed_header_and_footer() {
    let html = r#"<!doctype html><style>
        body{margin:0}section{display:flex;flex-direction:column;height:240px}
        header,footer{flex:0 0 auto;height:50px}
        main{flex:1 1 auto;min-height:0;overflow:auto}article{height:560px}
        #number{flex:0}#length{flex:0px}#pair{flex:2 0.0}
        </style><body><section><header id=h></header><main id=m><article></article></main><footer id=f></footer></section>
        <div id=number></div><div id=length></div><div id=pair></div></body>"#;
    let mut view = WebView::new_headless(886, 547);
    view.set_html_no_js(html);
    assert_eq!(rect(&view, "h").3, 50);
    assert_eq!(rect(&view, "m").3, 140);
    assert_eq!(rect(&view, "f").1, 190);
    assert_eq!(rect(&view, "f").3, 50);
    let dom = view.dom().unwrap();
    for (id, grow, shrink) in [("number", 0, 100), ("length", 100, 100), ("pair", 200, 0)] {
        let n = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some(id)).unwrap();
        let style = view.resolved_style_ref(n).unwrap();
        assert_eq!((style.flex_grow, style.flex_shrink), (grow, shrink), "{id}");
    }
}

#[test]
fn float_shares_the_preceding_line_where_it_fits() {
    let html = r#"<!doctype html><style>
        body{margin:0}section{display:flow-root;width:540px;text-align:right}
        span{display:inline-block;width:135px;margin-right:11px;height:42px;vertical-align:top}
        aside{float:right;width:270px;height:58px}#narrow{width:400px}
        #left{text-align:center}#left aside{float:left}
        </style><body><section><span id=a></span><aside id=b></aside></section>
        <section id=narrow><span id=c></span><aside id=d></aside></section>
        <section id=left><span id=e></span><aside id=f></aside></section></body>"#;
    let mut view = WebView::new_headless(886, 547);
    view.set_html_no_js(html);
    for (id, x, y) in [("a", 124, 0), ("b", 270, 0), ("c", 254, 58),
                       ("d", 130, 100), ("e", 332, 158), ("f", 0, 158)] {
        let bounds = rect(&view, id);
        assert_eq!((bounds.0, bounds.1), (x, y), "{id}");
    }
}

#[test]
fn fractional_font_sizes_round_at_the_final_pixel() {
    let html = r#"<!doctype html><style>
        html{font-size:16px}body{font-size:14px}
        #root{font-size:.625rem}#local{font-size:.812em}
        #pct{font-size:83%}#other{font-size:.812rem}
        </style><body><span id=root>a</span><span id=local>b</span>
        <span id=pct>c</span><span id=other>d</span></body>"#;
    let mut view = WebView::new_headless(886, 547);
    view.set_html_no_js(html);
    let dom = view.dom().unwrap();
    for (id, expected) in [("root", 10), ("local", 11), ("pct", 12), ("other", 13)] {
        let n = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some(id)).unwrap();
        assert_eq!(view.resolved_style_ref(n).unwrap().font_size.px(), expected, "{id}");
    }
}

#[test]
fn floated_calc_width_uses_parent_before_padding() {
    let html = r#"<!doctype html><style>
        body{margin:0}section{display:flow-root;width:600px}
        div{float:left;clear:both;width:calc(100% - 90px);padding-left:45px;text-align:center}
        #border{box-sizing:border-box}span{display:inline-block;width:100px;height:20px}
        </style><body><section><div id=content><span id=a></span></div>
        <div id=border><span id=b></span></div></section></body>"#;
    let mut view = WebView::new_headless(886, 547);
    view.set_html_no_js(html);
    assert_eq!(rect(&view, "content").2, 555);
    assert_eq!(rect(&view, "a").0, 250);
    assert_eq!(rect(&view, "border").2, 510);
    assert_eq!(rect(&view, "b").0, 227);
}

#[test]
fn invisible_native_helpers_retain_identity_without_covering_the_canvas() {
    let mut view = WebView::new(500, 300);
    view.set_html_dom_only(r#"<body style="margin:0">
        <textarea id="helper" style="position:absolute;top:0;left:0;width:150px;height:40px;opacity:0"></textarea>
        <div id="panel" style="opacity:0;position:absolute;top:80px;left:0">
          <input style="width:150px;height:40px">
        </div></body>"#);
    view.relayout();
    let controls = |view: &WebView| view.form_controls().iter().map(|fc| fc.control_id).collect::<Vec<_>>();
    let ids = controls(&view);
    assert_eq!(ids.len(), 2);
    for y in [20, 100] {
        assert_eq!(view.hit_test_form_control_viewport(50, y, 0), None);
    }
    view.execute_js(&[String::from("document.getElementById('helper').style.opacity='1';document.getElementById('panel').style.opacity='1';")]);
    assert_eq!(controls(&view), ids);
    for y in [20, 100] {
        assert!(view.hit_test_form_control_viewport(50, y, 0).is_some());
    }
}

#[test]
fn max_height_constrains_only_overflowing_flex_columns() {
    let html = r#"<!doctype html><style>
        body{margin:0}section{display:flex;flex-direction:column;max-height:240px}
        header{flex:0 0 auto;height:50px}
        main{flex:1 1 auto;overflow:auto}article{height:560px}#short{height:70px}
        </style><body><section><header></header><main id=m><article></article></main></section>
        <section><header></header><main id=n><article id=short></article></main></section></body>"#;
    let mut view = WebView::new_headless(886, 547);
    view.set_html_no_js(html);
    assert_eq!(rect(&view, "m").3, 190);
    assert_eq!(rect(&view, "n").3, 70);
    assert!(view.scroll_overflow_at(160, 110, 120));
    assert!(!view.scroll_overflow_at(160, 310, 120));
}

#[test]
fn intrinsic_header_does_not_consume_scroll_body_shrinkage() {
    let html = r#"<!doctype html><style>
        body{margin:0}section{display:flex;flex-direction:column;max-height:240px;padding:8px;box-sizing:border-box}
        header div{height:50px}main{overflow:auto;padding:12px}article{height:560px}
        </style><body><section><header id=h><div></div></header>
        <main id=m><article id=item></article></main></section></body>"#;
    let mut view = WebView::new_headless(886, 547);
    view.set_html_no_js(html);
    assert_eq!(rect(&view, "h").3, 50);
    assert_eq!(rect(&view, "m").3, 174);
    let id = (0..view.dom().unwrap().nodes.len())
        .find(|&n| view.dom().unwrap().attr(n, "id") == Some("m")).unwrap();
    assert!(view.scroll_overflow_at(160, 110, 900));
    assert_eq!(view.current_scroll_offsets_for_node(id).0, 410);
}

#[test]
fn generated_content_preserves_utf8_separators() {
    let mut view = WebView::new_headless(400, 300);
    view.set_html_no_js(r#"<style>
        #line::before { content:"•" }
        #line::after { content:"\2022" }
        #mixed::before { content:"Ä" "•" "動画" }
    </style><span id="line">A</span><span id="mixed">B</span>"#);
    let dom = view.dom().unwrap();
    let pseudo = &view.resolved_pseudo_styles;
    let id = |name| (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some(name)).unwrap();
    let before = |name| pseudo.before[id(name)].as_ref().and_then(|s| s.generated.content.as_deref());
    assert_eq!(before("line"), Some("•"));
    assert_eq!(pseudo.after[id("line")].as_ref().and_then(|s| s.generated.content.as_deref()), Some("•"));
    assert_eq!(before("mixed"), Some("Ä•動画"));
}

#[test]
fn pseudo_content_uses_local_and_inherited_custom_properties() {
    let mut view = WebView::new_headless(400, 300);
    view.set_html_no_js(r#"<style>
        body { --label: "Ω"; }
        #line { --dot: "•"; }
        #line::before { content:"Ä" var(--dot) "動画" var(--label) }
        #line::after { content: var(--dot); --dot: "≠" }
        #next::before { content: var(--dot, "∅") }
        #next::after { content: var(--label) }
    </style><body><span id="line">A</span><span id="next">B</span>"#);
    let dom = view.dom().unwrap();
    let pseudo = &view.resolved_pseudo_styles;
    let id = |name| (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some(name)).unwrap();
    for (name, before, after) in [("line", "Ä•動画Ω", "≠"), ("next", "∅", "Ω")] {
        assert_eq!(pseudo.before[id(name)].as_ref().and_then(|s| s.generated.content.as_deref()), Some(before));
        assert_eq!(pseudo.after[id(name)].as_ref().and_then(|s| s.generated.content.as_deref()), Some(after));
    }
}

#[test]
fn grid_columns_ignore_the_content_of_items_with_an_explicit_minimum_width() {
    for (minimum, width) in [("100%", 400), ("0", 400), ("500px", 500), ("auto", 900)] {
        let mut view = WebView::new_headless(400, 300);
        view.set_html_no_js(&format!(
            "<style>body{{margin:0}} #grid{{display:grid;max-width:100%}} #grid>*{{min-width:{minimum}}}
            #clip{{overflow:hidden}} #cards{{display:flex}} #cards i{{flex:none;width:450px;height:20px}}
            </style><div id=grid><div id=item><div id=clip><div id=cards><i></i><i></i></div></div></div></div>"
        ));
        assert_eq!(rect(&view, "item").2, width, "{minimum}");
        assert_eq!(rect(&view, "clip").2, width, "{minimum}");
    }
}

#[test]
fn percentage_height_limits_need_a_container_of_known_height() {
    let mut view = WebView::new_headless(400, 300);
    view.set_html_no_js(
        r#"<style>html,body{margin:0;height:100%} main{position:relative;height:200px} #auto{height:auto}
        #dialog{position:absolute;display:flex;width:100%;min-height:100%;align-items:center}
        #dialog p{height:50px;margin:0} #dialog p,#least,#most{width:80px}
        #least{position:absolute;min-height:50%;padding:10px 0} #most{max-height:25%;overflow:hidden}
        #most i,#free i{display:block;height:90px} #free{max-height:10%;min-height:90%}
        </style><body><div id=dialog><p id=box></p></div><main><div id=least></div></main>
        <main><div id=most><i></i></div></main><div id=auto><div id=free><i></i></div></div></body>"#,
    );
    for (id, top, height) in [
        ("dialog", 0, 300), ("box", 125, 50), ("least", 0, 120), ("most", 200, 50), ("free", 400, 90),
    ] {
        let found = rect(&view, id);
        assert_eq!((found.1, found.3), (top, height), "{id}");
    }
}

#[test]
fn opposing_insets_provide_a_height_for_percentage_descendants() {
    let mut view = WebView::new_headless(900, 547);
    view.set_html_no_js(r#"<style>
        body { margin:0 }
        #stage { position:relative; height:378px }
        #layer { position:absolute; top:0; bottom:0; width:100% }
        #player, #screen { display:block; height:100% }
        #padded { position:absolute; top:10px; bottom:8px; padding:5px; margin:4px; width:100px }
        #child { height:50% }
    </style><div id="stage">
        <div id="layer"><custom-player id="player"><div id="screen"></div></custom-player></div>
        <div id="padded"><div id="child"></div></div>
    </div>"#);
    for id in ["layer", "player", "screen"] {
        assert_eq!(rect(&view, id).3, 378, "{id}");
    }
    assert_eq!(rect(&view, "padded").3, 352);
    assert_eq!(rect(&view, "child").3, 171);
}

#[test]
fn stretched_flex_item_lays_out_inset_descendants_with_final_height() {
    let mut view = WebView::new_headless(900, 547);
    view.set_html_no_js(r#"<style>
        body { margin:0 }
        #stage { display:flex; height:378px }
        #item { position:relative; flex:1 }
        #layer { position:absolute; top:0; bottom:0; width:100% }
        #player, #screen { display:block; height:100% }
    </style><div id="stage"><div id="item">
        <div id="layer"><custom-player id="player"><div id="screen"></div></custom-player></div>
    </div></div>"#);
    for id in ["item", "layer", "player", "screen"] {
        assert_eq!(rect(&view, id), (0, 0, 900, 378), "{id}");
    }
}

#[test]
fn body_recolor_updates_the_entire_viewport_beyond_short_content() {
    let mut page = WebView::new_headless(900, 547);
    page.set_html_no_js("<body style='background:#5b93ab'>Short page</body>");
    assert_eq!(page.bg_color_cached, 0xff5b93ab);
    page.execute_js(&["document.body.style.backgroundColor = '#b97a4e'".into()]);
    assert_eq!(page.bg_color_cached, 0xffb97a4e);
}

#[test]
fn row_flex_shrink_redistributes_space_after_minimum() {
    let mut view = WebView::new_headless(900, 547);
    view.set_html_no_js(
        r#"<style>
        body {margin:0} header {display:flex; padding:0 16px}
        #start {display:flex} #start span {width:169px; height:56px}
        #center {flex:0 1 732px; min-width:0}
        #end {flex:0 0 auto; min-width:225px}
        </style><body><header><div id="start"><span></span></div>
        <div id="center"></div><div id="end"></div></header></body>"#,
    );
    assert_eq!(rect(&view, "start").2, 169);
    assert_eq!(rect(&view, "center").2, 474);
    assert_eq!(rect(&view, "end").0, 659);
}

#[test]
fn stretched_row_item_resolves_percentage_height_children() {
    let mut view = WebView::new_headless(900, 547);
    view.set_html_no_js(
        r#"<style>
        body {margin:0} header {display:flex; height:40px}
        #wrapper {width:100%} #container {display:flex; height:100%}
        #content {height:24px}
        </style><body><header><div id="wrapper"><div id="container">
        <div id="content">A</div></div></div></header></body>"#,
    );
    assert_eq!(rect(&view, "wrapper").3, 40);
    assert_eq!(rect(&view, "container").3, 40);
    assert_eq!(rect(&view, "content").3, 24);
}

#[test]
fn row_flex_shrink_freezes_successive_minima_with_gaps() {
    let mut view = WebView::new_headless(900, 547);
    view.set_html_no_js(
        r#"<style>
        body {margin:0} header {display:flex; width:230px; gap:10px}
        header div {flex:0 1 100px}
        #first {min-width:100px} #second {min-width:60px}
        </style><body><header><div id="first"></div><div id="second"></div>
        <div id="last"></div></header></body>"#,
    );
    assert_eq!(rect(&view, "first").2, 100);
    assert_eq!(rect(&view, "second").2, 60);
    assert_eq!(rect(&view, "last").2, 50);
    assert_eq!(rect(&view, "last").0, 180);
}

#[test]
fn centered_flex_column_heading_uses_fit_width_for_line_alignment() {
    let mut view = WebView::new_headless(900, 547);
    view.set_html_no_js(
        r#"<style>
        body {margin:0} section {display:flex; width:616px; flex-direction:column;
            align-items:center; text-align:center}
        #fixed {width:180px} #stretch {align-self:stretch}
        </style><body><section><h2 id="title"><span>Heading</span></h2>
        <div id="fixed">Fixed</div><div id="stretch">Wide</div></section></body>"#,
    );
    for text in ["Heading", "Fixed", "Wide"] {
        let (x, _, w, _) = text_rect(view.layout_root_ref().unwrap(), text).unwrap();
        assert!((x + w / 2 - 308).abs() <= 1, "{text}: x={x}, w={w}");
    }
    assert_eq!(rect(&view, "fixed").2, 180);
    assert_eq!(rect(&view, "stretch").2, 616);
}

#[test]
fn absolute_shrink_to_fit_reserves_outer_margins_for_flex_badge() {
    let mut view = WebView::new_headless(900, 547);
    view.set_html_no_js(
        r#"<style>
        body {margin:0} section {position:relative; width:382px; height:214px; overflow:hidden}
        #badge {position:absolute; display:flex; right:0; bottom:0; margin:8px}
        #time {margin-left:4px; padding:0 4px; font-size:12px; line-height:20px; white-space:nowrap}
        </style><body><section><div><div id="badge"><div id="time">10:35</div></div></div></section></body>"#,
    );
    let (x, _, w, _) = rect(&view, "badge");
    let (tx, _, tw, _) = text_rect(view.layout_root_ref().unwrap(), "10:35").unwrap();
    assert_eq!(x + w, 374);
    assert_eq!(x + 8, tx);
    assert_eq!(tx + tw + 4, 374);
}

#[test]
fn nowrap_inline_block_overflows_clipped_row_without_wrapping_its_items() {
    let mut view = WebView::new_headless(900, 547);
    view.set_html_no_js(
        r#"<style>
        body {margin:0} header {display:flex; width:420px; height:56px; align-items:center}
        #bar {flex:1; min-width:0; overflow:hidden}
        #strip {display:inline-block; white-space:nowrap; overflow:hidden}
        #strip span {display:inline-flex; margin:8px 8px 8px 0; width:100px; height:32px}
        #other {width:160px; height:40px}
        </style><body><header><div id="bar"><div id="strip"><span id="one"></span><span></span><span id="last"></span></div></div><div id="other"></div></header></body>"#,
    );
    assert_eq!(rect(&view, "bar").2, 260);
    assert_eq!(rect(&view, "one").1, rect(&view, "last").1);
    assert_eq!(rect(&view, "strip").2, 324);
    assert_eq!(rect(&view, "other").1, 8);
}

#[test]
fn flex_row_reserves_generated_text_and_its_inline_margins() {
    let mut view = WebView::new_headless(900, 547);
    view.set_html_no_js(
        r#"<style>
        body {margin:0} section {display:flex; font-size:12px; line-height:18px}
        #age::before {content:"•"; margin:0 4px}
        #age::after {content:"!"; margin-left:3px}
        </style><body><section><span>Views</span><span id="age">vor 11 Jahren</span></section></body>"#,
    );
    let root = view.layout_root_ref().unwrap();
    let (left, _, width, height) = rect(&view, "age");
    let (bullet, _, bw, _) = text_rect(root, "•").unwrap();
    let (first, _, lw, _) = text_rect(root, "vor 11 Jahren").unwrap();
    let last = first;
    let (end, _, ew, _) = text_rect(root, "!").unwrap();
    assert_eq!(bullet - left, 4);
    assert_eq!(first - bullet - bw, 4);
    assert_eq!(end - last - lw, 3);
    assert_eq!(end + ew, left + width);
    assert_eq!(height, 18);
}

#[test]
fn absolute_flex_child_sizes_to_contents_before_right_alignment() {
    let mut view = WebView::new_headless(900, 547);
    view.set_html_no_js(
        r#"<style>
        body {margin:0} section {position:relative;display:flex;width:333px;height:48px}
        #arrow {position:absolute;display:flex;right:0;height:100%;justify-content:center}
        #button {display:flex;flex-direction:column;width:48px}
        </style><body><section><div id="arrow"><div id="button"></div></div></section></body>"#,
    );
    let (x, _, width, _) = rect(&view, "arrow");
    assert_eq!((x, width), (285, 48));
    assert_eq!(rect(&view, "button").0, x);
}

#[test]
fn translated_inline_block_preserves_its_normal_flow_advance() {
    let mut view = WebView::new_headless(900, 547);
    view.set_html_no_js(
        r#"<style>
        body {margin:0} span {display:inline-block; width:160px; height:40px}
        #strip {transform:translateX(-50%); margin-left:8px}
        </style><body><span id="strip"></span><span id="next"></span></body>"#,
    );
    assert_eq!(rect(&view, "strip").0, -72);
    assert_eq!(rect(&view, "next").0, 168);
}

#[test]
fn dynamic_elements_keep_scripted_translations_and_zero_opacity() {
    let mut view = WebView::new_headless(900, 547);
    view.set_html_no_js(
        "<style>body{margin:0} div{display:inline-block;width:486px;height:48px}</style><body></body>",
    );
    view.execute_js(&[String::from(
        "var strip=document.createElement('div'); strip.id='strip';
         strip.style.transform='translateX(-20px)';
         strip.style.opacity='0'; document.body.appendChild(strip);",
    )]);
    assert_eq!(rect(&view, "strip").0, -20);
    let dom = view.dom().unwrap();
    let node = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some("strip")).unwrap();
    assert!(dom.attr(node, "style").unwrap().replace(' ', "").contains("opacity:0"));
    view.execute_js(&[String::from("strip.style.transform='translateX(-153px)';")]);
    assert_eq!(rect(&view, "strip").0, -153);
}

#[test]
fn linear_masks_follow_css_angles_and_pixel_stops_on_the_full_box() {
    let mut view = WebView::new_headless(333, 160);
    view.set_html_no_js(
        r#"<style>body{margin:0}div{background:black;height:48px}
        #right{mask-image:linear-gradient(270deg,transparent 0px, transparent 51px, black 77px, black)}
        #left{-webkit-mask-image:linear-gradient(to right,transparent 51px,black 77px)}
        #down{mask-image:linear-gradient(transparent 8px,black 24px)}
        </style><body><div id="right"></div><div id="left"></div><div id="down"></div></body>"#,
    );
    let mut pixels = vec![0; 333 * 160];
    view.snapshot_viewport_pixels(&mut pixels, 333, 160, 0);
    let sample = |x: usize, y: usize| pixels[y * 333 + x] & 255;
    for y in [2, 45] {
        assert_eq!(sample(10, y), 0);
        assert_eq!(sample(320, y), 255);
        assert!((117..=138).contains(&sample(269, y)));
        assert_eq!(sample(10, y + 48), 255);
        assert_eq!(sample(320, y + 48), 0);
    }
    for x in [2, 330] {
        assert_eq!(sample(x, 100), 255);
        assert_eq!(sample(x, 130), 0);
    }
}

#[test]
fn svg_percentage_dimensions_preserve_viewbox_ratio() {
    let mut view = WebView::new_headless(400, 200);
    view.set_html_no_js(r#"<style>div {width:68px;height:48px}</style>
        <div><svg id="inline" width="100%" height="100%" viewBox="0 0 68 48"></svg></div>
        <div><svg id="block" style="display:block" width="100%" height="100%" viewBox="0 0 68 48"></svg></div>
        <div><svg id="fixed" width="36" height="22" viewBox="0 0 68 48"></svg></div>"#);
    for id in ["inline", "block"] {
        let (_, _, w, h) = rect(&view, id);
        assert_eq!((w, h), (68, 48), "{id}");
    }
    let (_, _, w, h) = rect(&view, "fixed");
    assert_eq!((w, h), (36, 22));
}

#[test]
fn grid_divider_uses_logical_size_and_final_track_height() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_no_js(
        r#"<style>body{margin:0}section{display:grid;grid-template-columns:40px 20px;
        align-items:center}#label{height:32px}#divider{border:none;border-width:1px;
        inline-size:1px;block-size:75%}</style>
        <body><section><div id="label"></div><div id="divider"></div></section></body>"#,
    );
    assert_eq!(rect(&view, "divider"), (40, 4, 1, 24));
}

#[test]
fn logical_sizes_follow_vertical_axes_and_physical_overrides() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_no_js(
        r#"<style>body{margin:0}section{inline-size:60px;block-size:40px;writing-mode:vertical-rl}
        #item{block-size:20px;inline-size:10px;height:12px}</style>
        <body><section id="box"><div id="item"></div></section></body>"#,
    );
    let (_, _, w, h) = rect(&view, "box");
    assert_eq!((w, h), (40, 60));
    let (_, _, w, h) = rect(&view, "item");
    assert_eq!((w, h), (20, 12));
}

#[test]
fn implicit_grid_tracks_share_only_surplus_after_intrinsic_sizing() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_no_js(
        r#"<style>body{margin:0}section{display:grid;grid-auto-flow:column;width:400px;
        gap:calc(10px - 5px)}div{height:20px}</style>
        <section><div style="width:160px"></div><div id="line" style="width:1px"></div>
        <div id="action" style="width:64px"></div></section>"#,
    );
    assert_eq!(rect(&view, "line"), (220, 0, 1, 20));
    assert_eq!(rect(&view, "action"), (281, 0, 64, 20));
}

#[test]
fn flex_gap_preserves_nested_math_in_two_value_shorthand() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_no_js(
        r#"<style>body{margin:0}section{display:flex;--extra:11px;
        gap:calc(6px + 1px) calc(8px + var(--extra) - 6px)}div{width:18px;height:18px}</style>
        <section><div></div><div id="label"></div></section>"#,
    );
    assert_eq!(rect(&view, "label"), (31, 0, 18, 18));
}

#[test]
fn narrow_auto_grid_wraps_text_before_displacing_fixed_action() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_no_js(
        r#"<style>body{margin:0}section{display:grid;grid-auto-flow:column;width:128px}
        #action{width:24px;height:20px}</style>
        <section><div>one two three four five six seven eight nine ten</div>
        <div id="action"></div></section>"#,
    );
    assert_eq!(rect(&view, "action"), (104, 0, 24, 20));
}

#[test]
fn explicit_grid_start_keeps_auto_tracks_at_content_width() {
    for align in ["start", "flex-start", "left"] {
        let mut view = WebView::new_headless(640, 480);
        view.set_html_no_js(&format!(
            r#"<section style="display:grid;grid-auto-flow:column;width:400px;gap:5px;justify-content:{align}">
            <div id="a" style="width:160px"></div><div id="b" style="width:1px"></div>
            <div id="c" style="width:64px"></div></section>"#
        ));
        assert_eq!(rect(&view, "b").0 - rect(&view, "a").0, 165);
        assert_eq!(rect(&view, "c").0 - rect(&view, "a").0, 171);
    }
}

#[test]
fn padded_flex_icon_reserves_outer_width_before_label() {
    for (size, expected) in [
        ("width:18px", 51),
        ("flex-basis:18px", 51),
        ("width:9%", 51),
        ("width:44px;box-sizing:border-box", 51),
        ("width:40px;max-width:18px", 51),
    ] {
        let mut view = WebView::new_headless(640, 480);
        view.set_html_no_js(&format!(
            r#"<section style="display:flex;width:200px"><svg id="icon" width="18" height="18"
            style="padding:0 12px 0 14px;margin-right:7px;{size}"></svg>
            <span id="label">Todo List</span></section>"#
        ));
        assert_eq!(rect(&view, "label").0 - rect(&view, "icon").0, expected, "{size}");
    }
}

#[test]
fn stretched_flex_field_centers_the_editor_in_its_final_height() {
    let mut view = WebView::new_headless(900, 547);
    view.set_html_no_js(
        r#"<style>body{margin:0}form{width:400px;height:52px;display:inline-flex;align-items:center}
        .field{align-self:stretch;flex:1}
        .field:has(>input){display:flex;align-items:center}
        input{width:100%;height:24px;box-sizing:border-box;padding:12px 10px 12px 16px}
        </style><form><div class="field" id="field"><input id="query" type="search"></div></form>"#,
    );
    let (_, y, _, h) = rect(&view, "field");
    let (_, input_y, _, input_h) = rect(&view, "query");
    // Padding and border need 28 px, more than the specified height.
    assert_eq!((h, input_h), (52, 28));
    assert_eq!(input_y - y, 12);
}

#[test]
fn search_input_respects_border_box_and_icon_space() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_no_js(
        r#"<style>section{display:flex}input{width:180px;block-size:32px;
        padding:5px 11px 8px 35px;border:1px solid;appearance:none}
        #search{box-sizing:border-box}#plain{box-sizing:content-box}</style>
        <section><input id="search" type="search"><input id="plain"></section>"#,
    );
    assert_eq!(rect(&view, "search").3, 32);
    assert_eq!(rect(&view, "plain").3, 47);
    let mut bx = LayoutBox::new(None, crate::layout::BoxType::Block);
    bx.width = 180;
    bx.appearance_none = true;
    bx.padding.left = 35;
    bx.padding.right = 11;
    bx.border_left_width = 1;
    bx.border_right_width = 1;
    assert_eq!(bx.text_editor_bounds(0), (28, 148));
}

#[test]
fn large_theme_keeps_cascade_and_nearest_custom_property() {
    // Five more declarations below, including two overrides of token7.
    for count in [26, 27, 31, 32, 96, 512] {
        let mut view = WebView::new_headless(640, 480);
        let mut tokens = String::new();
        for n in (0..count).rev() {
            tokens.push_str(&format!("--token{n}:{}px;", n + 1));
        }
        view.set_html_no_js(&format!(
            r#"<style>body{{{tokens}--token7:29px;--token7:41px;--Token7:33px;
            --size:28px!important;--size:7px}}body{{--size:2px;--token3:19px}}
            section{{--token9:17px}}
            #case{{width:var(--Token7);height:var(--size)}}
            #later{{width:var(--token3);height:var(--token7)}}
            #item{{width:var(--token7);height:var(--token9)}}
            #other{{width:var(--token0);height:var(--absent, 12px)}}</style>
            <body><section><div id="item"></div><div id="other"></div>
            <div id="case"></div><div id="later"></div></section></body>"#
        ));
        let (_, _, w, h) = rect(&view, "item");
        assert_eq!((w, h), (41, 17));
        let (_, _, w, h) = rect(&view, "other");
        assert_eq!((w, h), (1, 12));
        let (_, _, w, h) = rect(&view, "case");
        assert_eq!((w, h), (33, 28));
        let (_, _, w, h) = rect(&view, "later");
        assert_eq!((w, h), (19, 41));
    }
}

#[test]
fn link_hit_follows_the_topmost_node_including_padding_and_children() {
    let mut view = WebView::new_headless(400, 300);
    view.set_html_no_js(r#"<style>
        body { margin:0 }
        a { display:block; width:240px; height:100px; padding:10px }
        span { display:block; width:80px; height:40px }
        aside { position:absolute; left:0; top:0; width:50px; height:100px; z-index:5 }
    </style>
    <a href="/detail"><span>Details</span></a><aside>Dialog</aside>"#);
    assert_eq!(view.hit_test_link_viewport(254, 113, 0), Some("/detail"));
    assert_eq!(view.hit_test_link_viewport(64, 42, 0), Some("/detail"));
    assert_eq!(view.hit_test_link_viewport(64, 9, 100), Some("/detail"));
    assert_eq!(view.hit_test_link_viewport(260, 100, 0), None);
    assert_eq!(view.hit_test_link_viewport(20, 15, 0), None);
}

#[test]
fn closing_an_overlay_does_not_transfer_its_click_to_a_link() {
    let mut view = WebView::new_headless(400, 300);
    view.set_html(r#"<style>
        body { margin:0 }
        a,aside { position:absolute; left:0; top:0; width:160px; height:40px }
        aside { z-index:5 }
    </style>
    <a href="/detail">Details</a><aside id="prompt">Close</aside>
    <script>
      const promptBox = document.getElementById("prompt");
      promptBox.addEventListener("click", () => { promptBox.style.display = "none"; });
    </script>"#);
    view.mouse_button_click_target(12, 8, 0, true);
    let target = view.mouse_button_click_target(12, 8, 0, false).unwrap();
    assert!(view.dispatch_click(Some(target), 12, 8, 0));
    assert_eq!(view.link_url_for_node(target), None);
    assert_eq!(view.hit_test_link_viewport(12, 8, 0), Some("/detail"));
}

#[test]
fn block_buttons_center_icons_unless_author_alignment_overrides() {
    let mut view = WebView::new_headless(900, 547);
    view.set_html_no_js(r#"<style>
        body { margin:0 }
        button { display:block; width:64px; height:40px; padding:0; border:1px solid; text-align:center }
        span { display:inline-flex; width:24px; height:24px; vertical-align:middle }
        #start { align-content:start }
    </style>
    <button><span id="icon"></span></button>
    <button id="start"><span id="second"></span></button>"#);
    assert_eq!(rect(&view, "icon"), (20, 8, 24, 24));
    assert_eq!(rect(&view, "second"), (20, 41, 24, 24));
}

#[test]
fn body_inherits_root_font_size_until_author_override() {
    for (style, expected) in [("", 16), ("html{font-size:10px}", 10),
                              ("html{font-size:10px}body{font-size:14px}", 14)] {
        let mut view = WebView::new_headless(900, 547);
        view.set_html_no_js(&alloc::format!(
            "<!doctype html><style>{style}</style><body><header><span id='code'>DE</span></header></body>"
        ));
        let dom = view.dom().unwrap();
        let code = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some("code")).unwrap();
        assert_eq!(view.resolved_style_ref(code).unwrap().font_size.px(), expected, "{style}");
    }
}

#[test]
fn stretched_toolbar_buttons_center_the_icon_in_the_final_height() {
    let mut view = WebView::new_headless(900, 547);
    view.set_html_no_js(r#"<style>
        body { margin:0 }
        div { display:flex; height:40px }
        button { width:64px; padding:0; border:1px solid; text-align:center }
        span { display:inline-flex; width:24px; height:24px; vertical-align:middle }
    </style>
    <div><button id="button"><span id="icon"></span></button></div>"#);
    assert_eq!(rect(&view, "button"), (0, 0, 64, 40));
    assert_eq!(rect(&view, "icon"), (20, 8, 24, 24));
}

#[test]
fn inline_input_advances_by_its_margin_box_and_keeps_border_geometry() {
    let mut view = WebView::new_headless(900, 500);
    view.set_html_no_js(r#"<style>
        body { margin:0 }
        form { width:570px; line-height:20px; }
        input { display:inline-block; box-sizing:border-box; width:454px; height:44px;
                vertical-align:top; margin:1px 6px 1px -15px }
        i { display:inline-block; width:40px; height:40px; margin:3px 4px 3px 3px; vertical-align:top }
        b { display:inline-block; width:76px; height:40px; vertical-align:top }
    </style><body><form id="form"><i></i><input id="q"><b id="icon"></b></form>"#);
    assert_eq!(rect(&view, "q"), (32, 1, 454, 44));
    assert_eq!(rect(&view, "icon"), (492, 0, 76, 40));
    assert_eq!(rect(&view, "form"), (0, 0, 570, 46));
}

#[test]
fn transparent_submit_with_indented_label_leaves_underlying_icon_visible() {
    let mut view = WebView::new_headless(300, 180);
    view.set_html_no_js(r#"<style>
        body { margin:0; background:#123456 }
        input { width:48px; height:40px; border:none; background:transparent; text-indent:-99em }
        #block { display:block }
    </style><body><input id="inline" type="submit" value="Search"><input id="block" type="submit" value="Search"></body>"#);
    let mut pixels = vec![0; 300 * 180];
    view.snapshot_viewport_pixels(&mut pixels, 300, 180, 0);
    for id in ["inline", "block"] {
        let (x, y, w, h) = rect(&view, id);
        assert!(w >= 48 && h >= 40);
        for row in y..y+h {
            for col in x..x+w {
                assert_eq!(pixels[(row * 300 + col) as usize], 0xff123456, "{id} ({col},{row})");
            }
        }
    }
}

#[test]
fn intrinsic_sprite_offsets_crop_the_source_without_moving_the_clip() {
    let mut view = WebView::new_headless(300, 180);
    view.set_html_no_js(r#"<style>
        body { margin:0; background:#123456 }
        div { width:8px; height:8px; background-image:url(sheet); background-position:-24px 0 }
        #second { background-position-y:-16px }
        #third { background-position-x:100%; background-position-y:bottom }
        #fourth { transform:scale(.5) }
    </style><div></div><div id="second"></div><div id="third"></div><div id="fourth"></div>"#);
    let mut sheet = vec![0xffff0000; 40 * 24];
    for y in 0..8 {
        for x in 0..8 {
            sheet[y * 40 + 24 + x] = 0xff00ff00;
            sheet[(16 + y) * 40 + 24 + x] = 0xff0000ff;
            sheet[(16 + y) * 40 + 32 + x] = 0xffffcc00;
        }
    }
    view.add_image("sheet", sheet, 40, 24);
    view.relayout();
    let mut pixels = vec![0; 300 * 180];
    view.snapshot_viewport_pixels(&mut pixels, 300, 180, 0);
    for (row, color) in [0xff00ff00, 0xff0000ff, 0xffffcc00].into_iter().enumerate() {
        assert_eq!(pixels[(row * 8 + 4) * 300 + 4], color, "row {row}");
        assert_eq!(pixels[(row * 8 + 4) * 300 + 9], 0xff123456);
    }
    assert_eq!(pixels[28 * 300 + 4], 0xff00ff00);
    assert_eq!(pixels[28 * 300 + 6], 0xff123456);
}

#[test]
fn floated_headline_keeps_summary_below_the_headings_escaping_float() {
    let mut page = WebView::new_headless(886, 547);
    page.set_html_no_js(r#"<style>body,h3,p{margin:0}
        article{float:left;width:846px}
        h3{font:10px/10px Arial}
        #label{display:inline-block;height:20px;margin-bottom:6px}
        #title{float:left;width:100%;display:-webkit-box;overflow:hidden;
            -webkit-box-orient:vertical;-webkit-line-clamp:4;font:30px/36px Arial;margin-bottom:10px}
        #body{float:left;width:100%;font:18px/24px Arial}
        </style><article><h3 id=heading><span id=label>News</span>
        <span id=title>Headline with <span>multiple parts</span></span></h3>
        <p id=body>Story summary</p></article>"#);
    let (_, top, width, height) = rect(&page, "title");
    assert_eq!(width, 846);
    assert_eq!(height, 36);
    assert!(top >= rect(&page, "heading").3);
    assert_eq!(rect(&page, "body").1, top + height + 10);
}

#[test]
fn nested_float_reserves_only_its_margin_box_in_parent_flow() {
    for direction in ["left", "right"] {
        let mut page = WebView::new_headless(440, 300);
        page.set_html_no_js(&format!(r#"<style>body{{margin:0}}section{{display:flow-root;padding:0 20px}}
            #wrap{{padding:8px 10px 0}}
            #item{{float:{direction};width:120px;height:40px;margin:0 5px 7px}}
            #adjacent{{float:{direction};width:240px;height:30px}}
            #next{{clear:{direction};height:12px}}
            </style><section><div id=wrap><div><div id=item></div></div></div>
            <div id=adjacent></div><div id=next></div></section>"#));
        let x = if direction == "left" { 160 } else { 40 };
        assert_eq!(rect(&page, "adjacent"), (x, 8, 240, 30));
        assert_eq!(rect(&page, "next").1, 55);
    }
}

#[test]
fn float_placement_skips_tall_exclusions_and_allows_oversized_content() {
    let mut page = WebView::new_headless(400, 200);
    page.set_html_no_js(r#"<style>body{margin:0}section{display:flow-root}
        #tall{float:left;width:100%;height:14000px}
        #wide{float:left;width:400px;margin-right:50px;height:12px}
        </style><section><div><div id=tall></div></div><div id=wide></div></section>"#);
    assert_eq!(rect(&page, "wide"), (0, 14000, 400, 12));
}

#[test]
fn late_carousel_in_the_styled_prefix_does_not_wait_for_scroll() {
    let mut view = WebView::new_headless(400, 300);
    view.set_html_no_js(&format!(
        "<style>body{{margin:0}}p{{height:10px;margin:0}}.slide{{width:140px;height:80px}}</style><body><div id='mount'></div>{}</body>",
        "<p></p>".repeat(2400)
    ));
    let budget = view.deferred_style_node_budget;
    assert!(budget > 0 && budget < view.dom().unwrap().nodes.len());
    view.execute_js(&[String::from(r#"
        const track = document.createElement('div');
        const slide = document.createElement('div');
        slide.className = 'slide';
        slide.id = 'slide';
        track.appendChild(slide);
        document.body.appendChild(document.createElement('script'));
    "#)]);
    // Only the first picture styles a part of the page.
    assert_eq!(view.deferred_style_node_budget, view.dom().unwrap().nodes.len());
    view.execute_js(&[String::from("document.getElementById('mount').appendChild(track);")]);
    assert_eq!(rect(&view, "slide"), (0, 0, 140, 80));
    assert!(view.deferred_full_layout_pending, "offscreen layout remains budgeted");
}

#[test]
fn new_markup_in_the_styled_prefix_gets_its_styles_immediately() {
    let mut view = WebView::new_headless(400, 300);
    view.set_html_no_js(&format!(
        "<style>body{{margin:0}}p{{height:10px;margin:0}}#new{{width:40px;height:12px}}</style><body><div id='mount'></div>{}</body>",
        "<p></p>".repeat(2400)
    ));
    view.execute_js(&[String::from("document.getElementById('mount').innerHTML = '<div id=new></div>';")]);
    assert_eq!(rect(&view, "new"), (0, 0, 40, 12));
}

#[test]
fn carousel_control_percentage_margin_overrides_calc_and_tracks_inline_size() {
    let mut view = WebView::new_headless(400, 300);
    view.set_html_no_js(r#"
        <style>
          body {margin:0}
          #track {position:relative;width:320px;height:120px}
          #prev {position:absolute;top:0;left:0;display:flex;width:24px;height:24px;
                 margin-top:calc(25% - 5px);margin-top:12.5%}
          #next {position:absolute;top:0;right:0;width:24px;height:24px;margin:12.5% 5%}
        </style>
        <div id="track"><div id="prev"></div><div id="next"></div></div>
    "#);
    assert_eq!(rect(&view, "prev"), (0, 40, 24, 24));
    assert_eq!(rect(&view, "next"), (280, 40, 24, 24));
}

#[test]
fn explicit_position_inheritance_in_a_script_built_subtree_respects_cascade() {
    let mut view = WebView::new_headless(400, 300);
    view.set_html_no_js(r#"
        <style>
          body {margin:0}
          .tray {position:relative;width:320px}
          .strip {height:140px}
          .pager {position:absolute;top:0;position:inherit;height:24px;margin-top:12px}
          .override {position:absolute;top:10px}
        </style><body></body>
    "#);
    view.execute_js(&[String::from(r#"
        const pager = document.createElement('div'), override = document.createElement('div');
        const strip = document.createElement('div'), tray = document.createElement('div');
        strip.className = 'strip'; tray.className = 'tray';
        pager.id = 'pager'; pager.className = 'pager';
        override.id = 'override'; override.className = 'pager override';
        tray.appendChild(strip); tray.appendChild(pager); tray.appendChild(override);
        document.body.appendChild(tray);
    "#)]);
    assert_eq!(rect(&view, "pager").1, 152);
    assert_eq!(rect(&view, "override").1, 22);
}

#[test]
fn position_only_background_clears_the_previous_poster_layer() {
    use crate::style::{BackgroundImageVal, BackgroundRepeatVal, BackgroundSizeVal};
    let mut view = WebView::new_headless(400, 300);
    view.set_html_no_js(r#"
        <style>
          .frame {background-color:#162034;background-image:url(placeholder.png);
                  background-size:cover;background-repeat:no-repeat;background-position:center}
          .ready .frame {background:0 0}
          #shifted {background:25% 10px}
          #longhand {background-position:0 0}
        </style>
        <div class="ready"><div id="poster" class="frame"></div></div>
        <div id="shifted" class="frame"></div><div id="longhand" class="frame"></div>
    "#);
    let dom = view.dom().unwrap();
    let style = |id| {
        let n = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some(id)).unwrap();
        view.resolved_style_ref(n).unwrap()
    };
    let poster = style("poster");
    assert_eq!(poster.background_color, 0);
    assert!(matches!(poster.backdrop.background_image, BackgroundImageVal::None));
    assert!(matches!(poster.backdrop.background_size, BackgroundSizeVal::Auto));
    assert!(matches!(poster.backdrop.background_repeat, BackgroundRepeatVal::Repeat));
    assert_eq!((poster.backdrop.background_position_x, poster.backdrop.background_position_y), (0, 0));
    let shifted = style("shifted");
    assert_eq!(shifted.background_color, 0);
    assert_eq!((shifted.backdrop.background_position_x, shifted.backdrop.background_position_y), (2500, 10));
    assert_eq!(style("longhand").background_color, 0xff162034);
}

#[test]
fn logical_selector_lists_keep_combinators_and_argument_specificity() {
    let mut view = WebView::new_headless(900, 547);
    view.set_html_no_js(r#"<style>
        .icon { display:block; width:10px; height:10px }
        :is(.row .prev,.row~.prev,.row.rtl .next,.row.rtl~.next) .icon { width:20px }
        .icon:not(.prev > .icon) { height:15px }
        :where(#back) { height:30px }
        :is(#unknown,.next > .icon) { height:22px }
        .next .icon { height:16px }
        </style><body>
        <section class=row>
          <div class=prev><i class=icon id=back></i></div>
          <div class=next><i class=icon id=forward></i></div>
        </section>
        <div class=prev><i class=icon id=sibling></i></div>
        <section class="row rtl"><div class=next><i class=icon id=rtl></i></div></section>
        </body>"#);
    for (name, width, height) in [("back",20,10), ("forward",10,22), ("sibling",20,10), ("rtl",20,22)] {
        let (_,_,w,h) = rect(&view, name);
        assert_eq!((w,h), (width,height), "{name}");
    }
}

#[test]
fn absolute_video_paints_the_final_positioned_content_box() {
    let mut view = WebView::new_headless(350, 240);
    view.set_html_no_js(r#"<style>
        body { margin:0 }
        #stage { position:relative; width:320px; height:180px }
        #measure { width:72px; height:40px }
        video { position:absolute; top:0; left:0; display:block; object-fit:contain;
                width:100%;height:100%; padding:2px; border:2px solid red }
    </style><div id=stage><div id=measure><video id=film></video></div></div>"#);
    let dom = view.dom().unwrap();
    let node = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some("film")).unwrap();
    assert_eq!(rect(&view, "film"), (0, 0, 328, 188));
    let mut frame = vec![0xff00ff00; 480 * 270];
    let mut pixels = vec![0; 350 * 240];
    view.render_viewport_at(0);
    view.present_video_frame(node, false, &mut frame, 480, 270);
    view.snapshot_viewport_pixels(&mut pixels, 350, 240, 0);
    for (x, y) in [(5, 5), (322, 182), (164, 94)] {
        assert_eq!(pixels[y * 350 + x], 0xff00ff00, "pixel {x},{y}");
    }
    assert_eq!(pixels[326 + 350 * 90], 0xffff0000);
}

#[test]
fn absolute_and_fixed_auto_insets_add_own_margin_once() {
    let mut view = WebView::new_headless(886, 547);
    view.set_html_no_js(r#"<style>body{margin:0} main{position:relative;padding-top:5px}
        header{position:fixed;display:flex;margin:10px 0;height:20px;left:0}
        #before{height:20px;margin:0 0 6px}
        aside{position:absolute;height:8px;left:0}
        #pos{margin-top:12px}#neg{margin-top:-4px}#explicit{top:3px;margin-top:8px}
    </style><main><header id=bar></header><div id=before></div><aside id=pos></aside>
        <aside id=neg></aside><aside id=explicit></aside></main>"#);
    assert_eq!(rect(&view, "bar").1, 15);
    assert_eq!(rect(&view, "before").1, 5);
    assert_eq!(rect(&view, "pos").1, 43);
    assert_eq!(rect(&view, "neg").1, 27);
    assert_eq!(rect(&view, "explicit").1, 11);
}

#[test]
fn computed_control_visibility_matches_carousel_hover_across_worker_handoff() {
    let mut page = WebView::new_headless(400, 300);
    page.set_html_no_js(r#"<style>
        .tray {position:relative;width:400px;height:120px}
        .arrow {position:absolute;opacity:0;pointer-events:none}
        .tray:hover .arrow:not(.disabled) {opacity:1;pointer-events:auto}
        .hidden {visibility:hidden;opacity:.5}
    </style><div class="tray" id="tray"><span class="arrow disabled" id="prev"></span>
        <span class="arrow" id="next"></span><span class="hidden" id="label"></span></div>"#);
    let dom = page.dom().unwrap();
    let tray = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some("tray")).unwrap();
    page.set_hovered_node(Some(tray));
    let mut worker = page.take_js_execution_state().unwrap();
    worker.execute_script_source(String::from(r#"
        for (const id of ["prev","next","label"]) {
            const s = getComputedStyle(document.getElementById(id));
            console.log(s.position, s.opacity, s.getPropertyValue("pointer-events"), s.visibility);
        }
    "#));
    page.finish_js_execution_state(worker);
    assert_eq!(page.js_console().join(" "),
        "absolute 0 none visible absolute 1 auto visible static 0.5 auto hidden");
}

fn grid_view(container: &str, items: &str) -> WebView {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_no_js(&format!(
        "<style>body{{margin:0}}section{{display:grid;width:400px;{container}}}div{{height:20px}}</style>\
         <body><section id=\"grid\">{items}</section></body>"
    ));
    view
}

#[test]
fn grid_lines_are_found_by_name_and_from_the_end() {
    let view = grid_view(
        "grid-template-columns:[full-start] 20px [main-start] minmax(0,300px) [main-end] 20px [full-end]",
        r#"<div id="full" style="grid-column:full"></div><div id="main" style="grid-column:main"></div>
        <div id="all" style="grid-column:1/-1"></div><div id="last" style="grid-column:-2"></div>
        <div id="span" style="grid-column:main-start/span 2"></div>"#,
    );
    assert_eq!(rect(&view, "full"), (0, 0, 340, 20));
    assert_eq!(rect(&view, "main"), (20, 20, 300, 20));
    assert_eq!(rect(&view, "all"), (0, 40, 340, 20));
    assert_eq!(rect(&view, "last"), (320, 60, 20, 20));
    assert_eq!(rect(&view, "span"), (20, 80, 320, 20));
}

#[test]
fn grid_repeats_mix_with_other_tracks() {
    let items = r#"<div id="a"></div><div id="b"></div><div id="c"></div><div id="d"></div>"#;
    let view = grid_view("grid-template-columns:40px repeat(2,1fr 2fr)", items);
    assert_eq!(rect(&view, "b"), (40, 0, 60, 20));
    assert_eq!(rect(&view, "c"), (100, 0, 120, 20));
    let view = grid_view("grid-template-columns:repeat(auto-fill,minmax(90px,1fr))", items);
    assert_eq!(rect(&view, "d"), (300, 0, 100, 20));
    let view = grid_view("grid-template-columns:repeat(auto-fit,minmax(60px,1fr))", items);
    assert_eq!(rect(&view, "d"), (300, 0, 100, 20));
}

#[test]
fn grid_shorthand_sets_areas_and_flow() {
    let view = grid_view(
        "grid:'h h' 30px 'n c' auto / 100px 1fr",
        r#"<div id="c" style="grid-area:c"></div><div id="n" style="grid-area:n"></div><div id="h" style="grid-area:h"></div>"#,
    );
    assert_eq!(rect(&view, "h"), (0, 0, 400, 20));
    assert_eq!(rect(&view, "n"), (0, 30, 100, 20));
    assert_eq!(rect(&view, "c"), (100, 30, 300, 20));
    let view = grid_view("grid:20px 20px / auto-flow 50px", r#"<div></div><div></div><div id="c"></div>"#);
    assert_eq!(rect(&view, "c"), (50, 0, 50, 20));
}

#[test]
fn grid_items_follow_order_density_and_margins() {
    let view = grid_view(
        "grid-template-columns:repeat(3,100px);grid-auto-flow:dense",
        r#"<div id="wide" style="grid-column:span 2"></div><div id="wider" style="grid-column:span 3"></div>
        <div id="gap"></div><div id="first" style="order:-1;margin:5px;position:relative;left:7px"></div>"#,
    );
    assert_eq!(rect(&view, "first"), (12, 5, 90, 20));
    assert_eq!(rect(&view, "wide"), (100, 0, 200, 20));
    assert_eq!(rect(&view, "wider"), (0, 30, 300, 20));
    assert_eq!(rect(&view, "gap"), (0, 50, 100, 20));
}

#[test]
fn grid_rows_share_a_definite_height() {
    let view = grid_view(
        "height:120px;grid-template-rows:1fr 2fr;grid-template-columns:1fr 1fr",
        r#"<div id="a" style="height:auto"></div><div id="b" style="align-self:end"></div>
        <div id="c" style="height:50%"></div><div id="d" style="justify-self:center;width:40px"></div>"#,
    );
    assert_eq!(rect(&view, "a"), (0, 0, 200, 40));
    assert_eq!(rect(&view, "b"), (200, 20, 200, 20));
    assert_eq!(rect(&view, "c"), (0, 40, 200, 40));
    assert_eq!(rect(&view, "d"), (280, 40, 40, 20));
}

#[test]
fn intrinsic_grids_are_as_wide_as_their_tracks() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_no_js(
        r#"<style>body{margin:0}section{display:inline-grid;grid-template-columns:auto auto;gap:10px}div{height:20px}</style>
        <body><section id="grid"><div style="width:30px"></div><div style="width:50px"></div>
        <div id="span" style="grid-column:span 2;width:110px"></div></section></body>"#,
    );
    assert_eq!(rect(&view, "grid").2, 110);
}

#[test]
fn flex_items_keep_their_content_and_share_the_rest() {
    let mut view = WebView::new_headless(600, 400);
    view.set_html_no_js(r#"<!doctype html><style>body{margin:0}i{display:block}.r{display:flex;width:400px}
        .c{display:flex;flex-direction:column}</style>
        <div class=c id=c1><p style="flex:1;margin:0" id=a><i style="height:60px"></i></p></div>
        <div class=c><p style="flex:1;margin:0;overflow:hidden" id=b><i style="height:30px"></i></p></div>
        <div class=r><p style="flex:1" id=c><i style="width:300px"></i></p><p style="flex:1" id=d></p></div>
        <div class=r><p style="flex:1 1 0;max-width:50px" id=e></p><p style="flex:1" id=f></p><p style="flex:2" id=g></p></div>
        <div class=r><p style="flex:.25" id=h></p></div>
        <div class=r><p style="flex:0 0 calc(50% - 10px);padding:0 5px" id=k></p></div>
        <div class=r><p style="flex:1;border-top:4px solid;border-left:2px solid;width:9px" id=l></p></div>
        <div class=r><b style="padding:0 7px;border:1px solid" id=m><i style="width:20px"></i></b></div>"#);
    assert_eq!((rect(&view, "c1").3, rect(&view, "a").3, rect(&view, "b").3), (60, 60, 30));
    assert_eq!((rect(&view, "c").2, rect(&view, "d").2), (300, 100));
    assert_eq!((rect(&view, "e").2, rect(&view, "f").2, rect(&view, "g").2), (50, 117, 233));
    assert_eq!((rect(&view, "h").2, rect(&view, "k").2, rect(&view, "l").2), (100, 200, 400));
    assert_eq!(rect(&view, "m").2, 36);
}

#[test]
fn tables_follow_the_grid_of_their_visible_cells() {
    let mut view = WebView::new_headless(800, 600);
    view.set_html_no_js(r#"<!doctype html><style>body{margin:0}table{border-spacing:0}td,th{padding:0}
        i{display:block;height:10px}.t{display:table;width:200px}.t p{display:table-cell;margin:0;width:50px}</style>
        <table id=a style="width:300px"><tr><td id=b style="width:100px"><i></i><td style="display:none">x<td id=c></table>
        <table id=d><tr><td rowspan=2 id=e><i style="width:40px;height:50px"></i><td><i style="width:30px"></i>
            <tr id=f><td><i></i></table>
        <div class=t id=g><p id=h><i></i></p><p id=k></p></div>
        <table id=l style="width:20px"><tr><td><i style="width:90px"></i></table>
        <table id=m style="border-collapse:collapse"><tr><td id=n style="border:4px solid"><i style="width:20px"></i>
            <td id=o style="border:2px solid"><i style="width:20px"></i></table>"#);
    assert_eq!((rect(&view, "a").2, rect(&view, "b").2, rect(&view, "c").2), (300, 100, 200));
    assert_eq!((rect(&view, "c").0, rect(&view, "d").3, rect(&view, "e").3), (100, 50, 50));
    assert_eq!(rect(&view, "f").2, 70);
    assert_eq!((rect(&view, "g").2, rect(&view, "h").2, rect(&view, "k").0), (200, 100, 100));
    assert_eq!(rect(&view, "l").2, 90);
    // The wider of two borders separates the cells.
    assert_eq!(rect(&view, "o").0 - rect(&view, "n").0, 24);
    // Attributes count as long as no style sheet says otherwise.
    view.set_html_no_js(r#"<!doctype html><style>i{display:block;width:20px;height:10px}#r td{padding:0}</style>
        <table id=p cellpadding=5 cellspacing=3><tr><td id=q><i></i></table>
        <table id=r cellpadding=5 cellspacing=3><tr><td><i></i></table>"#);
    assert_eq!((rect(&view, "p").2, rect(&view, "q").2, rect(&view, "r").2), (36, 30, 26));
}

#[test]
fn tables_in_a_line_stand_on_their_first_row_and_unwrapped_boxes_stay_together() {
    let mut view = WebView::new_headless(800, 600);
    // The structure KaTeX uses for an exponent.
    view.set_html_no_js(r#"<!doctype html><style>body{margin:0;font:20px/24px sans-serif}span{white-space:nowrap}i{display:inline-block}</style>
        <span id=a style="display:inline-block;width:min-content"><i style="width:10px;height:20px"></i><i style="width:15px;margin-right:5px;height:9px"></i><i id=b style="width:20px;height:20px"></i></span>
        <div style="height:10px"></div>
        <div><i id=c style="width:5px;height:20px"></i><span style="display:inline-table;border-collapse:collapse"><span style="display:table-row"><span id=d
            style="display:table-cell;padding:0;height:16px;vertical-align:bottom"><span id=e style="display:block;height:0;position:relative;top:-10px"><i style="width:8px;height:30px"></i></span></span></span></span></div>"#);
    assert_eq!(rect(&view, "a").2, 50);
    assert_eq!((rect(&view, "b").0, rect(&view, "b").1), (30, rect(&view, "a").1));
    let (beside, cell) = (rect(&view, "c"), rect(&view, "d"));
    assert_eq!((beside.1 + beside.3, cell.3), (cell.1 + cell.3, 16));
    assert_eq!(rect(&view, "e").1, cell.1 + 16 - 10);
}

#[test]
fn a_float_that_clears_others_leaves_the_text_and_captions_can_go_below() {
    let mut view = WebView::new_headless(400, 400);
    view.set_html_no_js(r#"<!doctype html><style>body{margin:0;font:20px/24px sans-serif}.f{float:right;clear:right;width:100px;height:80px}p{margin:0}i{display:block;height:30px}
        .t{display:table;width:90px;border-spacing:0}.t u{display:table-caption;height:20px}</style>
        <div id=a class=f></div><div id=b class=f></div><div id=c style="float:right;width:50px;height:10px"></div><p id=p>text</p>
        <div class=t style="caption-side:bottom"><u id=d></u><i id=e></i></div><div class=t><u id=g></u><i id=h></i></div>"#);
    assert_eq!((rect(&view, "a").1, rect(&view, "b").1, rect(&view, "p").1), (0, 80, 0));
    // No float starts above an earlier one.
    assert_eq!((rect(&view, "c").0, rect(&view, "c").1), (250, 80));
    assert_eq!(rect(&view, "d").1 - rect(&view, "e").1, 30);
    assert_eq!(rect(&view, "h").1 - rect(&view, "g").1, 20);
}

#[test]
fn blocks_keep_their_width_beside_floats_and_only_their_lines_get_shorter() {
    let mut view = WebView::new_headless(400, 600);
    view.set_html_no_js(r#"<!doctype html><style>body{margin:0;font:10px/20px sans-serif}p{margin:10px 0}i{display:inline-block;width:90px;height:10px}
        .f{float:right;width:100px;height:50px}.c{width:300px;margin-bottom:5px;overflow:hidden}</style>
        <div class=c><div class=f></div><section><p id=a><i id=b></i> <i id=c></i> <i id=d></i> <i></i> <i id=e></i> <i id=g></i> <i id=h></i></p></section></div>
        <div class=c><div class=f></div><p id=k><i id=l style="width:250px"></i></p></div>
        <div class=c><div class=f></div><div id=m><div class=f id=n></div></div><p id=o style="clear:right">x</p></div>
        <div class=c><div class=f></div><div id=p style="overflow:hidden">x</div><div id=q style="overflow:hidden;width:250px">x</div></div>"#);
    let at = |id: &str| rect(&view, id);
    let (a, b) = (at("a"), at("b"));
    assert_eq!(a.2, 300);
    assert_eq!((at("d").0, at("d").1 - b.1), (0, 20));
    // The third line starts below the float and has room for three again.
    assert_eq!((at("e").0, at("e").1 - b.1, at("g").1, at("h").1), (0, 40, at("e").1, at("e").1));
    // A word that does not fit beside the float goes below it.
    assert_eq!(at("k").2, 300);
    assert!(at("l").1 >= at("k").1 - 10 + 50);
    // Floats from outside and inside stand side by side, and both are cleared.
    assert_eq!((at("m").3, at("n").0, at("n").1), (0, 100, at("m").1));
    assert_eq!(at("o").1, at("n").1 + 50);
    // A formatting context of its own stands beside the float or below it.
    assert_eq!((at("p").2, at("q").2, at("q").1 - at("p").1), (200, 250, 50));
}

#[test]
fn a_border_on_one_side_moves_the_content_on_that_side_only() {
    let mut view = WebView::new_headless(400, 300);
    view.set_html_no_js(r#"<!doctype html><style>body{margin:0}</style>
        <div id=a style="border-top:6px solid;width:100px"><p id=b style="margin:0;height:10px"></p></div>
        <div id=c style="border-left:8px solid;height:10px"><p id=d style="margin:0;height:10px"></p></div>"#);
    assert_eq!((rect(&view, "a").3, rect(&view, "b").0, rect(&view, "b").1, rect(&view, "b").2), (16, 0, 6, 100));
    assert_eq!((rect(&view, "d").0, rect(&view, "d").1 - rect(&view, "c").1, rect(&view, "d").2), (8, 0, 392));
}

#[test]
fn slots_and_contents_show_the_flat_tree() {
    let mut view = WebView::new_headless(400, 400);
    view.set_html(r#"<!doctype html><style>body{margin:0}.c{display:contents}i{display:block;height:10px}</style>
        <div style="height:5px"></div><section class=c><section class=c><i id=a></i></section><i id=b></i></section><i id=c></i>
        <x-box id=host open><i slot=top id=d><b id=k style="display:block;width:var(--gap)"></b></i><i id=e></i><i slot=none id=f></i><i slot=drop id=g></i></x-box><i id=h></i>
        <script>host.attachShadow({mode:'open'}).innerHTML='<style>:host(:not([open])){display:none}:host([open]){display:block;padding-top:3px}'
            +'::slotted(#d){min-height:20px}div ::slotted(i){width:50px}[name=drop]::slotted(i){height:99px}</style>'
            +'<slot></slot><div style="color:#123456;--gap:7px"><slot name=top></slot></div><slot name=drop hidden></slot>'</script>"#);
    assert_eq!((rect(&view, "a").1, rect(&view, "b").1, rect(&view, "c").1), (5, 15, 25));
    // The order of the slots counts, not that of the document.
    assert_eq!((rect(&view, "e").1, rect(&view, "d")), (38, (0, 48, 50, 20)));
    assert_eq!(rect(&view, "h").1, 68);
    let node = |id| (0..view.dom().unwrap().nodes.len()).find(|&n| view.dom().unwrap().attr(n, "id") == Some(id)).unwrap();
    assert!(view.node_bounds(node("f")).is_none() && view.node_bounds(node("g")).is_none());
    // Slotted nodes inherit from the slot.
    assert_eq!(rect(&view, "k").2, 7);
    assert_eq!(view.resolved_styles_cache[node("k")].color, 0xFF123456);
    view.eval_js_for_devtools("d.style.height='30px'");
    view.relayout();
    assert_eq!((rect(&view, "d").3, rect(&view, "h").1), (30, 78));
    view.eval_js_for_devtools("host.removeAttribute('open')");
    view.relayout();
    assert_eq!(rect(&view, "h").1, 35);
}

#[test]
fn a_page_styles_the_named_parts_of_a_component() {
    let mut view = WebView::new_headless(400, 400);
    view.set_html(r#"<!doctype html><style>body{margin:0}
        x-a::part(one){height:20px;width:60px!important}.big::part(one two){height:40px}
        ::part(hidden){height:90px}x-a::part(outer){height:12px}#n::part(one){margin-left:3px}</style>
        <x-a id=h></x-a><div class=dark id=n></div>
        <script>var r=h.attachShadow({mode:'open'});
            r.innerHTML='<style>div{height:5px}:host::part(own){width:30px}#p{height:7px;width:50px!important}</style>'
            +'<div part="one two" id=p></div><div part=own id=q></div><x-b exportparts="deep: outer" id=i></x-b>';
            r.querySelector('x-b').attachShadow({mode:'open'}).innerHTML='<div part=deep id=u></div><div part=hidden id=v></div>'</script>"#);
    // The page decides over the component, unless that calls it important.
    assert_eq!((rect(&view, "p").2, rect(&view, "p").3), (50, 20));
    assert_eq!((rect(&view, "q").2, rect(&view, "q").3), (30, 5));
    // Parts of an inner component only count under the name passed on.
    assert_eq!((rect(&view, "u").3, rect(&view, "v").3), (12, 0));
    view.eval_js_for_devtools("h.className='big'");
    view.relayout();
    assert_eq!(rect(&view, "p").3, 40);
    view.eval_js_for_devtools("h.shadowRoot.getElementById('p').setAttribute('part','two')");
    view.relayout();
    assert_eq!(rect(&view, "p").3, 7);
    view.eval_js_for_devtools("h.shadowRoot.getElementById('i').setAttribute('exportparts','hidden:outer')");
    view.relayout();
    assert_eq!((rect(&view, "u").3, rect(&view, "v").3), (0, 12));
}

#[test]
fn left_out_end_tags_are_implied() {
    let mut view = WebView::new_headless(400, 300);
    let html = "<select><option>a<option selected>b<optgroup label=g><option>c<optgroup label=h></select>\
        <ul><li><b>x</b><ul><li>y<li>z</ul><li><div>w<li>v</ul><dl><dt>1<dd><div>2</div>3<dt>4</dl>\
        <button>k<button>l</button><h2>m<h3>n</h3>";
    let expected = "SELECT(OPTION(a)OPTION(b)OPTGROUP(OPTION(c))OPTGROUP())\
        UL(LI(B(x)UL(LI(y)LI(z)))LI(DIV(w))LI(v))DL(DT(1)DD(DIV(2)3)DT(4))BUTTON(k)BUTTON(l)H2(m)H3(n)";
    view.set_html_no_js(&alloc::format!("<body>{html}</body>"));
    fn outline(dom: &crate::dom::Dom, id: usize, out: &mut String) {
        for &child in &dom.nodes[id].children {
            if let crate::dom::NodeType::Text(text) = &dom.nodes[child].node_type {
                out.push_str(text.trim());
            } else if let Some(tag) = dom.tag(child) {
                out.push_str(tag.tag_name());
                out.push('(');
                outline(dom, child, out);
                out.push(')');
            }
        }
    }
    let dom = view.dom().unwrap();
    let body = (0..dom.nodes.len()).find(|&id| dom.tag(id) == Some(crate::dom::Tag::Body)).unwrap();
    let mut out = String::new();
    outline(dom, body, &mut out);
    assert_eq!(out, expected);
}

#[test]
fn form_controls_follow_the_box_model() {
    let mut view = WebView::new_headless(600, 400);
    view.set_html_no_js(r#"<style>body{margin:0;line-height:30px}input,select,button,textarea{font-size:20px}</style>
        <input id=a style="line-height:24px"><input id=b style="box-sizing:border-box;width:200px;padding:9px;line-height:24px">
        <div style="display:flex;width:400px;height:50px"><input id=c style="flex:1;margin:0 5px"><select id=d style="width:80px;min-height:40px"><option>x</select></div>
        <textarea id=e rows=3 style="display:block;line-height:25px;width:100px;border:0;padding:0"></textarea>
        <input id=f type=checkbox style="display:block"><button id=g style="display:block;line-height:24px;width:90px">x</button>"#);
    let size = |id| { let (_, _, w, h) = rect(&view, id); (w, h) };
    assert_eq!(size("a").1, 30);
    assert_eq!(size("b"), (200, 46));
    assert_eq!(size("c"), (310, 50));
    assert_eq!(size("d"), (80, 50));
    assert_eq!(size("e"), (100, 75));
    assert_eq!(size("f"), (13, 13));
    assert_eq!(size("g"), (90, 30));
}

#[test]
fn choices_change_before_their_click_and_tell_the_page() {
    let mut view = WebView::new_headless(400, 300);
    view.set_html(r#"<form><input type=checkbox id=a><label id=l for=a>A</label>
        <label><b id=m>R</b><input type=radio name=g id=r1></label><input type=radio name=g id=r2 checked>
        <input type=checkbox id=no onclick="return false"></form><script>
        const log=[];
        for (const type of ['click','input','change']) document.addEventListener(type, e =>
            e.target.type && log.push(type[0]+e.target.id+(e.target.checked?1:0)));
        document.getElementById('no').addEventListener('click', e => e.preventDefault());
        setInterval(()=>{},1000);
        window.report=()=>console.log(log.join(' ')+'|'+[...document.querySelectorAll('input')].map(i=>+i.checked).join(''));
        </script>"#);
    let node = |view: &WebView, name: &str| {
        let dom = view.dom().unwrap();
        (0..dom.nodes.len()).find(|&id| dom.attr(id, "id") == Some(name)).unwrap()
    };
    for name in ["a", "l", "a", "m", "no"] {
        let target = node(&view, name);
        view.dispatch_click(Some(target), 1, 1, 0);
    }
    view.execute_js(&[String::from("report()")]);
    let lines = view.js_runtime().console.clone();
    assert!(lines.iter().any(|line| line.contains(
        "ca1 ia1 ca1 ca0 ia0 ca0 ca1 ia1 ca1 cr11 ir11 cr11 cno1|1100")), "{lines:?}");
}

#[test]
fn positioned_boxes_are_as_wide_as_their_content() {
    let mut view = WebView::new_headless(800, 300);
    view.set_html_no_js(r#"<style>*{margin:0} body>*{position:absolute}</style>
        <input type=checkbox id=a><input type=range id=b><input id=c size=10>
        <label id=d><input type=checkbox> Text</label><span id=e>Text</span>"#);
    let width = |name: &str| {
        let dom = view.dom().unwrap();
        let id = (0..dom.nodes.len()).find(|&id| dom.attr(id, "id") == Some(name)).unwrap();
        fn find(bx: &crate::layout::LayoutBox, id: usize) -> Option<i32> {
            if bx.node_id == Some(id) { Some(bx.width) } else { bx.children.iter().find_map(|child| find(child, id)) }
        }
        find(view.layout_root_ref().unwrap(), id).unwrap()
    };
    assert_eq!(width("a"), 13);
    assert!(width("b") > 100 && width("c") > 60, "{} {}", width("b"), width("c"));
    // The box, a space and the text share one line.
    assert!(width("d") > 13 + width("e"), "{} {}", width("d"), width("e"));
}

#[test]
fn layers_of_different_wrappers_share_one_order() {
    // The wrappers make no stacking context, so 2 lies above 1 although the
    // wrapper of the latter comes last. Painting and hit testing agree.
    let mut view = WebView::new_headless(400, 300);
    view.set_html_no_js("<style>body{margin:0}#r{position:relative;height:100px}\
        #a{position:relative;z-index:2;width:80px;height:40px;background:#0a0}\
        #o,#c{position:absolute;inset:0}#b{position:absolute;z-index:1;width:200px;height:50px;background:#fcc}\
        #s{overflow:hidden;width:50px;height:30px}#e{position:absolute;left:0;top:60px;width:90px;height:20px}\
        </style><div id=r><div><div id=a></div></div><div id=o><div id=c><b id=b></b></div></div>\
        <div id=s><i id=e></i></div></div>");
    let hit = |view: &WebView, x, y| {
        let id = view.hit_test_node_viewport(x, y, 0).unwrap();
        String::from(view.dom().unwrap().attr(id, "id").unwrap())
    };
    let mut pixels = vec![0; 400 * 300];
    view.snapshot_viewport_pixels(&mut pixels, 400, 300, 0);
    assert_eq!((pixels[10 * 400 + 10], pixels[10 * 400 + 150]), (0xff00aa00, 0xffffcccc));
    assert_eq!(hit(&view, 10, 10), "a");
    assert_eq!(hit(&view, 150, 10), "b");
    // The clip lies between the box and its containing block.
    assert_eq!(hit(&view, 70, 65), "e");
}

#[test]
fn elements_that_are_not_rendered_run_no_animation() {
    let page = |style: &str| {
        let mut view = WebView::new_headless(200, 100);
        view.set_html_no_js(&format!("<style>@keyframes x{{to{{opacity:0}}}}\
            #box{{animation:x 1s linear infinite;height:9px}}</style><div id=p style='{style}'><div id=box></div></div>"));
        view
    };
    assert!(page("").has_visual_work());
    assert!(!page("display:none").has_visual_work());
    let mut view = page("");
    view.execute_js(&[String::from("document.getElementById('p').innerHTML = 'gone'")]);
    view.relayout();
    assert!(!view.has_visual_work());
}

#[test]
fn generated_boxes_are_placed_and_sized_like_elements() {
    // White marks: a relative offset on a generated block, a text of size 0.
    let mut view = WebView::new_headless(100, 60);
    view.set_html_no_js("<style>body{margin:0;background:#000;color:#fff}\
        #a{height:20px}#a:after{content:'';display:block;position:relative;left:30px;top:5px;width:10px;height:10px;background:#fff}\
        #b{font-size:0}</style><div id=a></div><div id=b>XXXX</div>");
    let mut pixels = vec![0; 100 * 60];
    view.snapshot_viewport_pixels(&mut pixels, 100, 60, 0);
    let white: Vec<usize> = (0..6000).filter(|&i| pixels[i] != 0xff000000).collect();
    assert_eq!((white.len(), white.first(), white.last()), (100, Some(&530), Some(&1439)));
}

#[test]
fn flex_items_keep_offsets_and_translations() {
    let mut view = WebView::new_headless(300, 200);
    view.set_html_no_js("<style>body{margin:0}div{display:flex}i{width:30px;height:20px}\
        #a{transform:translate(50%,8px)}#b{position:relative;left:5px;top:-3px}\
        #c div{flex-direction:column}</style><div><i id=a></i><i id=b></i></div>");
    let at = |id| {
        let node = (0..view.dom().unwrap().nodes.len())
            .find(|&n| view.dom().unwrap().attr(n, "id") == Some(id)).unwrap();
        view.node_bounds(node).unwrap()
    };
    assert_eq!(at("a"), (15, 8, 30, 20));
    assert_eq!(at("b"), (35, -3, 30, 20));
}

#[test]
fn only_the_html_element_is_the_root() {
    let mut view = WebView::new_headless(100, 60);
    view.set_html("<style>:root{--b:#800000;border-left:7px solid}body{margin:0;background:var(--b)}</style>\
        <p id=p>x</p>");
    let color = |view: &WebView| {
        let mut pixels = vec![0; 100 * 60];
        view.snapshot_viewport_pixels(&mut pixels, 100, 60, 0);
        pixels[50 * 100 + 50]
    };
    let p = (0..view.dom().unwrap().nodes.len())
        .find(|&n| view.dom().unwrap().attr(n, "id") == Some("p")).unwrap();
    assert_eq!(view.node_bounds(p).unwrap().0, 7);
    assert_eq!(color(&view), 0xff800000);
    view.execute_js(&[String::from("document.documentElement.style.setProperty('--b', '#008000')")]);
    view.relayout();
    assert_eq!(color(&view), 0xff008000);
}

#[test]
fn padding_limits_a_small_border_box() {
    let mut view = WebView::new_headless(400, 300);
    view.set_html_no_js("<style>*{box-sizing:border-box}body{margin:0}\
        #a{height:0;padding-top:50%}#b{width:10px;padding:0 20px;height:9px}</style><div id=a></div><div id=b></div>");
    let at = |id| {
        let node = (0..view.dom().unwrap().nodes.len())
            .find(|&n| view.dom().unwrap().attr(n, "id") == Some(id)).unwrap();
        view.node_bounds(node).unwrap()
    };
    assert_eq!(at("a"), (0, 0, 400, 200));
    assert_eq!(at("b"), (0, 200, 40, 9));
}

#[test]
fn scripts_of_the_page_measure_their_own_changes() {
    let mut view = WebView::new_headless(400, 300);
    view.set_html("<style>body{margin:0}.a{width:100px;height:20px;color:red}.b{display:flex;width:200px;color:blue}\
        #h{display:none;height:33px}#r{position:relative;border:5px solid;padding:7px;margin:0 11px}</style>\
        <div id=d class=a></div><div id=h></div><div id=r><div id=q style='height:9px'></div></div>");
    let read = "var out = [], id = i => document.getElementById(i), d = id('d'), h = id('h'), r = id('r');\
        out.push(d.offsetWidth); d.className = 'b';\
        out.push(d.offsetWidth, getComputedStyle(d).display, getComputedStyle(d).color);\
        out.push(h.offsetParent); h.style.display = 'block';\
        out.push(h.offsetHeight, h.offsetParent === document.body, r.offsetTop, r.offsetLeft, r.clientTop);\
        var n = document.createElement('p'); n.style.cssText = 'margin:0;height:40px'; r.appendChild(n);\
        out.push(n.offsetTop, n.offsetParent === r, r.offsetHeight);\
        var s = document.createElement('style'); s.textContent = '#q{width:50%}'; document.head.appendChild(s);\
        out.push(id('q').getBoundingClientRect().width); r.remove(); out.push(r.offsetWidth, getComputedStyle(document.body).height);\
        window.seen = out.join(' ');";
    view.execute_js(&[String::from(read)]);
    let seen = view.js_runtime.eval_with_dom("window.seen", view.dom_val.as_ref().unwrap());
    assert_eq!(seen.to_js_string(), "100 200 flex rgb(0, 0, 255)  33 true 33 11 5 16 true 73 177 0 33px");
}

#[test]
fn stretched_column_items_keep_their_limits_and_keywords() {
    let mut view = WebView::new_headless(800, 600);
    view.set_html_no_js(r#"<style>body{margin:0}.c{display:flex;flex-direction:column;width:400px}.c>*{padding:0 5px;height:9px}</style>
        <div class=c><p id=a style="max-width:100px"></p><p id=b style="max-width:50%"></p><p id=c style="min-width:500px"></p>
        <p id=d style="width:50%"></p><p id=e style="width:min-content"><b style="display:block;width:30px"></b></p><p id=f></p></div>"#);
    let widths = ["a", "b", "c", "d", "e", "f"].map(|id| rect(&view, id).2);
    assert_eq!(widths, [110, 210, 510, 210, 40, 400]);
}

#[test]
fn spaces_at_the_edges_of_inline_elements_count_for_the_width() {
    let mut page = WebView::new_headless(800, 400);
    page.set_html("<style>a{float:left;clear:left}i{display:none}</style><body>\
        <a id=a>Donate today (Great choice)</a><a id=b>Donate today<span> (Great choice)</span></a>\
        <a id=c><b style='font-weight:400'><i> x</i>Donate <!-- --></b>today<span><span> (Great</span></span> choice)</a>\
        <a id=d>Donate<span> </span>today (Great choice)</a><a id=e>Donate <span> today </span> (Great choice)</a>");
    page.relayout();
    let width = |id: &str| {
        let dom = page.dom().unwrap();
        let node = (0..dom.nodes.len()).find(|&node| dom.attr(node, "id") == Some(id)).unwrap();
        let (_, _, w, h) = page.node_bounds(node).unwrap();
        (w, h)
    };
    for id in ["b", "c", "d", "e"] {
        let ((w, h), (expected, line)) = (width(id), width("a"));
        assert!(h == line && (w - expected).abs() <= 3, "{id}: {w}x{h} instead of {expected}x{line}");
    }
}

#[test]
fn indents_take_a_share_of_the_block() {
    let mut page = WebView::new_headless(800, 400);
    page.set_html("<style>body{margin:0}div{width:300px;text-indent:50%}</style><body><div><i id=a>x</i></div>\
        <div style='text-indent:calc(10% + 5px)'><i id=b>x</i></div><div><p style='width:100px'><i id=c>x</i></p></div>\
        <div style='text-indent:100%;white-space:nowrap;overflow:hidden'><i id=d>x</i></div><div style='text-indent:7px'><i id=e>x</i></div>");
    page.relayout();
    let dom = page.dom().unwrap();
    let left = |id: &str| page.node_bounds((0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some(id)).unwrap()).unwrap().0;
    assert_eq!(["a", "b", "c", "d", "e"].map(left), [150, 35, 50, 300, 7]);
}

/// Icon fonts put their sign into an element without any content.
#[test]
fn generated_text_alone_makes_a_line() {
    let mut page = WebView::new_headless(800, 400);
    page.set_html("<style>body{margin:0}.s:before{content:'x'}.e:after{content:'y'}.n:before{content:''}p{margin:0;height:50px}</style><body>\
        <div id=line>x</div><div id=a class=s></div><div id=b class=e> <!-- --> </div><div><i id=c class=s style='display:inline-block'></i></div>\
        <div id=d class=s><p></p></div><div id=e class='s e'><p></p></div><div id=f class='s e'>t<p></p></div>\
        <div id=g class='s e'></div><div id=h class=e><p></p>t</div><div id=i class=n><p></p></div>");
    page.relayout();
    let height = |id: &str| {
        let dom = page.dom().unwrap();
        let node = (0..dom.nodes.len()).find(|&node| dom.attr(node, "id") == Some(id)).unwrap();
        page.node_bounds(node).unwrap().3
    };
    let line = height("line");
    assert!(line > 10);
    for (id, lines, blocks) in [("a", 1, 0), ("b", 1, 0), ("c", 1, 0), ("d", 1, 1), ("e", 2, 1), ("f", 2, 1),
        ("g", 1, 0), ("h", 1, 1), ("i", 0, 1)] {
        assert_eq!(height(id), lines * line + blocks * 50, "{id}");
    }
}

/// A picture file with a view box alone has a ratio, but no size.
#[test]
fn pictures_without_a_size_fill_their_place() {
    let mut view = WebView::new_headless(800, 600);
    view.add_ratio_only_svg("r", vec![0xffff0000; 40 * 20], 40, 20);
    view.set_html_no_js(r#"<body style="margin:0"><style>div{width:200px}</style><div><img id=a src=r></div>
        <div style="width:25px"><img id=b src=r></div><div><img id=c src=r style="height:30px"></div>
        <div><img id=d src=r style="max-width:50px"></div><div style="display:flex"><img id=e src=r></div>
        <div><img id=f src=r style="float:left"></div><div style="clear:both;position:relative"><img id=g src=r style="position:absolute"></div>
        <div style="display:flex;height:40px"><img id=h src=r></div><div><img id=i src=r width=50></div>"#);
    let sizes = ["a", "b", "c", "d", "e", "f", "g", "h", "i"].map(|id| { let r = rect(&view, id); (r.2, r.3) });
    assert_eq!(sizes, [(200, 100), (25, 13), (60, 30), (50, 25), (200, 100), (200, 100), (200, 100), (80, 40), (50, 25)]);
}

/// `width: auto` in a rule leaves a drawing the size its attributes name.
#[test]
fn drawings_keep_the_size_of_their_attributes() {
    let mut view = WebView::new_headless(800, 600);
    view.set_html_no_js(r#"<body style="margin:0;font-size:20px"><style>svg{width:auto;height:auto}</style>
        <div style="display:inline-flex"><svg id=a viewBox="0 0 40 40" width="1em" height="1em"></svg></div>
        <div style="display:flex"><svg id=b style="height:30px" viewBox="0 0 95 30" width="1em" height="1em"></svg></div>
        <div style="display:flex"><svg id=c viewBox="0 0 40 20" height="10"></svg></div>"#);
    assert_eq!(["a", "b", "c"].map(|id| { let r = rect(&view, id); (r.2, r.3) }), [(20, 20), (30, 30), (20, 10)]);
}

/// The space at the start of generated text joins the one before it.
#[test]
fn generated_text_fits_its_button() {
    let mut view = WebView::new_headless(800, 600);
    view.set_html_no_js("<body><style>a{display:inline-block}.s:after{content:' yy'}.n:after{content:'yy'}</style>\
        <div><a id=a>Word</a> <a id=b class=s>Word</a> <a id=c class=s>\n Word \n</a> <a id=d class=n>\n Word \n</a> <a id=e>Word yy</a></div>");
    let [plain, joined, spaced, own, whole] = ["a", "b", "c", "d", "e"].map(|id| rect(&view, id));
    assert_eq!([joined.3, spaced.3, own.3, whole.3], [plain.3; 4]);
    assert!([joined.2, spaced.2, own.2].iter().all(|w| (w - whole.2).abs() <= 1), "{joined:?} {spaced:?} {own:?} {whole:?}");
}

#[test]
fn items_have_a_z_index_without_a_position() {
    let mut view = WebView::new_headless(400, 200);
    view.set_html_no_js(r#"<body style="margin:0"><div style="display:flex;position:relative"><div id=a style="z-index:3">x</div>
        <div id=b>y</div></div><div style="position:relative"><div id=c style="z-index:3">x</div></div>"#);
    fn layer(bx: &crate::LayoutBox, id: usize) -> Option<(bool, i32)> {
        if bx.node_id == Some(id) {
            return Some((bx.is_layer(), bx.layer_level()));
        }
        bx.children.iter().find_map(|child| layer(child, id))
    }
    let dom = view.dom().unwrap();
    let found = ["a", "b", "c"].map(|name| {
        let id = (0..dom.nodes.len()).find(|&id| dom.attr(id, "id") == Some(name)).unwrap();
        layer(view.layout_root_ref().unwrap(), id).unwrap()
    });
    assert_eq!(found, [(true, 3), (false, 0), (false, 0)]);
}

/// CSS Properties and Values API 1, and CSS Variables 1 section 3: what a
/// value refers to is settled on the element that sets it.
#[test]
fn custom_properties_are_computed_where_they_are_set() {
    let mut view = WebView::new_headless(800, 600);
    view.set_html(r#"<html><head><style>
        @property --len{syntax:"<length>";inherits:true;initial-value:3px}
        @property --no{syntax:"*";inherits:false;initial-value:7px}
        @property --none{syntax:"*";inherits:false}
        div{height:2px}.no::after{content:'';display:block;height:2px;width:var(--no)}
        #a{width:var(--len)}#b{--no:50px;width:var(--no)}#b1{width:var(--no)}#c{--none:9px}#c1{width:var(--none,11px)}
        #d{font-size:20px;--len:calc(1em/2)}#d1{font-size:0;width:calc(4*var(--len))}
        #e{--col:10px;--ref:var(--col)}#e1{--col:99px;width:var(--ref)}
        #g{--u:2em}#g1{font-size:30px;width:var(--u)}
        #h{width:var(--js,5px)}#i{font-size:20px;--js:1em}#i1{font-size:4px;width:var(--js)}
        </style></head><body><div id=a></div><div id=b class=no><div id=b1></div></div><div id=c><div id=c1></div></div>
        <div id=d><div id=d1></div></div><div id=e><div id=e1></div></div><div id=g><div id=g1></div></div>
        <div id=h></div><div id=i><div id=i1></div></div></body></html>"#);
    let widths = |view: &WebView| ["a", "b", "b1", "c1", "d1", "e1", "g1", "h", "i1"].map(|id| rect(view, id).2);
    assert_eq!(widths(&view), [3, 50, 7, 11, 40, 10, 60, 5, 4]);
    // Registered later, with everything else kept from the last pass.
    view.execute_js(&[String::from(r#"
        const names = [];
        const define = d => { try { CSS.registerProperty(d); names.push('ok') } catch (e) { names.push(e.name) } };
        const js = {name: '--js', syntax: '<length>', inherits: true, initialValue: '13px'};
        [js, js, {name: 'js', inherits: true}, {name: '--q', syntax: '<length>', inherits: true}, {name: '--r'}].forEach(define);
        console.log(names.join());
    "#)]);
    view.relayout();
    assert_eq!(widths(&view), [3, 50, 7, 11, 40, 10, 60, 13, 20]);
    assert!(view.js_runtime.console.iter().any(|line| line.contains("ok,InvalidModificationError,SyntaxError,SyntaxError,TypeError")));
}

#[test]
fn only_list_items_have_a_marker() {
    let mut view = WebView::new_headless(800, 600);
    view.set_html_no_js(r#"<ul><li id=a>x</li><li id=b style="display:inline-block">x</li><li id=c style="display:block">x</li>
        <li id=d style="display:flex">x</li></ul><div id=e style="display:list-item">x</div><div id=f>x</div>"#);
    fn marker(bx: &crate::LayoutBox, id: usize) -> Option<bool> {
        if bx.node_id == Some(id) {
            return Some(bx.list_marker.is_some());
        }
        bx.children.iter().find_map(|child| marker(child, id))
    }
    let dom = view.dom().unwrap();
    let found = ["a", "b", "c", "d", "e", "f"].map(|name| {
        let id = (0..dom.nodes.len()).find(|&id| dom.attr(id, "id") == Some(name)).unwrap();
        marker(view.layout_root_ref().unwrap(), id).unwrap()
    });
    assert_eq!(found, [true, false, false, false, true, false]);
}

#[test]
fn the_least_width_is_that_of_the_transformed_text() {
    let mut view = WebView::new_headless(800, 600);
    for width in ["min-content", "max-content"] {
        view.set_html_no_js(&alloc::format!(r#"<style>p{{width:{width};font-size:20px}}</style>
            <p id=a style="text-transform:uppercase">das neueste</p><p id=b>DAS NEUESTE</p>"#));
        assert_eq!(rect(&view, "a").2, rect(&view, "b").2);
    }
}

#[test]
fn content_minimums_and_margins_count_in_the_width_of_the_parent() {
    let mut view = WebView::new_headless(800, 600);
    view.set_html_no_js(r#"<style>body{margin:0}.f{display:flex;width:200px}.w{width:900px}</style>
        <div class=f><div id=a style="display:flex"><p style="display:flex;min-width:max-content"><img width=30 height=20 style="max-width:100%"></p><i></i></div><p class=w><b style="display:block;width:190px"></b></p></div>
        <div style="width:min-content" id=b><p style="margin:0 10px 0 5px"><b style="display:block;width:50px"></b></p></div>"#);
    assert_eq!((rect(&view, "a").2, rect(&view, "b").2), (30, 65));
}

/// https://www.w3.org/TR/css-flexbox-1/#min-size-auto
#[test]
fn flex_items_with_a_width_shrink_to_their_content() {
    let mut view = WebView::new_headless(800, 600);
    let item = |tag: &str, css: &str, inside: &str| alloc::format!(
        "<div style='display:flex;width:600px'><{tag} style='width:500px;{css}'>{inside}</{tag}><p style='width:300px'></p></div>"
    );
    let wide = "<b style='display:block;width:450px'></b>";
    view.set_html_no_js(&["<style>body{margin:0}</style>".into(), item("div", "", ""), item("div", "", wide),
        item("div", "min-width:500px", ""), item("div", "flex-shrink:0", ""), item("input", "box-sizing:border-box", ""),
        item("div", "overflow:hidden", wide)].concat());
    let dom = view.dom().unwrap();
    let widths: Vec<i32> = (0..dom.nodes.len()).filter(|&id| dom.attr(id, "style").is_some_and(|css| css.starts_with("width:500px")))
        .map(|id| view.node_bounds(id).unwrap().2).collect();
    assert_eq!(widths, [375, 450, 500, 500, 376, 375]);
}

#[test]
fn percentages_of_flex_items_refer_to_the_container() {
    let mut view = WebView::new_headless(1000, 600);
    view.set_html_no_js(r#"<style>*{box-sizing:border-box}body{margin:0}.f{display:flex}i{display:inline-block;width:150px;height:30px;margin:4px}</style>
        <div class=f><p id=a style="flex:1 1 auto"></p><p id=b style="margin:1% 5%;padding:2%"><i></i></p></div>
        <div class=f><p style="width:900px"></p><p id=c style="margin:0 5%;min-width:fit-content"><i></i><i></i><i></i></p></div>
        <div class=f><canvas id=d width=40 height=20 style="flex:1;max-width:50%"></canvas><p style="width:200px"></p></div>"#);
    let sizes = ["a", "b", "c", "d"].map(|id| (rect(&view, id).0, rect(&view, id).2));
    assert_eq!(sizes, [(0, 702), (752, 198), (476, 474), (0, 500)]);
    assert_eq!(rect(&view, "d").3, 250);
}

/// https://www.w3.org/TR/css-sizing-3/#compressible
#[test]
fn a_picture_with_a_percentage_limit_does_not_widen_its_column() {
    let mut view = WebView::new_headless(800, 600);
    view.set_html_no_js(r#"<style>body{margin:0}.f{display:flex;width:600px}</style>
        <div class=f><div id=a style="flex:1"><img width=512 height=60 style="max-width:50%"></div><div id=b style="flex:4">x</div></div>
        <div class=f><div id=c style="flex:1"><img width=512 height=60></div><div id=d style="flex:4">x</div></div>"#);
    let widths = ["a", "b", "c", "d"].map(|id| rect(&view, id).2);
    assert_eq!(widths, [120, 480, 512, 88]);
}

/// Values as in other browsers.
#[test]
fn floats_count_beside_the_line_in_shrink_to_fit_boxes() {
    let mut view = WebView::new_headless(800, 600);
    view.set_html_no_js(r#"<style>body{margin:0}b{display:inline-block;width:50px;height:10px}i{float:left;width:60px;height:30px}
        .s{float:left;clear:both}p{margin:0}</style>
        <div class=s id=a><b></b><i></i></div><div class=s id=b><i></i><b></b><b></b></div><div class=s id=c><i></i><p style="width:80px">x</p><i></i></div>
        <div class=s id=d><i></i><i style="clear:left"></i></div><div class=s id=e><b></b><i></i><i style="clear:left"></i></div>
        <div class=s id=f><i></i><i style="float:right"></i></div><div class=s id=g><i></i><b></b><br><b></b><b></b><b></b></div>
        <div class=s id=h><i></i><p style="overflow:hidden"><b></b></p></div>
        <div style="clear:both;width:300px"><p id=k style="min-width:400px">x</p></div>"#);
    let widths = ["a", "b", "c", "d", "e", "f", "g", "h", "k"].map(|id| rect(&view, id).2);
    assert_eq!(widths, [110, 160, 80, 60, 110, 120, 150, 110, 400]);
}

#[test]
fn balanced_text_has_lines_of_similar_length() {
    let mut view = WebView::new_headless(800, 600);
    view.set_html_no_js(r#"<style>body{margin:0}p{margin:0;width:330px;font-size:0}b{display:inline-block;width:50px;height:10px}span{font-size:1px}</style>
        <p id=a><b></b><b></b><b></b><b></b><b></b><b></b><b id=last></b></p>
        <p style="text-wrap:balance"><b></b><b></b><b></b><b></b><b id=fifth></b><b></b><b></b></p>
        <p style="font:10px Inter;width:60px;text-wrap:nowrap"><span id=n>eins zwei drei vier</span></p>"#);
    assert_eq!((rect(&view, "last").0, rect(&view, "last").1), (0, 10));
    assert_eq!((rect(&view, "fifth").0, rect(&view, "fifth").1), (0, 30));
    assert!(rect(&view, "n").3 < 20);
}

/// Margins of empty blocks are one with those around them (CSS 2, 8.3.1).
#[test]
fn margins_pass_through_empty_blocks() {
    let mut page = crate::WebView::new_headless(500, 400);
    page.set_html_no_js("<style>body{margin:0}div{margin:0}p{margin:10px 0;height:20px}i{display:block;margin:15px 0 25px}</style>\
        <div id=a><p></p><i></i><p id=b></p></div><div id=c><p></p><i></i></div><div id=d><i></i><p id=e></p></div>\
        <div id=f style='border-top:1px solid'><i></i><i style='margin:-5px 0 -9px'></i><p id=g></p></div>\
        <div id=h><div><i></i></div></div><div id=j style='padding-bottom:3px'><p style='margin-bottom:30px'></p><i></i></div>\
        <i style='padding-top:1px'></i><div id=k>x</div>");
    page.execute_js(&[String::from("window.seen = [...document.querySelectorAll('[id]')].map(e => { \
        const r = e.getBoundingClientRect(); return e.id + ' ' + r.y + ' ' + r.height }).join('|');")]);
    let seen = page.js_runtime.eval_with_dom("window.seen", page.dom_val.as_ref().unwrap());
    assert_eq!(seen.to_js_string(), "a 10 65|b 55 20|c 85 20|d 130 20|e 130 20|\
        f 160 37|g 177 20|h 222 0|j 222 53|k 316 16");
}

#[test]
fn positioned_generated_text_appears_once() {
    fn count(b: &LayoutBox) -> usize {
        usize::from(b.text.as_deref() == Some("abc")) + b.children.iter().map(count).sum::<usize>()
    }
    let mut view = WebView::new_headless(400, 200);
    view.set_html_no_js(r#"<style>a{position:relative}a::after,b::before{position:absolute;content:"abc";margin-left:4px}</style>
        <p><a>link</a> after</p><p><b>bold</b> after</p>"#);
    assert_eq!(count(view.layout_root_ref().unwrap()), 2);
}

#[test]
fn clicks_reach_the_check_box_and_the_button_of_a_form_with_focus() {
    let mut view = WebView::new_headless(878, 540);
    view.set_html(r#"<!DOCTYPE html><body style="font:18px sans-serif;margin:40px"><h1>Anmeldung</h1>
<form action="anmeldung.html"><p><label>Name <input name=name autofocus></label><p><label>Kennwort <input type=password name=kennwort></label><p><label><input type=checkbox name=merken> Merken</label><p><button>Anmelden</button></form><p id=r></p>"#);
    for _ in 0..5 { view.tick(100); view.render_viewport_at(0); }
    let find = |view: &WebView, wanted: &dyn Fn(&WebView, i32, i32) -> bool| {
        (0..540).flat_map(|y| (0..200).map(move |x| (x, y))).find(|&(x, y)| wanted(view, x, y))
            .map(|(x, y)| (x + 5, y + 5)).unwrap()
    };
    let name = |view: &WebView, x, y| {
        view.hit_test_node_viewport(x, y, 0).and_then(|id| view.dom().unwrap().attr(id, "name").map(String::from))
    };
    let (x, y) = find(&view, &|v, x, y| name(v, x, y).as_deref() == Some("merken"));
    let id = view.hit_test_node_viewport(x, y, 0).unwrap();
    view.mouse_button_click_target(x, y, 0, true);
    let target = view.mouse_button_click_target(x, y, 0, false).unwrap();
    view.dispatch_click(Some(target), x, y, 0);
    assert!(view.dom().unwrap().attr(id, "checked").is_some());

    // The text of a button belongs to the button. Only submit buttons submit.
    let (x, y) = find(&view, &|v, x, y| v.hit_test_submit_viewport(x, y, 0).is_some());
    view.mouse_button_click_target(x, y, 0, true);
    assert!(view.mouse_button_click_target(x, y, 0, false).is_some());
    let button = view.hit_test_submit_viewport(x, y, 0).unwrap();
    assert!(view.dom().unwrap().tag(button) == Some(crate::dom::Tag::Button));
    assert!(view.form_action_for_node(button).is_some());
    for other in [r#"<button type="button">A</button>"#, r#"<button type="reset">A</button>"#,
        "<button disabled>A</button>", r#"<input type="button" value="A">"#, r#"<input type="submit" disabled>"#] {
        view.set_html(&alloc::format!("<form>{other}</form>"));
        assert!((0..60).all(|y| view.hit_test_submit_viewport(20, y, 0).is_none()), "{other}");
    }
    for submit in [r#"<button type="submit"><b>A</b></button>"#, r#"<input type="submit">"#] {
        view.set_html(&alloc::format!("<form>{submit}</form>"));
        assert!((0..60).any(|y| view.hit_test_submit_viewport(20, y, 0).is_some()), "{submit}");
    }
}

#[test]
fn a_click_on_a_label_reaches_its_check_box_or_radio_button() {
    let mut view = WebView::new_headless(878, 540);
    view.set_html(r#"<!DOCTYPE html><style>body{font:16px sans-serif;margin:20px}p{margin:0 0 14px;height:24px}</style>
<form><p><input type=checkbox id=a> <label for=a>Beschriftung mit for</label>
<p><label><input type=checkbox id=b> Beschriftung umschliesst</label>
<p><label><input type=checkbox id=c> Ich stimme <a href="/x">zu</a> <span>und mehr</span></label>
<p><input type=radio name=r id=d> <label for=d>Eins</label>
<p><label><input type=radio name=r id=e> Zwei</label></form>"#);
    for _ in 0..5 { view.tick(100); view.render_viewport_at(0); }
    let id = |view: &WebView, id: &str| {
        let dom = view.dom().unwrap();
        (0..dom.nodes.len()).find(|&node| dom.attr(node, "id") == Some(id)).unwrap()
    };
    let mut click = |x: i32, row: i32| {
        let y = 32 + 38 * row;
        view.mouse_button_click_target(x, y, 0, true);
        let target = view.mouse_button_click_target(x, y, 0, false);
        if let Some(target) = target { view.dispatch_click(Some(target), x, y, 0); }
        ["a", "b", "c", "d", "e"].iter().filter(|name| view.dom().unwrap().attr(id(&view, name), "checked").is_some())
            .copied().collect::<String>()
    };
    assert_eq!([click(100, 0), click(100, 1), click(100, 2), click(60, 3), click(60, 4), click(100, 0)],
        ["a", "ab", "abc", "abcd", "abce", "bce"]);
}

#[test]
fn text_belongs_to_its_inline_element_under_the_pointer() {
    let mut view = WebView::new_headless(878, 540);
    view.set_html(r#"<!DOCTYPE html><style>body{font:16px sans-serif;margin:20px}p{margin:0 0 14px;height:24px}</style>
<p>Ein <a href="/x">langer Verweis im Text</a> endet hier.
<p>Ein <a href="/y">langer <b>fetter Verweis</b></a>
<p><span style="pointer-events:none">Durchsichtig</span>
<p><span style="visibility:hidden">Unsichtbar</span>"#);
    for _ in 0..5 { view.tick(100); view.render_viewport_at(0); }
    let tag = |x, row| view.hit_test_node_viewport(x, 32 + 38 * row, 0).and_then(|id| view.dom().unwrap().tag(id)).unwrap();
    use crate::dom::Tag;
    assert!([tag(100, 0), tag(30, 0), tag(150, 1), tag(50, 2), tag(50, 3)] == [Tag::A, Tag::P, Tag::B, Tag::P, Tag::P]);
    assert_eq!(view.hit_test_link_viewport(100, 32, 0), Some("/x"));
    assert_eq!(view.hit_test_link_viewport(150, 70, 0), Some("/y"));
}

#[test]
fn spaces_in_a_generated_block_make_no_line() {
    let mut view = WebView::new_headless(300, 180);
    view.set_html("<!DOCTYPE html><style>body{margin:0}p{margin:0;height:10px}.t:before,.t:after{content:' ';display:table}\
        .b:before{content:'\\a ';display:block}.i:before{content:' ';display:inline-block;height:7px}.k:before{content:' ';display:block;white-space:pre}</style>\
        <div id=t class=t><p></p></div><div id=b class=b><p></p></div><div id=i class=i><p></p></div><div id=k class=k><p></p></div>");
    let height = |id: &str| {
        let dom = view.dom().unwrap();
        let id = (0..dom.nodes.len()).find(|&node| dom.attr(node, "id") == Some(id)).unwrap();
        view.node_bounds(id).unwrap().3
    };
    assert_eq!((height("t"), height("b")), (10, 10));
    assert!(height("i") >= 17);
    assert!(height("k") > 20);
}

#[test]
fn generated_content_holds_a_flex_item_open() {
    let mut view = WebView::new_headless(300, 180);
    view.set_html("<!DOCTYPE html><style>.t{display:flex;width:300px}.d{max-width:30%}.n{width:100%}i{display:inline-block}\
        i:before{content:'';display:inline-block;width:45px;height:40px}</style>\
        <div class=t><div class=d id=d><i></i></div><div class=n>Some text that takes several lines in the space next to it</div></div>");
    view.eval_js_for_devtools("d.getBoundingClientRect().width");
    assert_eq!(view.js_console().last().unwrap(), "< 45");
}

#[test]
fn a_height_by_content_is_not_stretched() {
    let mut view = WebView::new_headless(400, 300);
    view.set_html("<!doctype html><style>body{margin:0;line-height:20px}.f{display:flex;height:80px}.g{display:grid;height:80px}\
        .p{position:relative;height:100px}b{height:fit-content}.p b{position:absolute;top:0;bottom:0;margin:auto}\
        </style><div class=f><b>x</b><b style='height:auto'>x</b><b style='height:60px;height:max-content'>x</b></div>\
        <div class=g><b>x</b></div><div class=p><b>x</b></div><dialog>x</dialog><script>\
        document.querySelector('dialog').showModal();var r=e=>{var q=e.getBoundingClientRect();return q.top+' '+q.height};\
        setTimeout(()=>console.log([...document.querySelectorAll('b,dialog')].map(r).join()),1)</script>");
    view.tick(16);
    // The dialog: 3px borders, 16px paddings and the line, in the middle.
    assert_eq!(view.js_console().join(""), "0 20,0 80,0 20,80 20,200 20,121 58");
}

#[test]
fn a_video_shows_its_poster_until_it_has_a_frame() {
    fn shown(bx: &crate::layout::LayoutBox) -> Option<String> {
        bx.image_src.clone().or_else(|| bx.children.iter().find_map(shown))
    }
    let mut view = WebView::new_headless(500, 300);
    view.set_html_no_js("<!doctype html><style>body{margin:0}video{display:block}</style><video id=a poster=p.png></video>");
    assert_eq!(rect(&view, "a"), (0, 0, 300, 150));
    view.add_image("p.png", alloc::vec![0xFF00_7700; 240 * 100], 240, 100);
    view.relayout();
    assert_eq!(rect(&view, "a"), (0, 0, 240, 100));
    assert_eq!(shown(view.layout_root_ref().unwrap()).as_deref(), Some("p.png"));
    let id = view.dom().unwrap().nodes.iter().position(|node| matches!(&node.node_type, crate::dom::NodeType::Element { tag: crate::dom::Tag::Video, .. })).unwrap();
    view.present_video_frame(id, false, &mut alloc::vec![0xFF77_0000; 48 * 20], 48, 20);
    assert_eq!(rect(&view, "a"), (0, 0, 240, 100));
    assert_eq!(shown(view.layout_root_ref().unwrap()), Some(crate::video_snapshot_key(id, false)));
}

#[test]
fn elements_next_to_the_body_have_boxes() {
    let mut page = crate::WebView::new_headless(400, 300);
    page.set_html_no_js("<body style='margin:0;height:60px;position:relative'>x</body>");
    page.execute_js(&[alloc::string::String::from(r#"
        const add = (css, shadow) => {
            const made = document.createElement('div');
            made.style.cssText = shadow ? 'position:fixed' : css;
            document.documentElement.append(made);
            if (!shadow) return made;
            made.attachShadow({ mode: 'open' }).innerHTML = `<b style="${css}"></b>`;
            return made.shadowRoot.firstChild;
        };
        const size = ';width:20px;height:10px';
        window.boxes = [add('height:30px'), add('position:fixed;right:5px;bottom:5px' + size),
            add('position:absolute;left:7px;top:9px' + size), add('position:fixed;right:50px;bottom:5px' + size, true)];
    "#)]);
    page.execute_js(&[alloc::string::String::from(r#"
        console.log(boxes.map(box => { const r = box.getBoundingClientRect(); return [r.x, r.y, r.width, r.height]; }).join('|'),
            document.documentElement.offsetHeight);
    "#)]);
    assert_eq!(page.js_console().join(""), "0,60,400,30|375,285,20,10|7,9,20,10|330,285,20,10 90");
}

#[test]
fn controls_and_fieldsets_are_no_parts_of_tables() {
    let mut view = WebView::new_headless(600, 300);
    view.set_html_no_js(
        "<style>body{margin:0}.t{border-collapse:collapse}fieldset{display:table;border:0;margin:0;padding:0 20px;width:200px;box-sizing:border-box}
        input{display:table-cell;width:100%;border:0;padding:0;box-sizing:border-box}</style>
        <div class=t><fieldset id=f><input id=i></fieldset></div>",
    );
    assert_eq!(rect(&view, "f").2, 200);
    assert_eq!((rect(&view, "i").0, rect(&view, "i").2), (20, 160));
}

#[test]
fn a_font_survives_a_reset_of_everything_before_it() {
    let mut view = WebView::new_headless(600, 300);
    view.set_html_no_js(
        "<style>body{font-family:Page}#r>*{all:initial}#a{font-family:Own}</style><div id=r><p id=a>x</p><p id=b>x</p></div>",
    );
    let family = |id: &str| {
        let dom = view.dom().unwrap();
        let node = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some(id)).unwrap();
        view.resolved_style_ref(node).unwrap().font_family.as_deref().map(alloc::string::String::from)
    };
    assert_eq!(family("a").as_deref(), Some("Own"));
    assert_eq!(family("b"), None);
}

#[test]
fn normal_lines_take_their_height_from_the_font() {
    let mut view = WebView::new_headless(600, 300);
    view.set_html_no_js("<style>p{margin:0;font:20px Page}</style><p id=a>x</p><p id=b style='line-height:1.5'>x</p>");
    let normal = |font| crate::layout::font_metrics(crate::style::FontSize::pixels(20), font, false, false).0;
    assert_eq!((rect(&view, "a").3, rect(&view, "b").3), (normal(0), 30));
    view.register_web_font("Page", crate::SYNTHETIC_AHEM_FONT_ID);
    view.relayout();
    assert_eq!((rect(&view, "a").3, rect(&view, "b").3), (20, 30));
    let dom = view.dom().unwrap();
    let node = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some("a")).unwrap();
    assert_eq!(view.resolved_style_ref(node).unwrap().line_height, 20);
}

#[test]
fn clip_paths_are_read_back() {
    let mut view = WebView::new_headless(400, 300);
    let given = ["circle(40%)", "circle(20px at left 10px)", "circle(at 0 0)", "ellipse(10px 20% at bottom)",
        "polygon(50% 0, 100% 100%, 0 calc(100% - 5px))", "polygon(evenodd, 0 0, 1px 1px)", "inset(5px 10% round 4px)", "circle(1px 2px)", "none"];
    let body: String = given.iter().map(|path| alloc::format!("<p style='clip-path:{path}'>x</p>")).collect();
    view.set_html_no_js(&body);
    view.execute_js(&["window.seen=[...document.querySelectorAll('p')].map(p=>getComputedStyle(p).clipPath).join('|')".into()]);
    let seen = view.js_runtime.eval_with_dom("seen", view.dom_val.as_ref().unwrap()).to_js_string();
    assert_eq!(seen, "circle(40% at 50% 50%)|circle(20px at 0% 10px)|circle(at 0px 0px)|ellipse(10px 20% at 50% 100%)|\
        polygon(50% 0px, 100% 100%, 0px calc(100% - 5px))|polygon(evenodd, 0px 0px, 1px 1px)|inset(5px 10% round 4px)|none|none");
}

#[test]
fn stretched_buttons_keep_their_text_in_the_middle() {
    let mut view = WebView::new_headless(400, 300);
    view.set_html_no_js("<style>button{border:0;padding:0;font:10px/10px a}</style>\
        <div style='display:flex'><button><span>a</span></button><p style='margin:0;height:50px'>b</p></div>\
        <div style='display:grid;height:50px;grid-template-columns:50px'><button><span>c</span></button></div>");
    view.execute_js(&["window.seen=[...document.querySelectorAll('button')].map(b=>b.offsetHeight+' '+\
        (b.firstChild.getBoundingClientRect().top-b.getBoundingClientRect().top)).join('|')".into()]);
    let seen = view.js_runtime.eval_with_dom("seen", view.dom_val.as_ref().unwrap()).to_js_string();
    assert_eq!(seen, "50 20|50 20");
}

#[test]
fn relative_addresses_start_from_the_base_element() {
    let base = |html: &str| crate::html::parse(html).base_url("https://site.test/a/b?c");
    assert_eq!(base("<p>x").as_deref(), None);
    assert_eq!(base("<base target=_top><base href='/x/'><base href='/y/'>").as_deref(), Some("https://site.test/x/"));
    assert_eq!(base("<base href='../z/'>").as_deref(), Some("https://site.test/z/"));
    assert_eq!(base("<base href='data:text/html,'>").as_deref(), None);

    let mut view = WebView::new_headless(400, 300);
    view.set_url("https://site.test/a/b");
    view.set_html_no_js("<base href='//cdn.test/x/'>");
    view.execute_js(&["window.seen=[new Request('y').url,new URL('y',document.baseURI).href].join('|')".into()]);
    let seen = view.js_runtime.eval_with_dom("seen", view.dom_val.as_ref().unwrap()).to_js_string();
    assert_eq!(seen, "https://cdn.test/x/y|https://cdn.test/x/y");
}

#[test]
fn generated_pictures_floats_and_indents_count_in_a_shrunken_box() {
    let mut view = WebView::new_headless(600, 300);
    view.add_image("icon.png", vec![0xffff0000; 144], 12, 12);
    view.set_html_no_js(
        "<style>body{margin:0;font:16px/20px Ahem}a{float:left;clear:left}
        #b::before{content:url(icon.png);margin-right:4px;padding-left:3px}
        #c::before{content:'';float:left;width:30px;height:9px}
        #d{text-indent:22px}#e::after{content:'';float:right;width:10px;height:50px}#e{float:none;display:block;clear:both}</style>
        <a id=a>xx</a><a id=b>xx</a><a id=c>xx</a><a id=d>xx</a><p id=e>xx</p>",
    );
    let width = |id: &str| rect(&view, id).2;
    let text = width("a");
    assert_eq!((width("b"), width("c"), width("d")), (text + 19, text + 30, text + 22));
    // A float stands beside the text and adds no line.
    assert_eq!(rect(&view, "e").3, 20);
}

#[test]
fn empty_inline_elements_have_a_place_and_no_line() {
    let mut view = WebView::new_headless(600, 300);
    view.set_html_no_js(
        "<style>body{margin:0;font:16px/20px Ahem}p{margin:10px 0}</style>
        <p>xx<b id=a><i id=b></i></b></p><p id=c></p><div><span id=d></span></div><p id=e>xx<span></span></p>",
    );
    let (x, text) = (rect(&view, "a").0, rect(&view, "e"));
    assert!(x > 0);
    assert_eq!((rect(&view, "a").2, rect(&view, "b").0), (0, x));
    // Margins meet across the box without a line.
    assert_eq!((rect(&view, "d").1, rect(&view, "d").3, text.1, text.3), (40, 0, 40, 20));
}

#[test]
fn gaps_may_be_shares_of_the_container() {
    let mut view = WebView::new_headless(600, 300);
    view.set_html_no_js(
        "<style>body{margin:0}div{display:flex;width:500px}b{display:block;width:20px;height:10px}
        #g{display:grid;grid-template-columns:20px 20px}#v{flex-direction:column;height:100px}</style>
        <div style='gap:3%'><b></b><b id=a></b></div>
        <div style='gap:3%;column-gap:7px'><b></b><b id=b></b></div>
        <div style='gap:7px;column-gap:calc(1% + 4px)'><b></b><b id=c></b></div>
        <div id=g style='gap:0 10%'><b></b><b id=d></b></div>
        <div id=v style='gap:10%'><b></b><b id=e></b></div>",
    );
    assert_eq!(["a", "b", "c", "d"].map(|id| rect(&view, id).0), [35, 27, 29, 70]);
    assert_eq!(rect(&view, "e").1 - rect(&view, "v").1, 20);
}

#[test]
fn a_scrolling_row_of_fixed_cards_does_not_widen_its_grid() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_no_js("<body style='margin:0'><div style='display:grid;width:500px'><section id=s style='width:100%;max-width:800px'>\
        <div style='display:grid'><div id=r style='display:flex;overflow-x:scroll'>\
        <i style='flex:0 0 300px'></i><i style='flex:0 0 300px'></i><i style='flex:0 0 300px'></i></div></div></section></div>\
        <div id=m style='display:flex;width:max-content'><i style='flex:0 0 300px'></i><i style='flex:0 1 300px'></i></div>");
    assert_eq!(["s", "r", "m"].map(|id| rect(&view, id).2), [500, 500, 300]);
}

#[test]
fn clipped_content_neither_widens_the_page_nor_scrolls() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_no_js(
        "<body style='margin:0'><div style='overflow-x:clip'><p id=a style='margin:10px 0;width:2000px;height:20px'></p></div>\
        <div id=b style='overflow:clip;height:10px'><p style='height:90px'></p></div>",
    );
    // No formatting context of its own: the margins stand outside.
    assert_eq!(rect(&view, "a"), (0, 10, 2000, 20));
    // So does the margin of the paragraph in the second box.
    assert_eq!(rect(&view, "b"), (0, 46, 640, 10));
    fn find(b: &LayoutBox, test: &dyn Fn(&LayoutBox) -> bool) -> bool {
        test(b) || b.children.iter().any(|child| find(child, test))
    }
    let root = view.layout_root_ref().unwrap();
    assert!(find(root, &|b| b.clips_across && !b.overflow_hidden));
    assert!(find(root, &|b| b.overflow_hidden && b.height == 10));
}

#[test]
fn sizes_set_during_an_animation_reach_scripts() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html(
        "<style>@keyframes k{from{opacity:0}to{opacity:1}}#a{animation:k 9s infinite;height:9px}#b{position:absolute;width:50px;height:20px}</style>\
        <div id=a></div><div style='position:relative;width:300px;height:90px'><div id=b></div></div>",
    );
    view.tick(40);
    // The page compares the kept values with fresh ones after each layout.
    for width in [70, 90, 110] {
        view.execute_js(&[format!("document.getElementById('b').style.width='{width}px'")]);
        view.tick(40);
        assert_eq!(rect(&view, "b").2, width);
    }
}

#[test]
fn notices_show_in_a_body_that_is_a_flex_or_grid_container() {
    for display in ["flex", "grid"] {
        let mut view = WebView::new_headless(640, 480);
        view.set_html_no_js(&format!(
            "<style>body{{margin:0;display:{display}}}.w{{top:0;left:0;width:100%;height:100%}}</style>\
            <main style='height:900px'></main><div id=f class=w style='position:fixed'></div>\
            <div id=a class=w style='position:absolute;height:50px'></div>"
        ));
        assert_eq!(rect(&view, "f"), (0, 0, 640, 480), "{display}");
        assert_eq!(rect(&view, "a"), (0, 0, 640, 50), "{display}");
    }
}

#[test]
fn large_stacking_levels_stay_apart() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html(
        "<style>:root{--top:2147483646}div{position:fixed;inset:0}</style>\
        <div id=a style='z-index:9999999'></div><div id=b style='z-index:9999998'></div>\
        <div id=c style='z-index:99999999999'></div><div id=d style='z-index:-9999999'></div>\
        <div id=e style='z-index:var(--top)'></div><div id=f style='z-index:12'></div>",
    );
    view.execute_js(&["document.title=[...document.querySelectorAll('div')].map(e=>getComputedStyle(e).zIndex).join()+' '\
        +document.elementsFromPoint(9,9).slice(0,5).map(e=>e.id).join('')".into()]);
    assert_eq!(view.get_title().as_deref(), Some("9999999,9999998,2147483647,-9999999,2147483646,12 ceabf"));
}

#[test]
fn scripts_ask_for_what_lies_on_top() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html(
        "<style>body{margin:0}div{width:50px;height:50px}.a{position:absolute;left:0;top:0}</style>\
        <div id=low class=a style='z-index:1'><div id=in class=a style='z-index:99'></div></div>\
        <div id=high class=a style='z-index:2'></div><div id=flow></div><div id=under class=a style='z-index:-1'></div>\
        <div id=box style='overflow:hidden;height:10px'><p id=cut style='margin:0;height:90px'></p></div>",
    );
    view.execute_js(&["var n=(x,y)=>document.elementsFromPoint(x,y).map(e=>e.id||e.tagName).join();\
        document.title=n(5,5)+' '+n(5,55)+' '+n(5,70)+' '+document.elementsFromPoint(-1,5).length".into()]);
    assert_eq!(view.get_title().as_deref(), Some("high,in,low,flow,BODY,under,HTML cut,box,BODY,HTML HTML 0"));
}

#[test]
fn rounded_lengths_take_percentages() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_no_js(
        "<style>body{margin:0}#o{display:flex;width:500px;--w:calc((100% - 7*16px)/8.5)}#o>*{flex:0 0 auto}</style><div id=o>\
        <p id=a style='flex-basis:round(nearest,var(--w),1px)'></p><p id=b style='width:round(up,var(--w),10px)'></p>\
        <p id=c style='width:calc(round(down,33%,50px) + 1px)'></p><p id=d style='width:mod(33%,50px)'></p></div>",
    );
    assert_eq!(["a", "b", "c", "d"].map(|id| rect(&view, id).2), [46, 50, 151, 15]);
}

#[test]
fn a_side_ratio_is_about_the_box_that_is_sized() {
    let mut view = WebView::new_headless(1097, 900);
    view.set_html_no_js(
        "<style>body{margin:0}.x{width:300px;aspect-ratio:3/2}.b{box-sizing:border-box}p{height:350px;margin:0}</style>\
        <div id=a class=x style='padding:10px'></div><div id=b class='x b' style='padding:10px'></div>\
        <div id=c class='x b' style='padding-bottom:300px'></div><div id=d class='x b' style='aspect-ratio:auto 3/2;padding:10px'></div>\
        <div id=e class=x><p></p></div><div id=f class=x style='min-height:0'><p></p></div>\
        <div id=g class=x style='overflow:hidden'><p></p></div>\
        <div id=h class='x b' style='width:auto;height:200px;padding:10px;position:absolute'></div>",
    );
    let sizes = ["a", "b", "c", "d", "e", "f", "g", "h"].map(|id| {
        let (_, _, w, h) = rect(&view, id);
        (w, h)
    });
    assert_eq!(sizes, [(320, 220), (300, 200), (300, 300), (300, 207), (300, 350), (300, 200), (300, 200), (300, 200)]);
}

#[test]
fn items_across_flexible_columns_have_no_automatic_width() {
    let mut view = WebView::new_headless(1097, 900);
    view.set_html_no_js(
        "<style>body{margin:0}.g{display:grid;grid-template-columns:repeat(3,1fr);width:300px}p{width:500px;height:9px;margin:0}</style>\
        <div class=g><div id=a style='grid-column:span 3'><p></p></div></div><div class=g><div id=b><p></p></div></div>",
    );
    assert_eq!([rect(&view, "a").2, rect(&view, "b").2], [300, 500]);
}

#[test]
fn rounding_does_not_break_a_line_of_boxes() {
    let mut view = WebView::new_headless(1097, 900);
    view.set_html_no_js(
        "<style>body{margin:0}.g{display:flex;flex-wrap:wrap;column-gap:1.92rem;width:992px}.g>*{width:calc(50% - 0.96rem);height:9px}</style>\
        <div class=g><p id=a></p><p id=b></p></div><div class=g style='column-gap:34px'><p></p><p id=c></p></div>",
    );
    assert_eq!([rect(&view, "a").1 == rect(&view, "b").1, rect(&view, "c").0 > 0], [true, false]);
}

#[test]
fn a_picture_as_high_as_its_box_gives_the_box_its_width() {
    let mut view = WebView::new_headless(1097, 900);
    view.set_html_no_js(
        "<style>body{margin:0}canvas{display:block;height:100%;width:auto}.r{display:flex;width:600px;height:60px}.h{height:100%}</style>\
        <div class=r><a id=a class=h><canvas width=400 height=200></canvas></a></div>\
        <div class=r><a id=b style='padding:10px 0'><canvas width=400 height=200></canvas></a></div>\
        <div class=r><a id=c class=h style='display:flex;align-items:center'><i style='display:flex;height:40px;padding:5px 0;box-sizing:border-box'><canvas width=400 height=200></canvas></i></a></div>\
        <div class=r style='height:auto'><a id=d><canvas width=400 height=200></canvas></a></div>",
    );
    assert_eq!(["a", "b", "c", "d"].map(|id| rect(&view, id).2), [120, 80, 60, 400]);
}

#[test]
fn a_sticky_box_can_be_moved_by_a_transform() {
    let mut view = WebView::new_headless(1097, 900);
    view.set_html_no_js(
        "<style>body{margin:0;color:#111}header{position:sticky;top:64px;height:64px;transform:translateY(-64px)}:where(a){color:currentColor}</style>\
        <header id=a></header><a id=b href=/x>x</a><p style='height:3000px'></p>",
    );
    assert_eq!(rect(&view, "a").1, 0);
    view.execute_js(&[String::from("document.title = getComputedStyle(document.getElementById('b')).color")]);
    assert_eq!(view.get_title().as_deref(), Some("rgb(17, 17, 17)"));
}

/// Font Awesome gives its icons `height="1em"` and sets the font by a class.
#[test]
fn drawings_sized_in_em_follow_their_own_font() {
    let mut page = WebView::new_headless(400, 300);
    page.set_html(r#"<!DOCTYPE html><style>body{font-size:14px}.x3{font-size:3em}.h{height:9px}</style>
        <svg class=x3 height="1em" viewBox="0 0 5 10"></svg><svg class=x3 height="2em" width="1em" viewBox="0 0 5 10"></svg>
        <svg style="font-size:20px" height="1em" viewBox="0 0 5 10"></svg><svg class="x3 h" height="1em" viewBox="0 0 5 10"></svg>
        <svg class=x3 height="30" viewBox="0 0 5 10"></svg><svg height="1em" viewBox="0 0 5 10"></svg>"#);
    page.eval_js_for_devtools("[...document.querySelectorAll('svg')].map(e => { const r = e.getBoundingClientRect(); return Math.round(r.width) + 'x' + Math.round(r.height) }).join(' ')");
    assert_eq!(page.js_console().last().unwrap(), "< 21x42 42x84 10x20 5x9 15x30 7x14");
}

/// `align` of a row or a row group counts for its cells and moves their blocks.
#[test]
fn rows_align_the_blocks_of_their_cells() {
    let mut page = WebView::new_headless(800, 600);
    page.set_html_no_js(r#"<style>body{margin:0}td{padding:0}</style><table style="width:600px" cellspacing=0>
        <tr align=center><td><div id=a style="width:100px">x</div><table id=b style="width:200px;text-align:left"><tr><td>x</table></tr>
        <tbody align=right><tr><td><div id=c style="width:50px">y</div></table>"#);
    assert_eq!(["a", "b", "c"].map(|id| rect(&page, id).0), [250, 200, 550]);
}

/// A generated block in an inline element splits its line and is shown.
#[test]
fn inline_elements_show_their_generated_blocks() {
    let mut page = WebView::new_headless(400, 300);
    page.set_html_no_js(r#"<style>body{margin:0}i:before{content:"";display:block;width:20px;height:20px;margin:0 0 3px 4px;background:red}
        .t:after{content:"";display:block;height:5px}</style><div id=a><i></i></div><div id=b><i></i></div><div id=c><span class=t>x</span></div><div id=d>x</div>"#);
    let [a, b, c, d] = ["a", "b", "c", "d"].map(|id| rect(&page, id));
    assert_eq!([a.3, b.1, b.3, c.3], [23, 23, 23, d.3 + 5]);
}

/// `content: url()` replaces an element, also one without a source.
#[test]
fn pictures_named_by_content_are_wanted_and_shown() {
    let mut page = WebView::new_headless(400, 300);
    page.set_html_no_js(r#"<style>.k{content:url("https://example.test/k.png")}</style><img class=k id=a alt=Logo><div class=k id=b>t</div>"#);
    assert_eq!(page.style_image_urls().filter(|(_, src, _)| *src == "https://example.test/k.png").count(), 2);
    page.add_image("https://example.test/k.png", vec![0xFF00FF00; 60 * 20], 60, 20);
    page.relayout();
    assert_eq!(["a", "b"].map(|id| { let r = rect(&page, id); (r.2, r.3) }), [(60, 20); 2]);
}

/// Comments may stand anywhere before a block, also inside of a condition.
#[test]
fn comments_in_conditions_and_selectors_are_left_out() {
    let mut page = WebView::new_headless(800, 600);
    page.set_html_no_js(r#"<style>div{width:10px}
        @media screen and
        /*(min-width: 9992px)*/
        (min-width: 40em) { #a { width: 20px } }
        @media /* , { } */ (max-width: 90em) { #b { width: 30px } }
        @supports /* no */ (display: flex) { #c { width: 40px } }
        #d/* one { */.x, /* two */ #e { width: 50px }</style>
        <div id=a></div><div id=b></div><div id=c></div><div id=d class=x></div><div id=e></div>"#);
    assert_eq!(["a", "b", "c", "d", "e"].map(|id| rect(&page, id).2), [20, 30, 40, 50, 50]);
}
