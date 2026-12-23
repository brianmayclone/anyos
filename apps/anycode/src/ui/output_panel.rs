use alloc::string::String;
use core::cell::RefCell;
use libanyui_client as ui;

use crate::logic::config::Config;

/// Keep the newest console output and avoid a widget round-trip per line.
/// All three text areas are read-only, so only this code changes their text.
struct Console {
    area: ui::TextArea,
    text: RefCell<String>,
}

impl Console {
    fn new(area: ui::TextArea) -> Self {
        area.set_read_only(true);
        Self {
            area,
            text: RefCell::new(String::new()),
        }
    }

    fn clear(&self) {
        self.text.borrow_mut().clear();
        self.area.set_text("");
    }

    fn append(&self, text: &str, line: bool) {
        const LIMIT: usize = 32 * 1024;
        let mut tail = self.text.borrow_mut();
        let limit = LIMIT - usize::from(line);
        if text.len() >= limit {
            tail.clear();
            let mut drop = text.len() - limit;
            while !text.is_char_boundary(drop) {
                drop += 1;
            }
            tail.push_str(&text[drop..]);
        } else {
            let mut drop = (tail.len() + text.len()).saturating_sub(limit);
            if drop > 0 {
                while !tail.is_char_boundary(drop) {
                    drop += 1;
                }
                tail.drain(..drop);
            }
            tail.push_str(text);
        }
        if line {
            tail.push('\n');
        }
        self.area.set_text(&tail);
        self.area.set_cursor(tail.len() as u32);
    }
}

/// The bottom panel with Output, Problems, Terminal, and Debug Console tabs.
pub struct OutputPanel {
    pub panel: ui::View,
    split: ui::SplitView,
    ratio: core::cell::Cell<u32>,
    /// The usual ratio while a tab has more room.
    enlarged: core::cell::Cell<Option<u32>>,
    pub tab_bar: ui::TabBar,
    // Output sub-panel
    output_panel: ui::View,
    output_area: Console,
    // Problems sub-panel
    pub problems_panel_view: ui::View,
    // Terminal sub-panel
    terminal_panel: ui::View,
    terminal_area: Console,
    pub terminal_input: ui::TextField,
    // Debug console sub-panel
    debug_console_panel: ui::View,
    debug_console_area: Console,
    pub debug_input: ui::TextField,
    machine_view: ui::View,
    performance_view: ui::View,
    // Shell process state
    pub shell_stdout_pipe: u32,
    pub shell_stdin_pipe: u32,
    pub shell_tid: u32,
}

