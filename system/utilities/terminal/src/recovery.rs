//! Tabs and their text are kept over a restart. Every tab and pane is written
//! with the text that can still be scrolled to.

use anyos_std::{String, Vec, format, fs};
use libterminal::*;

use crate::panes::PaneNode;
use crate::profile::mkdir_p;
use crate::state::TerminalApp;

fn recovery_file_path() -> String {
    let mut home_buf = [0u8; 128];
    let hlen = anyos_std::env::get("HOME", &mut home_buf);
    let home = if hlen != u32::MAX {
        core::str::from_utf8(&home_buf[..hlen as usize]).unwrap_or("/")
    } else {
        "/"
    };
    format!("{}/.config/terminal/recovery.json", home)
}

/// Extract scrollback text from a terminal buffer (last MAX_SCROLLBACK lines).
fn extract_scrollback(buf: &TerminalBuffer) -> String {
    let mut text = String::new();
    for line in buf.main_lines() {
        for cell in line {
            if cell.ch != '\0' && cell.width > 0 {
                text.push(cell.ch);
            }
            if cell.combining != '\0' {
                text.push(cell.combining);
            }
        }
        // Trim trailing spaces
        while text.ends_with(' ') {
            text.pop();
        }
        text.push('\n');
    }
    // Trim trailing empty lines
    while text.ends_with("\n\n") {
        text.pop();
    }
    text
}

/// Display restored scrollback text in a terminal buffer as dim text.
pub(crate) fn restore_scrollback_into(buf: &mut TerminalBuffer, scrollback: &str) {
    if scrollback.is_empty() {
        return;
    }

    let saved_fg = buf.current_fg;
    buf.current_fg = 0xFF606060; // dim gray for old output

    buf.write_str(anyos_std::i18n::t("── Previous session ──\n"));

    // Only show last visible_rows lines
    let all_lines: Vec<&str> = scrollback.lines().collect();
    let max_lines = buf.visible_rows.saturating_sub(2);
    let start = if all_lines.len() > max_lines {
        all_lines.len() - max_lines
    } else {
        0
    };

    for line in &all_lines[start..] {
        buf.write_str(line);
        buf.write_char('\n');
    }

    buf.write_str("───────────────────────\n");
    buf.current_fg = saved_fg;
}

/// Files without this number can contain hidden input. The Terminal showed it
/// then in Linux shells, see `load_recovery`.
const RECOVERY_VERSION: i64 = 2;

/// Save full recovery state: all tabs with their splits, cwd, and scrollback.
pub(crate) fn save_recovery(a: &TerminalApp) {
    use anyos_std::json::Value;

    let path = recovery_file_path();
    let mut root = Value::new_object();
    let mut tabs_arr = Value::new_array();

    for tab in &a.tabs {
        let mut tab_obj = Value::new_object();
        tab_obj.set("manual_title", Value::from(tab.manual_title));
        tab_obj.set("title", Value::from(tab.title.as_str()));
        tab_obj.set("layout", pane_to_json_with_scrollback(&tab.root));
        tabs_arr.push(tab_obj);
    }

    root.set("tabs", tabs_arr);
    root.set("active_tab", Value::from(a.active_tab as i64));
    root.set("version", Value::from(RECOVERY_VERSION));

    let json = root.to_json_string_pretty();

    // Ensure directory exists (recursive)
    if let Some(pos) = path.rfind('/') {
        mkdir_p(&path[..pos]);
    }
    // What was in the window is nobody else's business. An empty file first,
    // so that the text is never there with other rights.
    if fs::write_bytes(&path, b"").is_ok() {
        fs::chmod_unix(&path, 0o600);
        let _ = fs::write_bytes(&path, json.as_bytes());
    }
}

