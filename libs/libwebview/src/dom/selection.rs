//! Selection shared by validation, selectors and form submission.
use super::{Dom, Tag};
use alloc::{string::String, vec::Vec};

/// Explicitly cleared dropdowns do not default to the first enabled option.
pub(crate) const SELECT_EMPTY: &str = "\0selectempty";

impl Dom {
    pub(crate) fn select_option_nodes(&self, select_node: usize) -> Vec<usize> {
        let mut out = Vec::new();
        for &cid in &self.get(select_node).children {
            if self.tag(cid) == Some(Tag::Option) {
                out.push(cid);
            } else if self.tag(cid) == Some(Tag::Optgroup) {
                for &gcid in &self.get(cid).children {
                    if self.tag(gcid) == Some(Tag::Option) {
                        out.push(gcid);
                    }
                }
            }
        }
        out
    }

    pub(super) fn select_value_missing(&self, node_id: usize) -> bool {
        let mut child = node_id;
        while let Some(parent) = self.get(child).parent {
            if self.tag(parent) == Some(Tag::Fieldset)
                && self.attr(parent, "disabled").is_some()
                && self
                    .get(parent)
                    .children
                    .iter()
                    .find(|&&c| self.tag(c) == Some(Tag::Legend))
                    != Some(&child)
            {
                return false;
            }
            child = parent;
        }
        select_missing(
            node_id,
            |n, name| self.attr(n, name),
            &self.select_option_nodes(node_id),
            |n| self.get(n).parent,
            |n| self.text_content(n),
        )
    }
}

/// A required dropdown is missing a value only when nothing is chosen
/// or the first direct option serves as its empty placeholder.
pub(crate) fn single_selection<'a, I: Copy + Eq>(
    id: I,
    attr: impl Fn(I, &str) -> Option<&'a str>,
    options: &[I],
    parent: impl Fn(I) -> Option<I>,
) -> Option<I> {
    if let Some(&option) = options
        .iter()
        .rev()
        .find(|&&n| attr(n, "selected").is_some())
    {
        return Some(option);
    }
    if attr(id, SELECT_EMPTY).is_some()
        || attr(id, "size")
            .and_then(|v| v.trim().parse::<usize>().ok())
            .is_some_and(|n| n > 1)
    {
        return None;
    }
    options.iter().copied().find(|&n| {
        attr(n, "disabled").is_none()
            && !parent(n).is_some_and(|p| p != id && attr(p, "disabled").is_some())
    })
}

pub(crate) fn select_missing<'a, I: Copy + Eq>(
    id: I,
    attr: impl Fn(I, &str) -> Option<&'a str>,
    options: &[I],
    parent: impl Fn(I) -> Option<I>,
    text: impl Fn(I) -> String,
) -> bool {
    let Some(option) = single_selection(id, &attr, options, &parent) else {
        return true;
    };
    options.first() == Some(&option)
        && parent(option) == Some(id)
        && !attr(id, "size")
            .and_then(|v| v.trim().parse::<usize>().ok())
            .is_some_and(|n| n > 1)
        && attr(option, "value").map_or_else(|| text(option).trim().is_empty(), str::is_empty)
}
