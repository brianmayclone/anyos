//! Window-scoped, one-shot requests from the opt-in desktop MCP service.
//! Reply pipes belong to the requester. Unlike the legacy HELLO session,
//! simultaneous clients cannot accidentally overwrite each other's routing.
use super::{ipc, kind_name};
use crate::control::{self, ControlKind, EVENT_CHANGE, EVENT_CLICK, EVENT_SUBMIT};
use crate::controls::textfield::TextField;
use crate::AnyuiState;
use alloc::{format, vec::Vec};
use anyos_std::{json::Value, process};

type Result<T> = core::result::Result<T, &'static str>;

fn number(s: &str) -> Result<u32> {
    s.parse().map_err(|_| "invalid")
}

pub(crate) fn dispatch(request: &str) {
    let Some((pipe, body)) = request.split_once('\t') else {
        return;
    };
    let Some(nonce) = pipe.strip_prefix("ui-mcp-") else {
        return;
    };
    if nonce.len() != 16 || !nonce.bytes().all(|b| b.is_ascii_hexdigit()) {
        return;
    }
    // A caller which timed out and removed its pipe cancels queued work.
    let response = ipc::pipe_open(pipe);
    if response == 0 || response == u32::MAX {
        return;
    }
    let Some((token, body)) = body.split_once('\t') else {
        return;
    };
    let allowed = || {
        process::desktop_session()
            .is_some_and(|active| active as u16 == process::getuid() && Ok(active) == number(token))
    };
    if !allowed() || crate::state().quit_requested {
        ipc::pipe_write(response, b"ERR\tsession\n");
        return;
    }
    let fields: Vec<_> = body.split('\t').collect();
    let result = match fields.as_slice() {
        ["windows"] => windows(crate::state()),
        ["inspect", window, after] => inspect(crate::state(), window, after),
        ["invoke", window, id, role, name, action, value] => {
            invoke(window, id, role, name, action, value)
        }
        _ => Err("invalid"),
    };
    if !allowed() {
        ipc::pipe_write(response, b"ERR\tsession\n");
        return;
    }
    let line = match result {
        Ok(v) => format!("{}\n", v.to_json_string()),
        Err(reason) => format!("ERR\t{reason}\n"),
    };
    ipc::pipe_write(response, line.as_bytes());
}

fn short(bytes: &[u8]) -> &str {
    let bytes = &bytes[..bytes.len().min(256)];
    match core::str::from_utf8(bytes) {
        Ok(s) => s,
        Err(e) => core::str::from_utf8(&bytes[..e.valid_up_to()]).unwrap_or(""),
    }
}

fn windows(st: &AnyuiState) -> Result<Value> {
    let mut list = Vec::new();
    for (&id, win) in st.windows.iter().zip(&st.comp_windows) {
        let Some(i) = control::find_idx(&st.controls, id) else {
            continue;
        };
        let node = &st.controls[i];
        if !node.visible() {
            continue;
        }
        let mut v = Value::new_object();
        v.set("window", (win.window_id as i64).into());
        v.set("title", short(node.text()).into());
        list.push(v);
    }
    let result = Value::Array(list);
    if result.to_json_string().len() > 16384 {
        return Err("limit");
    }
    Ok(result)
}

// Index IDs once per request. Insertion order may change when a child is
// raised. A missing parent, detached node or cycle is never an action target.
struct Tree<'a> {
    st: &'a AnyuiState,
    root: u32,
    order: Vec<(u32, usize)>,
}

struct Node<'a> {
    index: usize,
    name: &'a str,
    sensitive: bool,
    enabled: bool,
    actions: Vec<&'static str>,
}

