//! The window that tries out an MCP server: its tools, their arguments, what
//! they answer.
use alloc::{boxed::Box, format, string::String, vec::Vec};
use anyos_std::i18n::{t, tf};
use libanyui_client as ui;
use ui::Widget;

use super::notice::wrap;
use crate::logic::linux_tool::LinuxTool;
use crate::logic::mcp::{arguments, Field, Kind, Session, State, Tool};

const WIDTH: u32 = 860;
const HEIGHT: u32 = 580;
const SIDE: u32 = 230;
const FORM: u32 = 210;
const LABEL: u32 = 150;
const INPUT: u32 = 380;

enum Input {
    Line(ui::TextField),
    Switch(ui::Toggle),
    Choice(ui::DropDown, Vec<String>),
}

impl Input {
    fn new(field: &Field) -> Self {
        match &field.kind {
            Kind::Switch => Self::Switch(ui::Toggle::new(field.preset == "true")),
            Kind::Choice(all) => {
                let mut all = all.clone();
                if !field.required {
                    all.insert(0, String::new());
                }
                let list = ui::DropDown::new(&all.join("|"));
                list.set_selected_index(all.iter().position(|c| *c == field.preset).unwrap_or(0) as u32);
                Self::Choice(list, all)
            }
            _ => {
                let line = ui::TextField::new();
                line.set_text(&field.preset);
                Self::Line(line)
            }
        }
    }

    fn typed(&self) -> String {
        match self {
            Self::Line(line) => {
                let mut typed = alloc::vec![0u8; 16 * 1024];
                let length = (line.get_text(&mut typed) as usize).min(typed.len());
                typed.truncate(length);
                String::from_utf8(typed).unwrap_or_default()
            }
            Self::Switch(switch) => String::from(if switch.get_state() != 0 { "true" } else { "false" }),
            Self::Choice(list, all) => all.get(list.selected_index() as usize).cloned().unwrap_or_default(),
        }
    }
}

struct Window {
    id: u32,
    tree: ui::TreeView,
    status: ui::Label,
    name: ui::Label,
    detail: ui::Label,
    form: ui::ScrollView,
    run: ui::Button,
    views: ui::SegmentedControl,
    result: ui::TextArea,
    inputs: Vec<Input>,
    /// The program and the folder it starts in, as Linux names them.
    command: String,
    tool: Option<LinuxTool>,
    session: Session,
    /// What the list and the text show now.
    drawn: Vec<Tool>,
    said: String,
    timer: u32,
}

static mut WINDOW: Option<Box<Window>> = None;
fn this() -> Option<&'static mut Window> {
    unsafe { (*core::ptr::addr_of_mut!(WINDOW)).as_deref_mut() }
}