/// Serialize a PaneNode to JSON including scrollback text per leaf.
fn pane_to_json_with_scrollback(node: &PaneNode) -> anyos_std::json::Value {
    use anyos_std::json::Value;
    match node {
        PaneNode::Leaf { session, .. } => {
            let mut obj = Value::new_object();
            obj.set("type", Value::from("leaf"));
            obj.set("cwd", Value::from(session.shell.cwd.as_str()));
            obj.set(
                "scrollback",
                Value::from(extract_scrollback(&session.buf).as_str()),
            );
            obj
        }
        PaneNode::HSplit { left, right, ratio } => {
            let mut obj = Value::new_object();
            obj.set("type", Value::from("hsplit"));
            obj.set("ratio", Value::from((*ratio as f64 * 1000.0) as i64));
            obj.set("left", pane_to_json_with_scrollback(left));
            obj.set("right", pane_to_json_with_scrollback(right));
            obj
        }
        PaneNode::VSplit { top, bottom, ratio } => {
            let mut obj = Value::new_object();
            obj.set("type", Value::from("vsplit"));
            obj.set("ratio", Value::from((*ratio as f64 * 1000.0) as i64));
            obj.set("top", pane_to_json_with_scrollback(top));
            obj.set("bottom", pane_to_json_with_scrollback(bottom));
            obj
        }
    }
}

/// Keep the tabs, splits and folders of a saved window, but not its text.
fn forget_scrollback(layout: &mut anyos_std::json::Value) {
    use anyos_std::json::Value;
    if layout["scrollback"].as_str().is_some() {
        layout.set("scrollback", Value::from(""));
    }
    for part in ["left", "right", "top", "bottom"] {
        let mut inner = layout[part].clone();
        if inner.as_object().is_some() {
            forget_scrollback(&mut inner);
            layout.set(part, inner);
        }
    }
}

/// Load recovery state. Returns saved tabs if recovery file exists.
pub(crate) fn load_recovery() -> Option<Vec<SavedTab>> {
    let path = recovery_file_path();
    let fd = fs::open(&path, 0);
    if fd == u32::MAX {
        return None;
    }

    // Read up to 512KB recovery data
    let mut data = alloc::vec![0u8; 512 * 1024];
    let n = fs::read(fd, &mut data);
    fs::close(fd);
    if n == 0 || n == u32::MAX {
        return None;
    }

    let text = core::str::from_utf8(&data[..n as usize]).ok()?;
    let val = anyos_std::json::Value::parse(text.trim()).ok()?;
    let tabs_arr = val["tabs"].as_array()?;
    let with_text = val["version"].as_i64().is_some_and(|version| version >= RECOVERY_VERSION);

    let mut tabs = Vec::new();
    for item in tabs_arr {
        let mut layout = item["layout"].clone();
        if !with_text {
            forget_scrollback(&mut layout);
        }
        tabs.push(SavedTab {
            title: activity::caption(item["title"].as_str().unwrap_or("Tab")),
            manual_title: saved_manual_title(item),
            layout,
        });
    }

    // Delete recovery file after loading
    fs::unlink(&path);

    if tabs.is_empty() {
        None
    } else {
        Some(tabs)
    }
}

/// Saved tab description (title + pane layout tree).
#[derive(Clone)]
pub(crate) struct SavedTab {
    pub(crate) title: String,
    pub(crate) manual_title: bool,
    pub(crate) layout: anyos_std::json::Value,
}

fn saved_manual_title(value: &anyos_std::json::Value) -> bool {
    value["manual_title"].as_bool().unwrap_or_else(|| {
        // Older profiles only stored the caption.
        let title = value["title"].as_str().unwrap_or("Tab");
        title != "Tab"
            && !title.contains(" - /")
            && title
                .strip_prefix("Tab ")
                .and_then(|n| n.parse::<u32>().ok())
                .is_none()
    })
}

impl SavedTab {
    pub(crate) fn to_json(&self) -> anyos_std::json::Value {
        use anyos_std::json::Value;
        let mut obj = Value::new_object();
        obj.set("manual_title", Value::from(self.manual_title));
        obj.set("title", Value::from(self.title.as_str()));
        obj.set("layout", self.layout.clone());
        obj
    }

    pub(crate) fn from_json(val: &anyos_std::json::Value) -> Self {
        Self {
            title: activity::caption(val["title"].as_str().unwrap_or("Tab")),
            manual_title: saved_manual_title(val),
            layout: val["layout"].clone(),
        }
    }
}
