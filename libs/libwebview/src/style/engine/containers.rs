// Size containers, https://www.w3.org/TR/css-contain-3/#container-queries
//
// The answer to a container query follows from the layout, which needs the
// styles. The first pass estimates the sizes from the styles alone. The page
// then compares them with those of its layout and repeats both where needed.

/// Sizes of the containers of one document.
#[derive(Clone, Default)]
struct Containers {
    /// Of the content, from the last layout.
    measured: BTreeMap<NodeId, (i32, i32)>,
    /// What the last style pass went by, with whether the height counts.
    used: BTreeMap<NodeId, (i32, i32, bool)>,
    /// The size of these has changed since.
    stale: BTreeSet<NodeId>,
}

impl StyleReuse {
    /// Take over the sizes of the finished layout. Returns whether the last
    /// style pass was wrong about one of them.
    pub(crate) fn measure_containers(&mut self, root: &crate::LayoutBox) -> bool {
        let known = &mut self.containers;
        if known.used.is_empty() {
            return false;
        }
        let mut found = BTreeSet::new();
        let mut open = vec![root];
        while let Some(bx) = open.pop() {
            open.extend(&bx.children);
            let Some(id) = bx.node_id.filter(|id| known.used.contains_key(id)) else { continue };
            // Lines and other parts repeat the number of their element.
            if bx.text.is_some() || matches!(bx.box_type, crate::layout::BoxType::LineBox) || !found.insert(id) {
                continue;
            }
            let width = bx.width - bx.padding.left - bx.padding.right - bx.border_left_width - bx.border_right_width;
            let height = bx.height - bx.padding.top - bx.padding.bottom - bx.border_top_width - bx.border_bottom_width;
            let size = (width.max(0), height.max(0));
            let (used_width, used_height, tall) = known.used[&id];
            known.measured.insert(id, size);
            if used_width != size.0 || tall && used_height != size.1 {
                known.stale.insert(id);
            }
        }
        !known.stale.is_empty()
    }
}

#[derive(Clone)]
struct ActiveContainer {
    /// In the tree. All that follows deeper is inside.
    depth: u32,
    names: Vec<String>,
    inline_size: i32,
    block_size: i32,
    /// Whether its height does not depend on the content.
    tall: bool,
}

fn push_container(
    active: &mut Vec<ActiveContainer>,
    depth: u32,
    style: &ComputedStyle,
    viewport_width: i32,
    viewport_height: i32,
    id: NodeId,
    known: &mut Containers,
) {
    if matches!(style.container_type, ContainerTypeVal::InlineSize | ContainerTypeVal::Size) {
        let (inline, block) = active
            .last()
            .map_or((viewport_width, viewport_height), |outer| (outer.inline_size, outer.block_size));
        let tall = matches!(style.container_type, ContainerTypeVal::Size);
        let (inline_size, block_size) = match known.measured.get(&id) {
            Some(&(width, height)) => (width, if tall { height } else { block }),
            None => (estimated_content_inline_size(style, inline), if tall { estimated_content_block_size(style, block) } else { block }),
        };
        known.used.insert(id, (inline_size, block_size, tall));
        active.push(ActiveContainer { depth, names: style.container_names.clone(), inline_size, block_size, tall });
    }
}

fn estimated_content_inline_size(style: &ComputedStyle, available_inline_size: i32) -> i32 {
    let border_pad = style.padding_left
        + style.padding_right
        + style.border_left.width
        + style.border_right.width;
    let margin = style.margin_left.max(0) + style.margin_right.max(0);
    let base = if let Some(width) = style.width {
        width
    } else if let Some(pct) = style.width_pct {
        crate::css::deferred::percent_of(available_inline_size.max(0), pct)
    } else if let Some((px, pct)) = style.mixed.width_calc {
        px / 100 + crate::css::deferred::percent_of(available_inline_size.max(0), pct)
    } else {
        (available_inline_size - margin).max(0)
    };
    if style.box_sizing == BoxSizing::BorderBox {
        (base - border_pad).max(0)
    } else {
        base.max(0)
    }
}

fn estimated_content_block_size(style: &ComputedStyle, available_block_size: i32) -> i32 {
    let border_pad = style.padding_top
        + style.padding_bottom
        + style.border_top.width
        + style.border_bottom.width;
    let base = if let Some(height) = style.height {
        height
    } else if let Some(pct) = style.height_pct {
        crate::css::deferred::percent_of(available_block_size.max(0), pct)
    } else if let Some((px, pct)) = style.mixed.height_calc {
        px / 100 + crate::css::deferred::percent_of(available_block_size.max(0), pct)
    } else {
        available_block_size.max(0)
    };
    if style.box_sizing == BoxSizing::BorderBox {
        (base - border_pad).max(0)
    } else {
        base.max(0)
    }
}