/// Starts the server with `command`, which follows `lxe`, and shows its tools.
pub fn show(project: &str, command: String) {
    if let Some(w) = this() {
        w.command = command;
        w.start();
        ui::Control::from_id(w.id).focus();
        return;
    }
    let tc = ui::theme::colors();
    let win = ui::Window::new(&tf("Tools of {}", &[&project]), -1, -1, WIDTH, HEIGHT);
    let id = win.id();

    let side = ui::View::new();
    side.set_dock(ui::DOCK_LEFT);
    side.set_size(SIDE, HEIGHT);
    side.set_color(tc.sidebar_bg);
    win.add(&side);
    let head = ui::View::new();
    head.set_dock(ui::DOCK_TOP);
    head.set_size(SIDE, 40);
    head.set_color(tc.sidebar_bg);
    side.add(&head);
    let again = ui::PlainButton::new("");
    again.set_dock(ui::DOCK_RIGHT);
    again.set_size(28, 28);
    again.set_margin(0, 6, 6, 6);
    again.set_system_icon("refresh", ui::IconType::Outline, tc.text, 16);
    again.set_tooltip(t("Restart the server"));
    head.add(&again);
    let title = super::title(t("Tools"));
    title.set_dock(ui::DOCK_FILL);
    head.add(&title);
    let status = ui::Label::new("");
    status.set_dock(ui::DOCK_BOTTOM);
    status.set_size(SIDE, 24);
    status.set_margin(12, 4, 8, 6);
    status.set_font_size(12);
    status.set_text_color(tc.text_secondary);
    side.add(&status);
    let tree = ui::TreeView::new(SIDE, 300);
    tree.set_dock(ui::DOCK_FILL);
    tree.set_color(tc.sidebar_bg);
    tree.set_indent_width(8);
    tree.set_row_height(26);
    side.add(&tree);

    let main = ui::View::new();
    main.set_dock(ui::DOCK_FILL);
    main.set_color(tc.editor_bg);
    win.add(&main);
    let top = ui::View::new();
    top.set_dock(ui::DOCK_TOP);
    top.set_size(600, 48);
    top.set_color(tc.editor_bg);
    main.add(&top);
    let run = ui::Button::new(t("Run"));
    run.set_dock(ui::DOCK_RIGHT);
    run.set_size(104, 30);
    run.set_margin(0, 12, 16, 6);
    run.set_color(tc.accent);
    top.add(&run);
    let name = ui::Label::new("");
    name.set_dock(ui::DOCK_FILL);
    name.set_margin(18, 16, 8, 0);
    name.set_font_size(17);
    name.set_font(1);
    name.set_text_color(tc.text);
    top.add(&name);
    let detail = ui::Label::new("");
    detail.set_dock(ui::DOCK_TOP);
    detail.set_size(560, 40);
    detail.set_margin(18, 0, 16, 6);
    detail.set_font_size(13);
    detail.set_text_color(tc.text_secondary);
    main.add(&detail);
    let form = ui::ScrollView::new();
    form.set_dock(ui::DOCK_TOP);
    form.set_size(600, FORM);
    form.set_color(tc.editor_bg);
    main.add(&form);
    let bar = ui::View::new();
    bar.set_dock(ui::DOCK_TOP);
    bar.set_size(600, 44);
    bar.set_color(tc.editor_bg);
    main.add(&bar);
    let views = ui::SegmentedControl::new(&[t("Answer"), t("Log")].join("|"));
    views.set_position(18, 6);
    views.set_size(200, 28);
    bar.add(&views);
    let result = ui::TextArea::new();
    result.set_dock(ui::DOCK_FILL);
    result.set_margin(18, 0, 16, 16);
    result.set_read_only(true);
    result.set_font(4);
    result.set_font_size(13);
    main.add(&result);

    again.on_click(|_| {
        if let Some(w) = this() {
            w.start();
        }
    });
    tree.on_selection_changed(|_| {
        if let Some(w) = this() {
            w.show_tool();
        }
    });
    run.on_click(|_| run_tool());
    views.on_active_changed(|_| {
        if let Some(w) = this() {
            w.show_text();
        }
    });
    win.on_close(move |_| {
        // The server ends with its window.
        if let Some(w) = unsafe { (*core::ptr::addr_of_mut!(WINDOW)).take() } {
            ui::kill_timer(w.timer);
            if let Some(tool) = &w.tool {
                tool.kill();
            }
        }
        ui::Window::from_id(id).destroy();
    });
    let timer = ui::set_timer(60, poll);
    let mut window = Box::new(Window {
        id,
        tree,
        status,
        name,
        detail,
        form,
        run,
        views,
        result,
        inputs: Vec::new(),
        command,
        tool: None,
        session: Session::new(),
        drawn: Vec::new(),
        said: String::new(),
        timer,
    });
    window.start();
    unsafe { WINDOW = Some(window) };
}

fn poll() {
    let Some(w) = this() else { return };
    let Some(tool) = &w.tool else { return };
    let ended = tool.ended();
    let mut new = w.session.receive(&tool.read());
    tool.write(&mut w.session.outgoing);
    if ended {
        w.session.ended();
        w.tool = None;
        new = true;
    }
    if new {
        w.draw();
    }
}

fn run_tool() {
    let Some(w) = this() else { return };
    let Some(tool) = w.drawn.get(w.tree.selected() as usize).cloned() else { return };
    if w.session.state != State::Ready || w.session.calls() || w.session.lists() {
        return;
    }
    let typed: Vec<String> = w.inputs.iter().map(Input::typed).collect();
    let ready = match arguments(&tool, &typed) {
        Ok(ready) => ready,
        Err(field) => {
            w.say(&tf("Check the value of {}", &[&tool.fields[field].name]), ui::Mark::Error);
            if let Some(Input::Line(line)) = w.inputs.get(field) {
                line.focus();
            }
            return;
        }
    };
    if !tool.destroys {
        return w.call(&tool.name, ready);
    }
    super::confirm_dialog::show(
        t("Run Tool"),
        &tf("Run {}?", &[&tool.name]),
        t("The server says that this tool deletes or overwrites something."),
        t("Run"),
        move || {
            if let Some(w) = this() {
                w.call(&tool.name, ready.clone());
            }
        },
    );
}

impl Window {
    fn start(&mut self) {
        if let Some(tool) = self.tool.take() {
            tool.kill();
        }
        self.session = Session::new();
        self.tool = LinuxTool::start("mcp", &self.command);
        if self.tool.is_none() {
            self.session.ended();
        }
        self.draw();
    }

    fn call(&mut self, name: &str, arguments: anyos_std::json::Value) {
        self.session.call(name, arguments);
        self.views.set_state(0);
        self.draw();
    }

