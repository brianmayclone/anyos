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
        for id in self.altered.drain(..).chain(changed.iter().map(|(id, _)| *id)) {
            if id < known {
                styles[id].clone_from(&base[id]);
            }
        }
        styles.extend_from_slice(&base[known..]);
    }
}
