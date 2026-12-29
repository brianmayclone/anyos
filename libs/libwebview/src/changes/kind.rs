//! What a change of the document asks for: painting, layout or styles.
use super::*;

impl WebView {
    /// The content of an inline element has no box around it that could carry
    /// its opacity. The layout hands it to each part.
    pub(crate) fn shares_its_line(&self, dom: &dom::Dom, id: usize) -> bool {
        self.resolved_styles_cache.get(id).is_some_and(|style| style.display == style::Display::Inline)
            && dom.nodes.get(id).is_some_and(|node| !node.children.is_empty())
    }

    pub(crate) fn classify_pending_mutations(&self, dom: &dom::Dom) -> MutationImpact {
        let mut impact = MutationImpact::None;
        for m in &self.js_runtime.mutations {
            match m {
                js::DomMutation::SetCookie { .. }
                | js::DomMutation::RememberRadioFocus { .. }
                | js::DomMutation::FormSubmit { .. }
                | js::DomMutation::ChooseFiles { .. }
                | js::DomMutation::FormReset { .. } => {}
                js::DomMutation::SetScrollTop { .. } | js::DomMutation::SetScrollLeft { .. } => {
                    if impact == MutationImpact::None {
                        impact = MutationImpact::Paint;
                    }
                }
                js::DomMutation::SetStyleProperty { node_id, property, value } => {
                    // The document canvas can extend beyond the element's box.
                    // Recompute the propagated color instead of repainting only
                    // the body's occupied tile range.
                    if matches!(property.as_str(), "background" | "background-color")
                        && self.js_runtime.resolve_style_node(*node_id)
                            .filter(|&id| id < dom.nodes.len())
                            .is_some_and(|id| matches!(dom.tag(id), Some(dom::Tag::Html | dom::Tag::Body)))
                    {
                        return MutationImpact::LayoutRestyle;
                    }
                    // Removal may expose an inherited or stylesheet value.
                    if value.trim().is_empty() {
                        return MutationImpact::LayoutRestyle;
                    }
                    if property == "opacity" && self.js_runtime.resolve_style_node(*node_id).is_some_and(|id| self.shares_its_line(dom, id)) {
                        return MutationImpact::LayoutRestyle;
                    }
                    if Self::style_property_is_paint_only(property) {
                        if impact == MutationImpact::None {
                            impact = MutationImpact::Paint;
                        }
                    } else if Self::style_property_can_reuse_cached_styles(property) {
                        impact = MutationImpact::LayoutReuseStyles;
                    } else {
                        return MutationImpact::LayoutRestyle;
                    }
                }
                js::DomMutation::SetAttribute { name, .. }
                | js::DomMutation::RemoveAttribute { name, .. } => {
                    if self.mutation_is_form_state_attribute(m) {
                        if impact == MutationImpact::None {
                            impact = MutationImpact::Paint;
                        }
                        continue;
                    }
                    impact = if self.attribute_change_requires_style_recalc(name) {
                        MutationImpact::LayoutRestyle
                    } else {
                        MutationImpact::LayoutReuseStyles
                    };
                    if impact == MutationImpact::LayoutRestyle {
                        return impact;
                    }
                }
                _ => return MutationImpact::LayoutRestyle,
            }
        }
        impact
    }

    fn mutation_is_form_state_attribute(&self, mutation: &js::DomMutation) -> bool {
        let Some(dom) = self.dom_val.as_ref() else {
            return false;
        };
        let (node_id, name) = match mutation {
            js::DomMutation::SetAttribute { node_id, name, .. }
            | js::DomMutation::RemoveAttribute { node_id, name } => (*node_id, name.as_str()),
            _ => return false,
        };
        let Ok(node_id) = usize::try_from(node_id) else {
            return false;
        };
        if node_id >= dom.nodes.len() {
            return false;
        }

        let attr = name.trim().to_ascii_lowercase();
        match attr.as_str() {
            "value" => matches!(dom.tag(node_id), Some(dom::Tag::Input | dom::Tag::Textarea)),
            "checked" => dom.tag(node_id) == Some(dom::Tag::Input),
            "selected" => dom.tag(node_id) == Some(dom::Tag::Option),
            _ => false,
        }
    }

