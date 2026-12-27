//! Styles of the page with the current animation values on top.

use crate::style::ComputedStyle;
use alloc::{sync::Arc, vec::Vec};

/// Kept between passes. Copying the styles of every node for each frame costs
/// more than the frame itself.
#[derive(Default)]
pub(crate) struct AnimatedStyles {
    /// Style pass that `styles` follows, or 0 if that is not known.
    pass: u64,
    pub(crate) styles: Arc<Vec<ComputedStyle>>,
    /// Nodes whose entries carry animation values.
    pub(crate) altered: Vec<usize>,
    /// Nodes inside of those that inherit such a value.
    pub(crate) passed: Vec<usize>,
}

impl AnimatedStyles {
    /// Make the entries equal to `base`, the result of `pass`. `replaced`
    /// lists what that pass changed compared with the one before.
    pub(crate) fn follow(
        &mut self,
        base: &Arc<Vec<ComputedStyle>>,
        pass: u64,
        replaced: Option<&[(usize, ComputedStyle)]>,
    ) {
        let changed = match replaced {
            _ if pass == 0 || self.pass == 0 || self.styles.len() > base.len() => None,
            _ if self.pass == pass && self.styles.len() == base.len() => Some(&[][..]),
            Some(replaced) if self.pass + 1 == pass => Some(replaced),
            _ => None,
        };
        self.pass = pass;
        let Some(changed) = changed else {
            self.styles = Arc::clone(base);
            return;
        };
        let styles = Arc::make_mut(&mut self.styles);
        let known = styles.len();
        for id in self.altered.drain(..).chain(self.passed.drain(..)).chain(changed.iter().map(|(id, _)| *id)) {
            if id < known {
                styles[id].clone_from(&base[id]);
            }
        }
        styles.extend_from_slice(&base[known..]);
    }

    /// `::before` and `::after` inherit from their elements like children.
    pub(crate) fn pass_to_generated(&self, generated: &mut crate::style::PseudoStyles) {
        for &id in self.altered.iter().chain(&self.passed) {
            let Some(owner) = self.styles.get(id) else { continue };
            for style in [generated.before.get_mut(id), generated.after.get_mut(id)].into_iter().flatten().flatten() {
                let color = if style.own_color { style.color } else { owner.color };
                let visibility = if style.own_visibility { style.visibility } else { owner.visibility };
                if (style.color, style.visibility) != (color, visibility) {
                    let style = Arc::make_mut(style);
                    (style.color, style.visibility) = (color, visibility);
                }
            }
        }
    }
}

/// Values that the content of an element takes over from it.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Inherited {
    visibility: crate::style::Visibility,
    color: u32,
}

impl Inherited {
    pub(crate) fn of(style: &ComputedStyle) -> Self {
        Self { visibility: style.visibility, color: style.color }
    }

    /// Give the new values of `node` to the elements inside that have none of
    /// their own.
    pub(crate) fn pass_on(self, dom: &crate::dom::Dom, node: usize, styles: &mut [ComputedStyle], passed: &mut Vec<usize>) {
        let now = Self::of(&styles[node]);
        if now == self {
            return;
        }
        let (visibility, color) = (now.visibility != self.visibility, now.color != self.color);
        let mut open: Vec<_> = dom.nodes[node].children.iter().map(|&child| (child, visibility, color)).collect();
        while let Some((id, visibility, color)) = open.pop() {
            let Some(style) = styles.get_mut(id) else { continue };
            let visibility = visibility && !style.own_visibility;
            let color = color && !style.own_color;
            if !visibility && !color {
                continue;
            }
            if visibility {
                style.visibility = now.visibility;
            }
            if color {
                style.color = now.color;
            }
            passed.push(id);
            open.extend(dom.nodes[id].children.iter().map(|&child| (child, visibility, color)));
        }
    }
}
