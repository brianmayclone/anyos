//! Asks for one or several entries of a list that can be searched.
use alloc::{format, rc::Rc, string::String, vec::Vec};
use anyos_std::i18n::t;
use core::cell::RefCell;
use libanyui_client as ui;
use ui::Widget;

const WIDTH: u32 = 520;
const HEIGHT: u32 = 420;
const ROW: u32 = 28;
/// So few rows are seen at a glance and need no search.
const FEW: usize = 6;

pub struct Row {
    pub label: String,
    pub detail: String,
    pub picked: bool,
}

struct State {
    rows: Vec<Row>,
    /// Rows that match the words, in the order of the list.
    shown: Vec<usize>,
    many: bool,
    answered: bool,
}

/// `done` is called once, with None when nothing was chosen.
pub fn show(title: &str, rows: Vec<Row>, many: bool, done: impl Fn(Option<Vec<usize>>) + 'static) {
    show_over(&crate::app().main_window(), title, rows, many, done);
}

/// The same in front of another window than the main one.
pub fn show_over(parent: &ui::Window, title: &str, rows: Vec<Row>, many: bool, done: impl Fn(Option<Vec<usize>>) + 'static) {
    let tc = ui::theme::colors();
    let few = rows.len() <= FEW;
    let (width, height, top) = if few { (380, rows.len() as u32 * ROW + 90, 14) } else { (WIDTH, HEIGHT, 62) };
    let win = ui::Window::new(title, -1, -1, width, height);
    win.set_modal(parent);
    let id = win.id();
    let content = ui::View::new();
    content.set_dock(ui::DOCK_FILL);
    content.set_color(tc.editor_bg);
    win.add(&content);

    let field = ui::SearchField::new();
    field.set_position(20, 18);
    field.set_size(width - 40, 32);
    field.set_visible(!few);
    field.set_placeholder(t("Search..."));
    content.add(&field);
    let list = ui::TreeView::new(width - 40, height - 72 - top as u32);
    list.set_position(20, top);
    list.set_indent_width(0);
    list.set_row_height(ROW);
    content.add(&list);
    let button = |text: &str, x, color| {
        let button = ui::Button::new(text);
        button.set_position(x, height as i32 - 52);
        button.set_size(98, 32);
        button.set_color(color);
        content.add(&button);
        button
    };
    let cancel = button(t("Cancel"), width as i32 - 20 - 98 - 10 - 98, tc.control_bg);
    let ok = button(t(if many { "OK" } else { "Choose" }), width as i32 - 20 - 98, tc.accent);

    let state = Rc::new(RefCell::new(State { rows, shown: Vec::new(), many, answered: false }));
    let tree = list.id();
    fill(&state, tree, "", width - 90);

    let done = Rc::new(done);
    let finish = {
        let state = state.clone();
        Rc::new(move |accept: bool| {
            let mut s = state.borrow_mut();
            if core::mem::replace(&mut s.answered, true) {
                return;
            }
            let chosen = accept.then(|| match s.many {
                true => (0..s.rows.len()).filter(|i| s.rows[*i].picked).collect(),
                false => {
                    let row = ui::TreeView::from_id(tree).selected() as usize;
                    s.shown.get(row).map(|i| Vec::from([*i])).unwrap_or_default()
                }
            });
            let empty = !s.many && chosen.as_ref().is_some_and(Vec::is_empty);
            drop(s);
            done(chosen.filter(|_| !empty));
        })
    };
    let toggle = {
        let state = state.clone();
        move |node: u32| {
            let mut s = state.borrow_mut();
            let Some(&index) = s.shown.get(node as usize) else { return };
            s.rows[index].picked = !s.rows[index].picked;
            mark(&ui::TreeView::from_id(tree), node, s.rows[index].picked);
        }
    };
    let filter = state.clone();
    field.on_text_changed(move |e| {
        let mut buf = [0u8; 256];
        let n = ui::Control::from_id(e.id).get_text(&mut buf) as usize;
        fill(&filter, tree, core::str::from_utf8(&buf[..n.min(buf.len())]).unwrap_or(""), width - 90);
    });
    let accept = {
        let finish = finish.clone();
        Rc::new(move || {
            finish(true);
            ui::Window::from_id(id).destroy();
        })
    };
    let run = accept.clone();
    field.on_submit(move |_| run());
    if many {
        list.on_node_clicked(move |_| toggle(ui::TreeView::from_id(tree).selected()));
    } else {
        let run = accept.clone();
        list.on_enter(move |_| run());
        let run = accept.clone();
        list.on_double_click(move |_| run());
    }
    ok.on_click(move |_| accept());
    let refuse = {
        let finish = finish.clone();
        Rc::new(move || {
            finish(false);
            ui::Window::from_id(id).destroy();
        })
    };
    let run = refuse.clone();
    cancel.on_click(move |_| run());
    win.on_close(move |_| finish(false));
    let rows_shown = state.clone();
    win.on_key_down(move |e| {
        if e.keycode == ui::KEY_ESCAPE {
            refuse();
        }
        // The keys go to the search, the arrows to the list.
        let list = ui::TreeView::from_id(tree);
        if matches!(e.keycode, ui::KEY_UP | ui::KEY_DOWN) && !list.has_focus() {
            let last = rows_shown.borrow().shown.len().saturating_sub(1) as u32;
            let at = list.selected();
            list.set_selected(if e.keycode == ui::KEY_DOWN { at.saturating_add(1).min(last) } else { at.saturating_sub(1).min(last) });
        }
    });
    if few {
        list.focus();
    } else {
        field.focus();
    }
}

fn mark(tree: &ui::TreeView, node: u32, picked: bool) {
    let tc = ui::theme::colors();
    let (name, tint) = if picked { ("square-check", tc.accent) } else { ("square", tc.text_secondary) };
    if let Some(icon) = ui::Icon::system(name, ui::IconType::Outline, tint, 16) {
        tree.set_node_icon(node, &icon.pixels, icon.width, icon.height);
    }
}

fn fill(state: &RefCell<State>, tree: u32, words: &str, width: u32) {
    let mut s = state.borrow_mut();
    let tree = ui::TreeView::from_id(tree);
    let words = words.trim().to_lowercase();
    let shown: Vec<usize> = (0..s.rows.len())
        .filter(|i| {
            let row = &s.rows[*i];
            row.label.to_lowercase().contains(&words) || row.detail.to_lowercase().contains(&words)
        })
        .collect();
    tree.clear();
    for &index in &shown {
        let row = &s.rows[index];
        let text = match row.detail.is_empty() {
            true => row.label.clone(),
            false => format!("{}   {}", row.label, row.detail),
        };
        let node = tree.add_root(&super::notice::fitted(&text, width, 13));
        if s.many {
            mark(&tree, node, row.picked);
        }
    }
    if !shown.is_empty() {
        let now = shown.iter().position(|i| !s.many && s.rows[*i].picked);
        tree.set_selected(now.unwrap_or(0) as u32);
    }
    s.shown = shown;
}