impl OutputPanel {
    /// Create the bottom panel with Output + Problems + Terminal tabs.
    pub fn new(config: &Config, split: ui::SplitView, machine: &ui::View, performance: &ui::View) -> Self {
        let tc = ui::theme::colors();
        let panel = ui::View::new();
        panel.set_color(tc.editor_bg);

        // Tab bar for switching Output / Problems / Terminal / Debug Console
        let t = anyos_std::i18n::t;
        let tabs = alloc::format!(
            "{}|{}|{}|{}|{}|{}",
            t("Output"),
            t("Problems"),
            t("Terminal"),
            t("Debug Console"),
            t("Machine Code"),
            t("Performance")
        );
        let tab_bar = ui::TabBar::new(&tabs);
        tab_bar.set_dock(ui::DOCK_TOP);
        tab_bar.set_size(400, 30);
        tab_bar.set_color(tc.toolbar_bg);
        tab_bar.set_style(ui::STYLE_BG, tc.toolbar_bg);
        tab_bar.set_style(ui::STYLE_BORDER, tc.separator);
        tab_bar.set_style(ui::STYLE_ACTIVE_BG, tc.editor_bg);
        tab_bar.set_style(ui::STYLE_ACTIVE_TEXT, tc.text);
        tab_bar.set_style(ui::STYLE_INACTIVE_BG, tc.toolbar_bg);
        tab_bar.set_style(ui::STYLE_INACTIVE_TEXT, tc.text_secondary);
        tab_bar.set_style(ui::STYLE_HOVER_BG, tc.sidebar_bg);
        tab_bar.set_style(ui::STYLE_ACCENT, tc.accent);
        tab_bar.set_style(ui::STYLE_RADIUS, 6);
        panel.add(&tab_bar);

        // ── Output sub-panel ──
        let output_panel_view = ui::View::new();
        output_panel_view.set_dock(ui::DOCK_FILL);
        output_panel_view.set_color(tc.editor_bg);
        panel.add(&output_panel_view);

        let output_area = ui::TextArea::new();
        output_area.set_dock(ui::DOCK_FILL);
        output_area.set_font(4); // monospace
        output_area.set_font_size(config.terminal_font_size);
        output_area.set_color(tc.editor_bg);
        output_area.set_text_color(tc.text);
        output_panel_view.add(&output_area);

        // ── Problems sub-panel (placeholder — actual content managed by ProblemsPanel) ──
        let problems_panel_view = ui::View::new();
        problems_panel_view.set_dock(ui::DOCK_FILL);
        problems_panel_view.set_color(tc.editor_bg);
        problems_panel_view.set_visible(false);
        panel.add(&problems_panel_view);

        // ── Terminal sub-panel ──
        let terminal_panel = ui::View::new();
        terminal_panel.set_dock(ui::DOCK_FILL);
        terminal_panel.set_color(tc.editor_bg);
        terminal_panel.set_visible(false);
        panel.add(&terminal_panel);

        let terminal_area = ui::TextArea::new();
        terminal_area.set_dock(ui::DOCK_FILL);
        terminal_area.set_font(4);
        terminal_area.set_font_size(config.terminal_font_size);
        terminal_area.set_color(tc.editor_bg);
        terminal_area.set_text_color(tc.success);

        let terminal_input = ui::TextField::new();
        terminal_input.set_dock(ui::DOCK_BOTTOM);
        terminal_input.set_size(400, 28);
        terminal_input.set_font(4);
        terminal_input.set_font_size(config.terminal_font_size);
        terminal_input.set_color(tc.tab_inactive_bg);
        terminal_input.set_text_color(tc.text);
        terminal_input.set_placeholder("$ ");
        terminal_panel.add(&terminal_input);
        terminal_panel.add(&terminal_area);

        // ── Debug Console sub-panel ──
        let debug_console_panel = ui::View::new();
        debug_console_panel.set_dock(ui::DOCK_FILL);
        debug_console_panel.set_color(tc.editor_bg);
        debug_console_panel.set_visible(false);
        panel.add(&debug_console_panel);

        let debug_console_area = ui::TextArea::new();
        debug_console_area.set_dock(ui::DOCK_FILL);
        debug_console_area.set_font(4);
        debug_console_area.set_font_size(config.terminal_font_size);
        debug_console_area.set_color(tc.editor_bg);
        debug_console_area.set_text_color(tc.text);
        let debug_input = ui::TextField::new();
        debug_input.set_dock(ui::DOCK_BOTTOM);
        debug_input.set_size(400, 28);
        debug_input.set_font(4);
        debug_input.set_font_size(config.terminal_font_size);
        debug_input.set_color(tc.tab_inactive_bg);
        debug_input.set_text_color(tc.text);
        debug_input.set_placeholder(t("Debugger command, such as print value"));
        debug_console_panel.add(&debug_input);
        debug_console_panel.add(&debug_console_area);
        machine.set_visible(false);
        panel.add(machine);
        performance.set_visible(false);
        panel.add(performance);

        tab_bar.on_active_changed(|e| crate::app().output.select(e.index));

        split.on_split_changed(|e| {
            if (50..=85).contains(&e.value) {
                crate::app().config.output_height = 100 - e.value;
            }
        });
        split.add(&panel);
        Self {
            split,
            ratio: core::cell::Cell::new(100 - config.output_height.clamp(15, 50)),
            enlarged: core::cell::Cell::new(None),
            panel,
            tab_bar,
            output_panel: output_panel_view,
            output_area: Console::new(output_area),
            problems_panel_view,
            terminal_panel,
            terminal_area: Console::new(terminal_area),
            terminal_input,
            debug_console_panel,
            debug_console_area: Console::new(debug_console_area),
            debug_input,
            machine_view: ui::View::from_id(ui::Widget::id(machine)),
            performance_view: ui::View::from_id(ui::Widget::id(performance)),
            shell_stdout_pipe: 0,
            shell_stdin_pipe: 0,
            shell_tid: 0,
        }
    }

    // ── Output methods ──

    /// Clear all output.
    pub fn clear(&self) {
        // Whoever clears it wants to write. The log of an extension is over.
        crate::app().extensions.shown.clear();
        self.output_area.clear();
    }

    pub fn append(&self, text: &str) {
        self.output_area.append(text, false);
    }

    pub fn append_line(&self, text: &str) {
        self.output_area.append(text, true);
    }

    pub fn set_expanded(&self, expanded: bool) {
        let previous = self.split.get_state();
        if let Some(usual) = self.enlarged.take().filter(|_| previous == 50) {
            self.ratio.set(usual);
        } else if previous < 100 && previous >= 50 {
            self.ratio.set(previous);
        }
        self.split
            .set_split_ratio(if expanded { self.ratio.get() } else { 100 });
        self.split.set_resizable(expanded);
        self.panel.set_visible(expanded);
    }

    pub fn editor_ratio(&self) -> u32 {
        self.split.get_state().min(100)
    }

    pub fn toggle(&self) {
        self.set_expanded(self.split.get_state() == 100);
    }

