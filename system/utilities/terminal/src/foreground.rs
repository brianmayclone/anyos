//! The program running in a session: its output, its input, its end.

use anyos_std::{String, Vec, format, ipc, process};
use anyos_std::shell::{FileOutput, InputFeed};
use libanyui_client::{KEY_BACKSPACE, KEY_ENTER};
use libanyui_client as anyui;
use libterminal::*;

use crate::WINDOW;
use crate::completion::redraw_input_line;
use crate::keys::handle_session_key;
use crate::panes::PaneNode;
use crate::session::Session;
use crate::shell::BackgroundJob;
use crate::state::TerminalApp;
use crate::style::{COLOR_DIM, SCROLLBAR_WIDTH, TEXT_PAD};
use crate::tab_labels::set_tab_labels;

pub(crate) struct ForegroundProcess {
    pub(crate) filter_progress: bool,
    pub(crate) tid: u32,
    pub(crate) pipe_id: u32,
    /// Stdin pipe for forwarding keyboard input to the child process.
    /// 0 means no stdin pipe.
    pub(crate) stdin_pipe: u32,
    /// Intermediate pipe IDs from a pipeline (cmd1 | cmd2 | cmd3).
    /// Closed when the pipeline exits.
    pub(crate) extra_pipes: Vec<u32>,
    /// The other programs of a pipeline.
    pub(crate) others: Vec<u32>,
    /// Input from a file or a here-document instead of the keyboard.
    pub(crate) input: Option<InputFeed>,
    /// Output that goes to a file instead of the terminal.
    pub(crate) output: Option<FileOutput>,
    /// The command line that spawned this process (for job control display).
    pub(crate) command: String,
}

impl ForegroundProcess {
    /// Input from a file and pipelines use pipes only, with no terminal that
    /// completes the line ends.
    fn plain_output(&self) -> bool {
        self.input.is_some() || !self.others.is_empty()
    }
}

/// Tells the program with this input how much room it has.
pub(crate) fn fit(stdin_pipe: u32, buf: &TerminalBuffer) {
    ipc::pty_set_winsize(stdin_pipe, buf.cols.min(1000) as u16, buf.visible_rows.min(1000) as u16);
}

