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
                .and_then(|s| s.content.as_deref()),
            before
        );
        assert_eq!(
            pseudo.after[id].as_ref().and_then(|s| s.content.as_deref()),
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
        assert_eq!(pseudo.before[id].as_ref().and_then(|s| s.content.as_deref()), Some(before));
        assert_eq!(pseudo.after[id].as_ref().and_then(|s| s.content.as_deref()), after);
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
    assert_eq!(view.resolved_style_ref(body).unwrap().font_size, 14);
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
fn positioned_generated_content_paints_once_without_advancing_flow() {
    let mut view = WebView::new_headless(640, 480);
    view.set_html_no_js(
        r#"<style>body{margin:0}body::after{content:"badge";position:absolute;left:4px;top:3px}
        section{position:relative;margin-left:10px;height:40px}
        section::before{content:"tag";position:absolute;right:5px;top:8px;width:50px}
        section::after{content:"hidden";display:none}</style><body>
        <div></div>
        <section id="strip">label</section>
        <main id="next"></main>
        </body>"#,
    );
    assert_eq!(rect(&view, "strip"), (10, 0, 630, 40));
    assert_eq!(rect(&view, "next").1, 40);
    let root = view.layout_root_ref().unwrap();
    let (x, y, ..) = text_rect(root, "badge").unwrap();
    assert_eq!((x, y), (4, 3));
    let (x, y, ..) = text_rect(root, "tag").unwrap();
    assert_eq!((x, y), (585, 8));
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