impl<'a> Tree<'a> {
    fn new(st: &'a AnyuiState, window: u32) -> Result<Self> {
        let root = st
            .comp_windows
            .iter()
            .position(|w| w.window_id == window)
            .and_then(|i| st.windows.get(i))
            .copied()
            .ok_or("window")?;
        let mut order: Vec<_> = st
            .controls
            .iter()
            .enumerate()
            .map(|(i, c)| (c.id(), i))
            .collect();
        order.sort_unstable();
        Ok(Self { st, root, order })
    }

    fn node(&self, index: usize) -> Option<Node<'a>> {
        let st = self.st;
        let c = &st.controls[index];
        let mut item = c;
        let mut enabled = st.popup.is_none();
        let top = st.modal_stack.last();
        let mut inside_overlay = false;
        for _ in 0..self.order.len() {
            if !item.visible()
                || (item.id() != c.id()
                    && item.kind() == ControlKind::Expander
                    && item.base().state == 0)
                || matches!(item.kind(), ControlKind::Tooltip | ControlKind::ContextMenu)
            {
                return None;
            }
            enabled &= !item.base().disabled;
            inside_overlay |= top.is_some_and(|m| m.overlay_id == item.id());
            if item.id() == self.root {
                break;
            }
            let parent = self
                .order
                .binary_search_by_key(&item.parent_id(), |p| p.0)
                .ok()?;
            item = &st.controls[self.order[parent].1];
        }
        if item.id() != self.root {
            return None;
        }
        if let Some(m) = top {
            enabled &= if m.modal_win_id != 0 {
                self.root == m.modal_win_id
            } else {
                self.root == m.owner_win_id && inside_overlay
            };
        }
        let field = control::cast_ref::<TextField>(c, ControlKind::TextField);
        let sensitive = field.is_some_and(|f| f.password_mode);
        let bytes = match field {
            Some(_) if sensitive => &[][..],
            Some(f) => f.placeholder.as_slice(),
            None => caption(c.kind(), c.text(), &c.base().tooltip_text),
        };
        let name = short(bytes);
        let mut actions = Vec::new();
        if enabled && !sensitive && name.len() == bytes.len() && !name.chars().any(char::is_control)
        {
            match c.kind() {
                ControlKind::Button
                | ControlKind::PlainButton
                | ControlKind::IconButton
                | ControlKind::Label // e.g. Contacts pills with explicit click handlers
                | ControlKind::LinkLabel
                    if c.get_event_callback(EVENT_CLICK).is_some() =>
                {
                    actions.push("click")
                }
                ControlKind::Checkbox | ControlKind::Toggle => actions.push("set_checked"),
                ControlKind::TextField if field.is_some_and(|f| !f.read_only) => {
                    actions.push("set_text");
                    if c.get_event_callback(EVENT_SUBMIT).is_some() {
                        actions.push("submit");
                    }
                }
                _ => {}
            }
        }
        Some(Node {
            index,
            name,
            sensitive,
            enabled,
            actions,
        })
    }
}

/// Keep the same name when an icon button hides its caption in a narrow layout.
pub(super) fn caption<'a>(kind: ControlKind, text: &'a [u8], tooltip: &'a [u8]) -> &'a [u8] {
    if kind == ControlKind::IconButton && text.is_empty() { tooltip } else { text }
}

/// What the symbol in front of a text says. A text without letters has none.
pub(super) fn mark_word(c: &dyn crate::control::Control) -> Option<&'static str> {
    use crate::controls::mark;
    match c.kind() {
        ControlKind::StatusIndicator => mark::word(c.base().state.min(mark::INFO)),
        _ if c.text().is_empty() => None,
        _ => mark::word(c.base().style.mark),
    }
}