/// Poll background tabs too. An unread pipe can block an otherwise healthy transfer.
pub(crate) fn poll_fg_processes(app: &mut TerminalApp) {
    let now = anyos_std::sys::uptime_ms();
    let mut ids = Vec::new();
    let mut changed = false;
    for tab in &mut app.tabs {
        ids.clear();
        tab.root.collect_pane_ids(&mut ids);
        for &pane_id in &ids {
            let Some(sess) = tab.root.find_session_mut(pane_id) else {
                continue;
            };
            if sess.fg_proc.is_none() && sess.buf.activity.tid != 0 {
                // Ctrl+C and Ctrl+Z remove the foreground process in the key handler.
                sess.buf.finish_child(false, now);
            }
            match &app.console {
                Some(console) => {
                    if !console.poll(sess) {
                        anyui::quit();
                        return;
                    }
                }
                None => poll_session(sess, app.focused, now),
            }
            if let Some(fp) = &sess.fg_proc {
                sess.buf.activity.start(fp.tid, &fp.command);
            }
            sess.buf.activity.publish(pane_id, now);
            if pane_id == tab.active_pane_id {
                if let Some(title) = sess.buf.cwd_title.take() {
                    if !tab.manual_title {
                        tab.title = title;
                    }
                }
            }
        }
        if tab.displayed != tab.caption() {
            tab.displayed = String::from(tab.caption());
            changed = true;
        }
    }
    let title = app
        .tabs
        .get(app.active_tab)
        .and_then(|t| t.root.find_session(t.active_pane_id))
        .map(|s| s.buf.activity.title.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Terminal");
    if app.window_title != title {
        app.window_title = String::from(title);
        anyui::Control::from_id(app.win_id).set_text(title);
    }
    if changed {
        set_tab_labels(app);
    }
    resize_for_program(app);
}

/// A program may set the number of columns and rows if the window shows
/// nothing else (CSI 8 t).
fn resize_for_program(app: &mut TerminalApp) {
    let alone = app.tabs.len() == 1 && matches!(app.tabs[0].root, PaneNode::Leaf { .. });
    let Some(sess) = app.active_session_mut() else { return };
    let Some((cols, rows)) = sess.buf.wanted_size.take().filter(|_| alone) else { return };
    let pad = TEXT_PAD as u32 * 2;
    let width = cols as u32 * sess.cell_w as u32 + pad + SCROLLBAR_WIDTH;
    let height = rows as u32 * sess.cell_h as u32 + pad;
    if let Some(window) = unsafe { &*core::ptr::addr_of!(WINDOW) } {
        window.resize(width, height);
    }
}

/// As much text as the clipboard holds.
const CLIPBOARD_MAX: usize = 64 * 1024;

/// One write takes 64 KiB. Without its end a program would wait for the rest
/// of a pasted text and take no more keys.
fn write_all(pipe: u32, mut data: &[u8]) {
    let mut waits = 0;
    while !data.is_empty() && waits < 100 {
        match ipc::pipe_write(pipe, &data[..data.len().min(16 * 1024)]) {
            u32::MAX => return,
            0 => {
                waits += 1;
                anyos_std::process::sleep(10);
            }
            n => {
                waits = 0;
                data = &data[n as usize..];
            }
        }
    }
}

/// Paste the clipboard into the running program or into the input line.
pub(crate) fn paste(sess: &mut Session) {
    let mut buf = alloc::vec![0u8; CLIPBOARD_MAX];
    let len = (anyui::clipboard_get(&mut buf) as usize).min(buf.len());
    let text = String::from_utf8_lossy(&buf[..len]);
    if text.is_empty() {
        return;
    }
    if let Some(fp) = &sess.fg_proc {
        if fp.stdin_pipe != 0 {
            write_all(fp.stdin_pipe, &sess.buf.paste(&text));
        }
    } else if sess.su_pending_user.is_none() {
        for c in text.chars().filter(|c| !c.is_control()) {
            sess.shell.insert_char(c);
        }
        redraw_input_line(&mut sess.buf, &sess.shell);
        sess.dirty = true;
    }
}

pub(crate) const READ: usize = 2048;

/// For what is left of a program that has ended. The reads can be short.
pub(crate) const LAST_READS: usize = 2 * anyos_std::shell::PIPE_ROOM / READ;

pub(crate) fn read_child(fp: &mut ForegroundProcess, buf: &mut TerminalBuffer, limit: usize) -> bool {
    if fp.pipe_id == 0 {
        return false;
    }
    if let Some(output) = &mut fp.output {
        output.save(limit == LAST_READS);
    }
    let mut bytes = [0u8; READ];
    let mut changed = false;
    buf.plain_output = fp.plain_output();
    for _ in 0..limit {
        let n = ipc::pipe_read(fp.pipe_id, &mut bytes);
        if n == 0 || n == u32::MAX {
            break;
        }
        let data = &bytes[..n as usize];
        buf.child_bytes(data, fp.filter_progress);
        let replies = core::mem::take(&mut buf.replies);
        if fp.stdin_pipe != 0 && !replies.is_empty() {
            ipc::pipe_write(fp.stdin_pipe, &replies);
        }
        if let Some(text) = buf.copied.take() {
            anyui::clipboard_set(&text);
        }
        changed = true;
    }
    changed
}

fn poll_session(sess: &mut Session, focused: bool, now: u32) {
    for job in sess.shell.bg_jobs.iter_mut().filter(|job| !job.finished && !job.stopped) {
        // A full pipe would stop the program. Nobody sees what it prints.
        if let Some(output) = &mut job.output {
            output.save(false);
        }
        let mut bytes = [0u8; 4096];
        while job.pipe_id != 0 && !matches!(ipc::pipe_read(job.pipe_id, &mut bytes), 0 | u32::MAX) {}
    }
    let Some(fp) = &mut sess.fg_proc else { return };
    sess.buf.activity.start(fp.tid, &fp.command);
    // Bound a noisy producer's work per timer tick.
    sess.dirty |= read_child(fp, &mut sess.buf, 16);
    if let Some(input) = &mut fp.input {
        input.pump();
    }
    let status = process::try_waitpid(fp.tid);
    if status == process::STOPPED {
        // Process was stopped externally (SIGTSTP from another source)
        // Move to stopped jobs list
        let tid = fp.tid;
        let pipe_id = fp.pipe_id;
        let stdin_pipe = fp.stdin_pipe;
        let extra_pipes = fp.extra_pipes.clone();
        let others = fp.others.clone();
        let cmd = fp.command.clone();
        let output = fp.output.take();
        sess.fg_proc = None;
        sess.buf.finish_child(false, now);
        sess.buf.write_str("\n");
        let job_id = sess.shell.next_job_id;
        sess.shell.next_job_id += 1;
        sess.shell.bg_jobs.push(BackgroundJob {
            job_id,
            tid,
            command: cmd,
            finished: false,
            exit_code: 0,
            stopped: true,
            pipe_id,
            stdin_pipe,
            extra_pipes,
            others,
            output,
        });
        sess.buf.current_fg = COLOR_DIM;
        let msg = format!("[{}]  Stopped\n", job_id);
        sess.buf.write_str(&msg);
        // Abort any pending chain when a process is stopped
        sess.shell.pending_chain.clear();
        sess.show_prompt();
        sess.dirty = true;
        return;
    }
    if status != process::STILL_RUNNING {
        read_child(fp, &mut sess.buf, LAST_READS);
        sess.buf.finish_child(status != 0, now);
        let pipe_id = fp.pipe_id;
        let stdin_pipe_id = fp.stdin_pipe;
        let extra_pipes: Vec<u32> = fp.extra_pipes.clone();
        let saved = fp.output.take().map_or(Ok(()), FileOutput::finish);
        let exit_code = if saved.is_ok() { status } else { status.max(1) };
        sess.fg_proc = None;
        if pipe_id != 0 {
            ipc::pipe_close(pipe_id);
        }
        let unread = unread_input(stdin_pipe_id);
        if stdin_pipe_id != 0 {
            ipc::pipe_close(stdin_pipe_id);
        }
        for &p in &extra_pipes {
            ipc::pipe_close(p);
        }

        if let Err(message) = saved {
            sess.buf.write_str(&message);
            sess.buf.write_str("\n");
        }
        // Ctrl+C has ended a Windows program, which ^C shows already.
        if exit_code == 0xC000_013A {
            sess.buf.write_str("\n");
        } else if exit_code != 0 && exit_code != u32::MAX {
            sess.buf.current_fg = COLOR_DIM;
            let msg = anyos_std::i18n::tf("Process exited with code {}\n", &[&(exit_code)]);
            sess.buf.write_str(&msg);
        }

        // Resume pending command chain (&&, ||, ;) if there are
        // remaining commands.  The exit code of the just-finished
        // process determines whether && / || branches are taken.
        sess.shell.status = exit_code;
        if !sess.shell.pending_chain.is_empty() {
            let (cont, new_fg, _su) = sess.shell.resume_pending_chain(&mut sess.buf);
            if let Some(fp) = new_fg {
                sess.fg_proc = Some(fp);
            } else {
                // Chain finished — show prompt
                if !cont {
                    // "exit" in chain — handled by caller
                }
                sess.show_prompt();
            }
            sess.dirty = true;
            type_ahead(sess, &unread);
            return;
        }

        sess.show_prompt();
        sess.dirty = true;
        type_ahead(sess, &unread);

        // Notify when command finishes (only when window is in background)
        if !focused {
            anyui::show_notification("Terminal", anyos_std::i18n::t("Command finished"), None, 3000);
        }
    }
}

/// What was typed while a program ran, or just as it ended, and what it did
/// not read. The next command line gets it, as from the input queue of a tty.
fn unread_input(pipe: u32) -> Vec<u8> {
    let mut input = Vec::new();
    let mut bytes = [0u8; 256];
    while pipe != 0 && input.len() < 4096 {
        let n = ipc::pipe_read(pipe, &mut bytes);
        if n == 0 || n == u32::MAX {
            break;
        }
        input.extend_from_slice(&bytes[..n as usize]);
    }
    input
}

fn type_ahead(sess: &mut Session, input: &[u8]) {
    let Ok(text) = core::str::from_utf8(input) else { return };
    for c in text.chars() {
        let key = match c {
            '\r' | '\n' => KEY_ENTER,
            '\x7f' => KEY_BACKSPACE,
            // Cursor keys and mouse reports were meant for the program.
            c if c.is_control() => return,
            _ => 0,
        };
        if !handle_session_key(sess, key, if key == 0 { c as u32 } else { 0 }, 0) {
            return;
        }
    }
}