    fn attribute_change_requires_style_recalc(&self, name: &str) -> bool {
        let n = name.trim().to_ascii_lowercase();
        // The inline `style` attribute always rewrites computed style.
        // Private marks stand for states that selectors ask for.
        if n == "style" || n.starts_with('\0') {
            return true;
        }
        // Attributes consulted directly by style resolution — UA overrides
        // (`[hidden]`, `<input type=hidden>`, `<dialog open>`), presentational
        // hints (`align`), and the backing state read while matching structural
        // / form pseudo-classes (`:disabled`, `:required`, …).  These affect the
        // computed style regardless of whether an author selector names them, so
        // they always force a restyle.  Kept deliberately over-inclusive: an
        // unnecessary restyle is cheap, a missed one is a correctness bug.
        if attr_is_style_affecting(&n) {
            return true;
        }
        // Otherwise only attributes that some *active* selector keys on can
        // change styling.  This is the common framework case — toggling
        // `data-*` / `aria-*` that no rule references skips the restyle.  Until
        // the stylesheets are prepared we cannot know, so stay conservative.
        match self.prepared_stylesheets.as_ref() {
            Some(prepared) => prepared.attribute_can_affect_style(&n),
            None => true,
        }
    }

    /// Rebuild the CSS rule indexes only when a mutation can change the
    /// stylesheet text or its place in document order. Mutating a class or
    /// inline declaration changes matching, not the set of available rules.
    pub(crate) fn mutations_may_change_stylesheets(mutations: &[js::DomMutation]) -> bool {
        use js::DomMutation::*;
        mutations.iter().any(|mutation| {
            if let SetAttribute { name, .. } | RemoveAttribute { name, .. } = mutation {
                return ["media", "rel", "disabled"].iter().any(|known| name.eq_ignore_ascii_case(known));
            }
            matches!(
                mutation,
                StyleSheetChanged
                    | SetTextContent { .. }
                    | SetInnerHTML { .. }
                    | SetOuterHTML { .. }
                    | AppendChild { .. }
                    | InsertBefore { .. }
                    | ReplaceChild { .. }
                    | RemoveChild { .. }
                    | RemoveNode { .. }
            )
        })
    }

    pub(crate) fn can_reuse_cached_styles_for_mutations(
        &self,
        dom: &dom::Dom,
        mutations: &[js::DomMutation],
    ) -> bool {
        if self.resolved_styles_cache.len() != dom.nodes.len()
            || self.resolved_pseudo_styles.before.len() != dom.nodes.len()
            || self.resolved_pseudo_styles.after.len() != dom.nodes.len()
        {
            return false;
        }
        mutations.iter().all(|m| match m {
            js::DomMutation::RemoveNode { .. } => true,
            js::DomMutation::SetStyleProperty { property, .. } => {
                Self::style_property_can_reuse_cached_styles(property)
            }
            js::DomMutation::SetAttribute { name, .. }
            | js::DomMutation::RemoveAttribute { name, .. } => {
                !self.attribute_change_requires_style_recalc(name)
            }
            _ => false,
        })
    }

    pub(crate) fn style_property_can_reuse_cached_styles(property: &str) -> bool {
        matches!(
            property.trim().to_ascii_lowercase().as_str(),
            "display"
                | "width"
                | "height"
                | "min-width"
                | "max-width"
                | "min-height"
                | "max-height"
                | "margin"
                | "margin-top"
                | "margin-right"
                | "margin-bottom"
                | "margin-left"
                | "padding"
                | "padding-top"
                | "padding-right"
                | "padding-bottom"
                | "padding-left"
                | "border"
                | "border-top"
                | "border-right"
                | "border-bottom"
                | "border-left"
                | "border-width"
                | "border-style"
                | "border-radius"
                | "border-top-width"
                | "border-right-width"
                | "border-bottom-width"
                | "border-left-width"
                | "border-top-style"
                | "border-right-style"
                | "border-bottom-style"
                | "border-left-style"
                | "box-sizing"
                | "overflow"
                | "overflow-x"
                | "overflow-y"
                | "position"
                | "top"
                | "right"
                | "bottom"
                | "left"
                | "z-index"
                | "float"
                | "clear"
                | "flex"
                | "flex-grow"
                | "flex-shrink"
                | "flex-basis"
                | "flex-direction"
                | "flex-wrap"
                | "justify-content"
                | "align-items"
                | "align-self"
                | "align-content"
                | "order"
                | "grid-gap"
                | "grid-row-gap"
                | "grid-column-gap"
                | "gap"
                | "row-gap"
                | "column-gap"
                | "grid-template"
                | "grid-template-rows"
                | "grid-template-columns"
                | "grid-template-areas"
        )
    }

    fn style_property_is_paint_only(property: &str) -> bool {
        // Visibility is inherited. Restyle the subtree so descendants and
        // their hit regions follow the parent while explicit overrides survive.
        matches!(
            property.trim().to_ascii_lowercase().as_str(),
            "color"
                | "background"
                | "background-color"
                | "opacity"
                | "border-color"
                | "border-top-color"
                | "border-right-color"
                | "border-bottom-color"
                | "border-left-color"
                | "outline-color"
                | "text-decoration-color"
        )
    }
}
