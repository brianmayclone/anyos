fn register_layer_name(full_name: &str, layer_order: &mut Vec<String>) {
    if full_name.is_empty() {
        return;
    }
    if !layer_order.iter().any(|name| name == full_name) {
        layer_order.push(String::from(full_name));
    }
}

fn qualify_layer_name(name: &str, parent: Option<&str>) -> String {
    let name = name.trim();
    if name.is_empty() {
        return String::new();
    }
    if let Some(parent_name) = parent {
        let mut full = String::from(parent_name);
        full.push('.');
        full.push_str(name);
        full
    } else {
        String::from(name)
    }
}

fn register_layer_statement(name_text: &str, parent: Option<&str>, layer_order: &mut Vec<String>) {
    for raw_name in name_text.split(',') {
        let full_name = qualify_layer_name(raw_name.trim(), parent);
        register_layer_name(&full_name, layer_order);
    }
}

fn resolve_layer_block_name(
    name_text: &str,
    parent: Option<&str>,
    layer_order: &mut Vec<String>,
) -> String {
    let trimmed = name_text.trim();
    if trimmed.is_empty() {
        // Every unnamed layer is one of its own, also between sheets.
        static UNNAMED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
        let number = UNNAMED.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        let full = qualify_layer_name(&alloc::format!("__anon_layer_{number}"), parent);
        register_layer_name(&full, layer_order);
        return full;
    }

    let full_name = qualify_layer_name(trimmed, parent);
    register_layer_name(&full_name, layer_order);
    full_name
}

/// Put nested layers directly in front of the rules of the layer around them.
pub(crate) fn arrange_layers(names: &[String]) -> Vec<String> {
    fn visit(names: &[String], parent: Option<&str>, out: &mut Vec<String>) {
        let mut seen: Vec<&str> = Vec::new();
        for name in names {
            let start = match parent {
                Some(parent) => match name.strip_prefix(parent) {
                    Some(rest) if rest.starts_with('.') => parent.len() + 1,
                    _ => continue,
                },
                None => 0,
            };
            let end = name[start..].find('.').map_or(name.len(), |at| start + at);
            if !seen.contains(&&name[..end]) {
                seen.push(&name[..end]);
            }
        }
        for name in seen {
            visit(names, Some(name), out);
            out.push(String::from(name));
        }
    }
    let mut out = Vec::with_capacity(names.len());
    visit(names, None, &mut out);
    out
}

#[test]
fn nested_layers_come_before_their_parent() {
    let sheet = parse_stylesheet("@layer a, b; @layer a { @layer x { p { color: red } } } @layer b.y, c;");
    let order = arrange_layers(&sheet.layer_order);
    assert_eq!(order, ["a.x", "a", "b.y", "b", "c"]);
}
