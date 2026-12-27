/// What an element looks like without the cascade layer that is being
/// applied, for `revert-layer`
/// (https://www.w3.org/TR/css-cascade-5/#revert-layer).
#[derive(Default)]
struct Below {
    /// Only few rules ask. For all others nothing is kept.
    wanted: bool,
    layer: Option<(i32, usize)>,
    style: Option<alloc::boxed::Box<(ComputedStyle, u32)>>,
}

impl Below {
    fn wanted_by(wanted: bool) -> Self {
        Self { wanted, ..Self::default() }
    }

    /// Each round of the cascade starts again with the lowest layer.
    fn restart(&mut self) {
        self.layer = None;
    }

    /// Called ahead of the declarations of a rule, in the order of the cascade.
    fn enter(&mut self, layer: impl FnOnce() -> (i32, usize), style: &ComputedStyle, set_flags: u32) {
        if !self.wanted {
            return;
        }
        let layer = layer();
        if self.layer != Some(layer) {
            self.layer = Some(layer);
            self.style = Some(alloc::boxed::Box::new((style.clone(), set_flags)));
        }
    }

    fn get(&self) -> Option<&(ComputedStyle, u32)> {
        self.style.as_deref()
    }
}

/// The `style` attribute comes after all layers of rules.
const INLINE_LAYER: (i32, usize) = (i32::MAX, usize::MAX);

fn reverts_layer(decl: &Declaration) -> bool {
    match &decl.value {
        CssValue::Keyword(text) => text.contains("revert-layer"),
        CssValue::Var(..) => custom_property_value_to_string(&decl.value).is_some_and(|text| text.contains("revert-layer")),
        _ => false,
    }
}
