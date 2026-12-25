//! What a screen reader gets: the same texts and actions as in the picture
use crate::pages::{Action, Pages, H, W};
use accesskit::{Action as Do, ActionRequest, Live, Node, NodeId, Rect, Role, Toggled, TreeId, TreeInfo, TreeUpdate};
use std::hash::{DefaultHasher, Hash, Hasher};

const ROOT: NodeId = NodeId(1);
/// Every visit of a page has its own numbers, so that it is read anew.
fn first(pages: &Pages) -> u64 {
    (pages.visit + 1) << 32
}
/// The number follows from the action, not from the place in a list.
fn number(pages: &Pages, action: Action) -> NodeId {
    let mut h = DefaultHasher::new();
    format!("{action:?}").hash(&mut h);
    NodeId(first(pages) | 1 << 31 | h.finish() >> 33)
}
pub fn wanted(pages: &Pages, r: &ActionRequest) -> Option<Action> {
    pages.hits.iter().filter(|h| h.on).map(|h| h.action).find(|a| number(pages, *a) == r.target_node)
}
fn role(action: Action) -> Role {
    match action {
        Action::Release(_) | Action::ToFile | Action::Drive(_) => Role::RadioButton,
        Action::Agree | Action::Class(_) | Action::Chip(_) | Action::Erase => Role::CheckBox,
        _ => Role::Button,
    }
}
/// `scale` and `left` place the picture in the window.
pub fn tree(pages: &Pages, scale: f32, left: f32) -> TreeUpdate {
    let start = first(pages);
    let mut nodes = Vec::new();
    // The title has the focus until the keyboard moves it. Its description
    // makes a reader say the whole page.
    for (i, text) in pages.texts.iter().enumerate() {
        let mut n = Node::new(if i == 0 { Role::Heading } else { Role::Label });
        n.set_label(text.as_str());
        if i == 0 {
            n.set_description(pages.texts[1..].join(" "));
            n.add_action(Do::Focus);
        } else {
            n.set_value(text.as_str());
        }
        if pages.live() {
            n.set_live(Live::Polite);
        }
        nodes.push((NodeId(start + i as u64), n));
    }
    if let Some(part) = pages.percent() {
        let mut n = Node::new(Role::ProgressIndicator);
        n.set_label(pages.texts.first().map_or("", String::as_str));
        n.set_min_numeric_value(0.0);
        n.set_max_numeric_value(100.0);
        n.set_numeric_value(part);
        nodes.push((NodeId(start + (1 << 30)), n));
    }
    for h in &pages.hits {
        let mut n = Node::new(role(h.action));
        n.set_label(h.said.join(", "));
        if let Some(on) = h.chosen {
            n.set_toggled(Toggled::from(on));
        }
        if h.on {
            n.add_action(Do::Click);
            n.add_action(Do::Focus);
            n.add_action(Do::ScrollIntoView);
        } else {
            n.set_disabled();
        }
        let (x, y) = (h.area.x * scale + left, h.area.y * scale);
        n.set_bounds(Rect::new(x.into(), y.into(), (x + h.area.w * scale).into(), (y + h.area.h * scale).into()));
        nodes.push((number(pages, h.action), n));
    }
    let focus = pages.focus.filter(|f| pages.hits.iter().any(|h| h.action == *f)).map(|f| number(pages, f));
    let focus = focus.or(nodes.first().map(|n| n.0)).unwrap_or(ROOT);
    let mut root = Node::new(Role::Window);
    root.set_label("anyOS Install-Preparation");
    root.set_language(Pages::tongue());
    root.set_bounds(Rect::new(0.0, 0.0, (W * scale + 2.0 * left).into(), (H * scale).into()));
    root.set_children(nodes.iter().map(|n| n.0).collect::<Vec<_>>());
    nodes.insert(0, (ROOT, root));
    TreeUpdate { nodes, tree: Some(TreeInfo::new(ROOT)), tree_id: TreeId::ROOT, focus }
}
