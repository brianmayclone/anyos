fn normalize_stylesheet_input(css: &str) -> &str {
    let mut text = css.trim();
    if let Some(stripped) = text.strip_prefix("<!--") {
        text = stripped.trim_start();
    }
    if let Some(stripped) = text.strip_suffix("-->") {
        text = stripped.trim_end();
    }
    if let Some(stripped) = text.strip_prefix("<![CDATA[") {
        text = stripped.trim_start();
    }
    if let Some(stripped) = text.strip_suffix("]]>") {
        text = stripped.trim_end();
    }
    text
}

pub fn parse_stylesheet(css: &str) -> Stylesheet {
    crate::debug_surf!("[css] parse_stylesheet: {} bytes", css.len());
    let ast = parse_stylesheet_ast(normalize_stylesheet_input(css));
    let mut sheet = Stylesheet {
        user_agent: false,
        source_order: Vec::new(),
        owned_by: None,
        rules: Vec::new(),
        layer_order: Vec::new(),
        media_rules: Vec::new(),
        keyframes: Vec::new(),
        imports: Vec::new(),
        font_faces: Vec::new(),
        properties: Vec::new(),
    };
    lower_ast_items(&ast.items, &Surroundings::default(), &mut sheet);
    drop_partial_faces(&mut sheet.font_faces);
    crate::debug_surf!(
        "[css] parse_stylesheet done: {} rules, {} @media, {} @keyframes, {} imports",
        sheet.rules.len(),
        sheet.media_rules.len(),
        sheet.keyframes.len(),
        sheet.imports.len()
    );
    sheet
}

/// Everything around a rule that decides whether and how it applies.
#[derive(Clone, Default)]
struct Surroundings {
    layer: Option<String>,
    media: Option<MediaQuery>,
    container: Option<ContainerQuery>,
    /// Selectors of the enclosing style rule.
    parent: Option<String>,
}

impl Surroundings {
    fn add(&self, selectors: Vec<Selector>, declarations: Vec<Declaration>, sheet: &mut Stylesheet) {
        if sheet.rules.len() >= MAX_CSS_RULES {
            return;
        }
        let rule = Rule {
            selectors: selectors.into(),
            declarations: declarations.into(),
            layer_name: self.layer.clone(),
            layer_index: None,
            container_query: self.container.clone(),
        };
        if self.media.is_none() {
            sheet.rules.push(rule);
        } else if let Some(block) = sheet.media_rules.last_mut() {
            block.rules.push(rule);
        }
    }

    /// Later rules belong to a new block of the current media queries.
    fn open_block(&self, sheet: &mut Stylesheet) {
        if let Some(query) = &self.media {
            sheet.media_rules.push(MediaRule { insert_at: sheet.rules.len(), query: query.clone(), rules: Vec::new() });
        }
    }
}

fn lower_ast_items(items: &[CssSyntaxNode], around: &Surroundings, sheet: &mut Stylesheet) {
    for item in items {
        match item {
            CssSyntaxNode::QualifiedRule(node) => lower_qualified_rule_ast(node, around, sheet),
            CssSyntaxNode::AtRule(node) => lower_at_rule_ast(node, around, sheet),
        }
    }
}