    fn say(&self, text: &str, mark: ui::Mark) {
        self.status.set_mark(mark);
        self.status.set_text(text);
    }

    fn draw(&mut self) {
        let s = &self.session;
        let (text, mark) = match s.state {
            State::Starting => (String::from(t("Starting the server")), ui::Mark::None),
            State::Ready if s.lists() => (String::from(t("Starting the server")), ui::Mark::None),
            State::Ended => (String::from(t("The server has ended")), ui::Mark::Error),
            State::Ready if s.calls() => (String::from(t("Running")), ui::Mark::None),
            State::Ready if s.tools.len() == 1 => (String::from(t("One tool")), ui::Mark::None),
            State::Ready => (tf("{} tools", &[&s.tools.len()]), ui::Mark::None),
        };
        self.say(&text, mark);
        // The old list stays while the server starts again, with all that is typed.
        if s.state == State::Ready && !s.lists() && s.tools != self.drawn {
            let tools = s.tools.clone();
            let kept = self.drawn.get(self.tree.selected() as usize).and_then(|old| tools.iter().position(|n| n.name == old.name));
            self.tree.clear();
            for tool in &tools {
                let node = self.tree.add_root(&tool.name);
                if let Some(icon) = ui::Icon::system("tool", ui::IconType::Outline, ui::theme::colors().accent, 16) {
                    self.tree.set_node_icon(node, &icon.pixels, icon.width, icon.height);
                }
            }
            self.drawn = tools;
            if !self.drawn.is_empty() {
                self.tree.set_selected(kept.unwrap_or(0) as u32);
            }
            self.show_tool();
        }
        if self.session.state == State::Ended && self.session.answer.is_none() {
            // The log says why.
            self.views.set_state(1);
        }
        self.show_text();
    }

    fn show_tool(&mut self) {
        let tc = ui::theme::colors();
        self.form.clear();
        self.inputs.clear();
        self.session.answer = None;
        let Some(tool) = self.drawn.get(self.tree.selected() as usize) else {
            self.name.set_text("");
            self.detail.set_text("");
            return self.show_text();
        };
        self.name.set_text(&tool.name);
        self.detail.set_text(&wrap(&tool.detail, 580, 13, 2).join("\n"));
        for (i, field) in tool.fields.iter().enumerate() {
            let y = 6 + i as i32 * 38;
            let mut name = field.name.clone();
            if !field.required {
                name = tf("{} (optional)", &[&name]);
            }
            let label = ui::Label::new(&super::notice::fitted(&name, LABEL, 13));
            label.set_position(18, y + 7);
            label.set_size(LABEL, 20);
            label.set_font_size(13);
            label.set_text_color(tc.text);
            self.form.add(&label);
            let input = Input::new(field);
            let place = |control: &dyn Fn(i32, u32)| control(18 + LABEL as i32 + 10, INPUT);
            match &input {
                Input::Line(line) => {
                    place(&|x, width| {
                        line.set_position(x, y);
                        line.set_size(width, 30);
                    });
                    line.set_font_size(13);
                    line.on_submit(|_| run_tool());
                    line.set_placeholder(match field.kind {
                        _ if !field.detail.is_empty() => &field.detail,
                        Kind::Integer => t("Whole number"),
                        Kind::Number => t("Number"),
                        Kind::Json => "JSON",
                        _ => t("Text"),
                    });
                    self.form.add(line);
                }
                Input::Switch(switch) => {
                    place(&|x, _| {
                        switch.set_position(x, y + 2);
                        switch.set_size(50, 26);
                    });
                    self.form.add(switch);
                }
                Input::Choice(list, _) => {
                    place(&|x, width| {
                        list.set_position(x, y);
                        list.set_size(width, 30);
                    });
                    self.form.add(list);
                }
            }
            self.inputs.push(input);
        }
        if tool.fields.is_empty() {
            let label = ui::Label::new(t("This tool needs no values."));
            label.set_position(18, 8);
            label.set_size(400, 20);
            label.set_font_size(13);
            label.set_text_color(tc.text_secondary);
            self.form.add(&label);
        }
        self.show_text();
    }

    fn show_text(&mut self) {
        let s = &self.session;
        self.run.set_enabled(s.state == State::Ready && !s.calls() && !s.lists() && !self.drawn.is_empty());
        let text = if self.views.get_state() == 1 {
            s.log.join("\n")
        } else {
            match &s.answer {
                Some(answer) if answer.good => answer.text.clone(),
                Some(answer) => format!("{}\n\n{}", t("The tool reported an error:"), answer.text),
                None => String::new(),
            }
        };
        if text != self.said {
            self.result.set_text(&text);
            self.said = text;
        }
    }
}