fn inspect(st: &AnyuiState, window: &str, after: &str) -> Result<Value> {
    let window = number(window)?;
    let after = number(after)?;
    let tree = Tree::new(st, window)?;
    let mut data = Value::new_object();
    data.set("window", (window as i64).into());
    let mut nodes = Vec::new();
    let mut last = 0;
    let mut used = 0;
    for &(id, i) in &tree.order {
        if id <= after {
            continue;
        }
        let Some(node) = tree.node(i) else { continue };
        let c = &st.controls[i];
        let mut v = Value::new_object();
        v.set("id", (id as i64).into());
        v.set("parent", (c.parent_id() as i64).into());
        v.set("role", kind_name(c.kind()).into());
        v.set("name", node.name.into());
        v.set("enabled", node.enabled.into());
        v.set("focused", (st.focused == Some(id)).into());
        v.set(
            "actions",
            Value::Array(node.actions.into_iter().map(Value::from).collect()),
        );
        if node.sensitive {
            v.set("protected", true.into());
        } else {
            v.set("state", (c.state_val() as i64).into());
            if let Some(word) = mark_word(c.as_ref()) {
                v.set("mark", word.into());
            }
            if c.kind() == ControlKind::TextField {
                let text = short(c.text());
                v.set("value", text.into());
                if text.len() != c.text().len() {
                    v.set("value_truncated", true.into());
                }
            }
        }
        used += v.to_json_string().len() + 1;
        if used > 14336 || nodes.len() == 64 {
            data.set("next_after", (last as i64).into());
            break;
        }
        last = id;
        nodes.push(v);
    }
    data.set("controls", Value::Array(nodes));
    Ok(data)
}

fn invoke(
    window: &str,
    id: &str,
    role: &str,
    name: &str,
    action: &str,
    value: &str,
) -> Result<Value> {
    let window = number(window)?;
    let expected = number(id)?;
    let (id, event) = {
        let st = crate::state();
        let tree = Tree::new(st, window)?;
        let mut matches = tree.order.iter().filter_map(|&(id, i)| {
            if expected != 0 && id != expected || kind_name(st.controls[i].kind()) != role {
                return None;
            }
            tree.node(i).filter(|n| !n.sensitive && n.name == name)
        });
        let node = matches.next().ok_or("target")?;
        if matches.next().is_some() {
            return Err("ambiguous");
        }
        if !node.actions.contains(&action) {
            return Err("blocked");
        }
        let i = node.index;
        let c = &mut st.controls[i];
        let event = match action {
            "click" if value.is_empty() => EVENT_CLICK,
            "submit" if value.is_empty() => EVENT_SUBMIT,
            "set_checked" if matches!(value, "true" | "false") => {
                if (c.state_val() != 0) == (value == "true") {
                    0
                } else {
                    c.handle_click(0, 0, 1);
                    c.base_mut().mark_dirty();
                    EVENT_CHANGE
                }
            }
            "set_text" if value.len() <= 1024 && !value.chars().any(char::is_control) => {
                let field =
                    control::cast_mut::<TextField>(c, ControlKind::TextField).ok_or("blocked")?;
                if field.max_length != 0 && value.len() > field.max_length {
                    return Err("limit");
                }
                if field.text_base.text.as_slice() == value.as_bytes() {
                    0
                } else {
                    field.text_base.set_text(value.as_bytes());
                    field.set_cursor_pos(value.len());
                    EVENT_CHANGE
                }
            }
            _ => return Err("invalid"),
        };
        (c.id(), event)
    };
    // Do not retain a state borrow across app code. A callback can change
    // the window tree, enter a nested modal loop or close its own window.
    if event != 0 {
        let slot = {
            let st = crate::state();
            control::find_idx(&st.controls, id)
                .and_then(|i| st.controls[i].get_event_callback(event))
        };
        if let Some(slot) = slot {
            (slot.cb)(id, event, slot.userdata);
        }
    }
    let mut ack = Value::new_object();
    ack.set("window", (window as i64).into());
    ack.set("id", (id as i64).into());
    ack.set("action", action.into());
    ack.set("applied", true.into());
    let st = crate::state();
    let open = !st.quit_requested && st.comp_windows.iter().any(|w| w.window_id == window);
    ack.set("window_open", open.into());
    Ok(ack)
}