    fn select(&self, index: u32) {
        self.set_expanded(true);
        if index == 5 {
            // Its lists need more room than some lines of text.
            self.enlarged.set(Some(self.ratio.get()));
            self.split.set_split_ratio(50);
        }
        self.tab_bar.set_state(index);
        // Programmatic selection does not fire the tab change callback.
        for (i, p) in [
            &self.output_panel,
            &self.problems_panel_view,
            &self.terminal_panel,
            &self.debug_console_panel,
            &self.machine_view,
            &self.performance_view,
        ]
        .iter()
        .enumerate()
        {
            p.set_visible(index == i as u32);
        }
        crate::logic::debugging::show_machine(index == 4);
    }

    pub fn show_output(&self) {
        self.select(0);
    }
    pub fn show_problems(&self) {
        self.select(1);
    }
    pub fn show_terminal(&self) {
        self.select(2);
        self.terminal_input.focus();
    }
    pub fn show_performance(&self) {
        self.select(5);
    }
    pub fn show_debug_console(&self) {
        self.select(3);
    }

    pub fn apply_config(&self, config: &Config) {
        self.ratio.set(100 - config.output_height);
        if self.editor_ratio() < 100 {
            self.split.set_split_ratio(self.ratio.get());
        }

        self.output_area
            .area
            .set_font_size(config.terminal_font_size);
        self.terminal_area
            .area
            .set_font_size(config.terminal_font_size);
        self.terminal_input.set_font_size(config.terminal_font_size);
        self.debug_console_area
            .area
            .set_font_size(config.terminal_font_size);
    }

    pub fn clear_debug_console(&self) {
        self.debug_console_area.clear();
    }

    pub fn append_debug_line(&self, text: &str) {
        self.debug_console_area.append(text, true);
    }

    pub fn append_debug(&self, text: &str) {
        self.debug_console_area.append(text, false);
    }

    pub fn shows_machine(&self) -> bool {
        self.tab_bar.get_state() == 4
    }

    // ── Terminal methods ──

    /// Start the shell process (/System/bin/sh) with piped I/O.
    pub fn start_shell(&mut self, working_dir: &str) {
        // Kill existing shell if running
        if self.shell_tid != 0 {
            anyos_std::process::kill(self.shell_tid);
            anyos_std::ipc::pipe_close(self.shell_stdout_pipe);
            anyos_std::ipc::pipe_close(self.shell_stdin_pipe);
            self.shell_tid = 0;
            self.shell_stdout_pipe = 0;
            self.shell_stdin_pipe = 0;
        }
        let stdout_pipe = anyos_std::ipc::pipe_create("anycode:term:out");
        let stdin_pipe = anyos_std::ipc::pipe_create("anycode:term:in");
        if stdout_pipe == 0 || stdin_pipe == 0 {
            if stdout_pipe != 0 {
                anyos_std::ipc::pipe_close(stdout_pipe);
            }
            if stdin_pipe != 0 {
                anyos_std::ipc::pipe_close(stdin_pipe);
            }
            return;
        }

        anyos_std::fs::chdir(working_dir);
        let tid = anyos_std::process::spawn_piped_full(
            "/System/bin/sh",
            "sh -i",
            stdout_pipe,
            stdin_pipe,
        );
        if tid == u32::MAX {
            anyos_std::ipc::pipe_close(stdout_pipe);
            anyos_std::ipc::pipe_close(stdin_pipe);
            return;
        }

        self.shell_stdout_pipe = stdout_pipe;
        self.shell_stdin_pipe = stdin_pipe;
        self.shell_tid = tid;
    }

    /// Send a command to the shell.
    pub fn send_to_shell(&self, cmd: &str) {
        if self.shell_stdin_pipe == 0 {
            return;
        }
        self.terminal_area
            .append(&alloc::format!("$ {}", cmd), true);
        // Send command + newline to shell
        let mut buf = [0u8; 512];
        let len = cmd.len().min(buf.len() - 1);
        buf[..len].copy_from_slice(&cmd.as_bytes()[..len]);
        buf[len] = b'\n';
        anyos_std::ipc::pipe_write(self.shell_stdin_pipe, &buf[..len + 1]);
    }

    /// Poll for output from the shell process.
    pub fn poll_shell_output(&self) {
        if self.shell_stdout_pipe == 0 {
            return;
        }
        // Drain a bounded chunk per tick, then update the widget once.
        let mut buf = [0u8; 16384];
        let mut used = 0;
        while used < buf.len() {
            let n = anyos_std::ipc::pipe_read(self.shell_stdout_pipe, &mut buf[used..]);
            if n == 0 || n == u32::MAX {
                break;
            }
            used += n as usize;
        }
        if used > 0 {
            self.terminal_area
                .append(&String::from_utf8_lossy(&buf[..used]), false);
        }
    }

    /// Check if the shell is still running.
    pub fn is_shell_running(&self) -> bool {
        if self.shell_tid == 0 {
            return false;
        }
        let status = anyos_std::process::try_waitpid(self.shell_tid);
        status == anyos_std::process::STILL_RUNNING
    }
}