/// `value_of` gives the custom properties of the nearest element that can be
/// a container: everything is one for `style()`.
fn container_query_matches(
    query: &ContainerQuery,
    containers: &[ActiveContainer],
    value_of: &dyn Fn(&str) -> Option<String>,
) -> bool {
    let condition = &query.condition;
    let (size, height) = (condition.asks_size(), condition.asks_height());
    let container = containers.iter().rev().filter(|container| container.tall || !height).find(|container| {
        query.name.as_ref().is_none_or(|wanted| container.names.iter().any(|name| eq_ignore_ascii_case(name, wanted)))
    });
    // Only containers for sizes are known by name.
    if container.is_none() && (size || query.name.is_some()) {
        return false;
    }
    let (width, height) = container.map_or((0, 0), |container| (container.inline_size, container.block_size));
    let style = |name: &str, wanted: Option<&str>| {
        if query.name.is_some() {
            return None;
        }
        let value = value_of(name);
        Some(match wanted {
            Some(wanted) => value.is_some_and(|value| value == wanted),
            None => value.is_some(),
        })
    };
    condition.evaluate_with(width as f32, height as f32, &style) == Some(true)
        && query.outer.as_ref().is_none_or(|outer| container_query_matches(outer, containers, value_of))
}

/// The custom properties whose values decide about a query.
fn query_references(query: &ContainerQuery) -> u64 {
    let mut bits = 0;
    query.condition.each_custom_property(&mut |name| bits |= variable_bit(name));
    bits | query.outer.as_ref().map_or(0, |outer| query_references(outer))
}

#[cfg(test)]
mod container_tests {
    #[test]
    fn rules_can_ask_for_the_language() {
        let mut page = crate::WebView::new_headless(400, 300);
        page.set_html("<html lang=de-AT><style>p{margin:0;height:10px}html{&:is(:lang(de),:lang(fr)){p{height:20px}}}\
            p:lang(en,'fr'){height:30px!important}p:lang(d){height:40px!important}p:not(:lang('de')){width:50px}</style>\
            <p id=a></p><div id=box lang=en-GB><p id=b></p></div>");
        let size = |page: &mut crate::WebView, id: &str| {
            page.eval_js_for_devtools(&alloc::format!(
                "(r=>r.width+'x'+r.height)(document.getElementById('{id}').getBoundingClientRect())"));
            page.js_console().last().cloned().unwrap()
        };
        assert_eq!(size(&mut page, "a"), "< 384x20");
        assert_eq!(size(&mut page, "b"), "< 50x30");
        page.eval_js_for_devtools("document.getElementById('box').lang='de'");
        assert_eq!(size(&mut page, "b"), "< 384x20");
    }

    #[test]
    fn queries_ask_for_custom_properties() {
        let mut page = crate::WebView::new_headless(400, 300);
        page.set_html("<style>:root{--Up: yes}p{margin:0;height:10px;@container style(--Up: yes){height:20px}}\
            @container style(--Up: no){#a{width:50px}}@container style(--Up){#a{width:60px}}\
            @container style(--up){#b{width:70px}}@container not style(--other){#c{width:80px}}</style>\
            <p id=a></p><div id=box style='--Up:no'><p id=b></p></div><p id=c>");
        let size = |page: &mut crate::WebView, id: &str| {
            page.eval_js_for_devtools(&alloc::format!(
                "(r=>r.width+'x'+r.height)(document.getElementById('{id}').getBoundingClientRect())"));
            page.js_console().last().cloned().unwrap()
        };
        assert_eq!(size(&mut page, "a"), "< 60x20");
        assert_eq!(size(&mut page, "b"), "< 384x10");
        assert_eq!(size(&mut page, "c"), "< 80x20");
        page.eval_js_for_devtools("document.getElementById('box').style.setProperty('--Up','yes')");
        assert_eq!(size(&mut page, "b"), "< 384x20");
    }

    #[test]
    fn queries_ask_for_the_size_in_the_layout() {
        let mut page = crate::WebView::new_headless(400, 300);
        page.set_html_no_js("<style>body{margin:0}.g{display:grid;grid-template-columns:100px 1fr}.c{container-type:inline-size}\
            p{margin:0;height:10px}@container (min-width:200px){p{height:20px}.c .c{width:150px}}\
            @container (min-width:140px) and (max-width:160px){p{height:30px}}\
            i{display:block;height:10cqw}b{display:block;height:1px}</style><body><div class=g>\
            <div class=c><p id=a></p><i id=d></i></div><div class=c><p id=b></p><i id=e></i><div class=c><p id=c></p></div></div>\
            </div></body>");
        let height = |page: &crate::WebView, name: &str| {
            let dom = page.dom().unwrap();
            let id = (0..dom.nodes.len()).find(|&id| dom.attr(id, "id") == Some(name)).unwrap();
            page.node_bounds(id).map_or(0, |bounds| bounds.3)
        };
        assert_eq!(["a", "b", "c", "d", "e"].map(|name| height(&page, name)), [10, 20, 30, 10, 30]);
        // The same again after a change of the outer width alone.
        page.execute_js(&[alloc::string::String::from("document.querySelector('.g').style.width = '250px'")]);
        assert_eq!(["a", "b", "c", "d", "e"].map(|name| height(&page, name)), [10, 30, 30, 10, 15]);
    }
}
