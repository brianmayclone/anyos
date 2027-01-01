//! What a key does in a session, for the running program or the input line.

use alloc::string::ToString;
use anyos_std::{Vec, format, ipc, process};
use libanyui_client::{
    KEY_BACKSPACE, KEY_DELETE, KEY_DOWN, KEY_END, KEY_ENTER, KEY_ESCAPE, KEY_HOME, KEY_LEFT,
    KEY_PAGE_DOWN, KEY_PAGE_UP, KEY_RIGHT, KEY_TAB, KEY_UP, MOD_CTRL, MOD_SHIFT,
};
use libanyui_client as anyui;
use libterminal::*;

use crate::app;
use crate::completion::{handle_tab, redraw_input_line};
use crate::foreground::paste;
use crate::session::{HereDocState, Session};
use crate::shell::{BackgroundJob, Shell};
use crate::style::COLOR_DIM;

/// Handle keyboard input for the active session.
pub(crate) fn handle_session_key(sess: &mut Session, key_code: u32, char_val: u32, mods: u32) -> bool {
    // Returns false if the session wants to exit (shell "exit" command)

    // Ctrl+C: cancel foreground process, password prompt, or clear input
    if (mods & MOD_CTRL) != 0 && matches!(char_val, 0x43 | 0x63) {
        // A Linux program decides itself what the key does.
        if let Some(fp) = sess.fg_proc.as_ref().filter(|fp| ipc::pty_takes_interrupt(fp.stdin_pipe)) {
            ipc::pipe_write(fp.stdin_pipe, &[3]);
            return true;
        }
        if let Some(fp) = sess.fg_proc.take() {
            if fp.stdin_pipe != 0 {
                ipc::pipe_close(fp.stdin_pipe);
            }
            process::kill(fp.tid);
            for &tid in &fp.others {
                process::kill(tid);
            }
            if fp.pipe_id != 0 {
                ipc::pipe_close(fp.pipe_id);
            }
            for &p in &fp.extra_pipes {
                ipc::pipe_close(p);
            }
        }
        sess.heredoc = None;
        sess.su_pending_user = None;
        sess.su_password.clear();
        sess.buf.write_str("^C\n");
        sess.shell.line.clear();
        sess.shell.line.cursor = 0;
        sess.show_prompt();
        sess.dirty = true;
        return true;
    }

    // Ctrl+Z: suspend foreground process (SIGTSTP)
    if (mods & MOD_CTRL) != 0 && char_val == 'z' as u32 {
        if let Some(fp) = sess.fg_proc.take() {
            // Send SIGTSTP to stop the process
            process::send_signal(fp.tid, process::SIGTSTP);
            sess.buf.write_str("^Z\n");
            // Add to stopped jobs list
            let job_id = sess.shell.next_job_id;
            sess.shell.next_job_id += 1;
            sess.shell.bg_jobs.push(BackgroundJob {
                job_id,
                tid: fp.tid,
                command: fp.command.clone(),
                finished: false,
                exit_code: 0,
                stopped: true,
                pipe_id: fp.pipe_id,
                stdin_pipe: fp.stdin_pipe,
                extra_pipes: fp.extra_pipes,
                others: fp.others,
                output: fp.output,
            });
            let msg = format!("[{}]  Stopped\n", job_id);
            sess.buf.current_fg = COLOR_DIM;
            sess.buf.write_str(&msg);
            sess.show_prompt();
            sess.dirty = true;
        }
        return true;
    }

    if (mods & MOD_CTRL) != 0 && matches!(char_val, 0x56 | 0x76) {
        paste(sess);
        return true;
    }

    // Here-document collection mode
    if sess.heredoc.is_some() {
        match key_code {
            KEY_ENTER => {
                let input_line = core::mem::take(&mut sess.shell.line.text);
                sess.buf.write_char('\n');
                sess.shell.line.cursor = 0;

                let hd = sess.heredoc.as_mut().unwrap();
                if input_line == hd.delimiter {
                    let hd = sess.heredoc.take().unwrap();
                    sess.shell.line.text = hd.command;
                    return submit_line(sess, Some(hd.input));
                } else {
                    hd.input.extend_from_slice(input_line.as_bytes());
                    hd.input.push(b'\n');
                    // Show heredoc prompt (> )
                    sess.buf.current_fg = COLOR_DIM;
                    sess.buf.write_str("> ");
                    sess.buf.current_fg = COLOR_FG;
                }
                sess.dirty = true;
            }
            KEY_BACKSPACE => {
                sess.shell.backspace();
                sess.buf.backspace();
                sess.dirty = true;
            }
            _ => {
                if (mods & MOD_CTRL) == 0 {
                    if let Some(c) = char::from_u32(char_val).filter(|c| !c.is_control()) {
                        sess.shell.insert_char(c);
                        sess.buf.write_char(c);
                        sess.dirty = true;
                    }
                }
            }
        }
        return true;
    }

    if sess.su_pending_user.is_some() {
        match key_code {
            KEY_ENTER => {
                sess.buf.write_char('\n');
                let username = sess.su_pending_user.take().unwrap();
                Shell::do_su(&username, &sess.su_password, &mut sess.buf);
                sess.su_password.clear();
                sess.show_prompt();
                sess.dirty = true;
            }
            KEY_BACKSPACE => {
                if !sess.su_password.is_empty() {
                    sess.su_password.pop();
                    sess.buf.backspace();
                    sess.dirty = true;
                }
            }
            _ => {
                if char_val > 0 && (mods & MOD_CTRL) == 0 {
                    if let Some(c) = char::from_u32(char_val) {
                        if !c.is_control() {
                            sess.su_password.push(c);
                            sess.buf.write_char('*');
                            sess.dirty = true;
                        }
                    }
                }
            }
        }
        return true;
    }

    if sess.fg_proc.is_none() {
        match key_code {
            KEY_ENTER => {
                // Check for here-document before submit
                let trimmed_input = sess
                    .shell
                    .line
                    .text
                    .trim_matches(|c: char| c == ' ')
                    .to_string();
                match anyos_std::shell::parse_heredoc(&trimmed_input) {
                    Ok(None) => return submit_line(sess, None),
                    Ok(Some((command, delimiter))) => {
                        sess.buf.write_char('\n');
                        sess.buf.current_fg = COLOR_DIM;
                        sess.buf.write_str("> ");
                        sess.buf.current_fg = COLOR_FG;
                        sess.heredoc = Some(HereDocState { delimiter, command, input: Vec::new() });
                        sess.shell.history.push(&trimmed_input);
                        sess.shell.history.save();
                        sess.shell.line.clear();
                    }
                    Err(()) => {
                        sess.shell.line.clear();
                        sess.shell.status = 2;
                        sess.buf.write_char('\n');
                        sess.buf.write_str(anyos_std::i18n::t("Unsupported here-document syntax"));
                        sess.buf.write_char('\n');
                        sess.show_prompt();
                    }
                }
                sess.dirty = true;
            }
            KEY_BACKSPACE => {
                if sess.shell.line.cursor > 0 {
                    sess.shell.backspace();
                    sess.buf.backspace();
                    sess.dirty = true;
                }
            }
            KEY_UP => {
                sess.shell.history_up();
                redraw_input_line(&mut sess.buf, &sess.shell);
                sess.dirty = true;
            }
            KEY_DOWN => {
                sess.shell.history_down();
                redraw_input_line(&mut sess.buf, &sess.shell);
                sess.dirty = true;
            }
            KEY_LEFT => {
                if sess.shell.line.cursor > 0 {
                    sess.shell.cursor_left();
                    sess.buf.cursor_col -= 1;
                    sess.dirty = true;
                }
            }
            KEY_RIGHT => {
                if sess.shell.line.cursor < sess.shell.char_count() {
                    sess.shell.cursor_right();
                    sess.buf.cursor_col += 1;
                    sess.dirty = true;
                }
            }
            KEY_HOME => {
                if sess.shell.line.cursor > 0 {
                    sess.buf.cursor_col -= sess.shell.line.cursor;
                    sess.shell.cursor_home();
                    sess.dirty = true;
                }
            }
            KEY_END => {
                let char_count = sess.shell.line.char_count();
                if sess.shell.line.cursor < char_count {
                    sess.buf.cursor_col += char_count - sess.shell.line.cursor;
                    sess.shell.cursor_end();
                    sess.dirty = true;
                }
            }
            KEY_DELETE => {
                if sess.shell.line.cursor < sess.shell.char_count() {
                    sess.shell.delete_at_cursor();
                    let row = sess.buf.cursor_row;
                    let col = sess.buf.cursor_col;
                    if row < sess.buf.lines.len() && col < sess.buf.lines[row].len() {
                        sess.buf.lines[row].remove(col);
                    }
                    sess.dirty = true;
                }
            }
            KEY_TAB => {
                handle_tab(&mut sess.shell, &mut sess.buf);
                sess.dirty = true;
            }
            _ => {
                if char_val > 0 && (mods & MOD_CTRL) == 0 {
                    if let Some(c) = char::from_u32(char_val) {
                        if !c.is_control() {
                            let at_end = sess.shell.line.cursor >= sess.shell.char_count();
                            sess.shell.insert_char(c);
                            if at_end {
                                sess.buf.write_char(c);
                            } else {
                                sess.buf.ensure_line(sess.buf.cursor_row);
                                let row = sess.buf.cursor_row;
                                let col = sess.buf.cursor_col;
                                let color = sess.buf.current_fg;
                                let w = char_width(c);
                                sess.buf.lines[row].insert(
                                    col,
                                    Cell {
                                        ch: c,
                                        fg: color,
                                        bg: 0,
                                        attr: 0,
                                        width: w as u8,
                                        combining: '\0',
                                        link_id: 0,
                                    },
                                );
                                sess.buf.cursor_col += 1;
                            }
                            sess.dirty = true;
                        }
                    }
                }
            }
        }
    } else {
        // Foreground process running — forward keyboard input to its stdin pipe.
        // For pipeline processes stdin_pipe==0 (their stdin is wired to the data
        // pipe); use term_kbd_pipe so pager programs (more/less) can receive keys.
        if let Some(ref fp) = sess.fg_proc {
            let kbd_target = if fp.stdin_pipe != 0 {
                fp.stdin_pipe
            } else {
                app().term_kbd_pipe
            };
            if kbd_target != 0 {
                // The terminal device shows what is typed, or the program does.
                match key_code {
                    KEY_ENTER => {
                        // The line discipline turns this into a line end
                        // unless the program reads single keys.
                        let key: &[u8] = if fp.stdin_pipe != 0 { b"\r" } else { b"\n" };
                        ipc::pipe_write(kbd_target, key);
                    }
                    KEY_BACKSPACE => {
                        ipc::pipe_write(kbd_target, &[0x7f]);
                    }
                    KEY_TAB => {
                        ipc::pipe_write(kbd_target, b"\t");
                    }
                    KEY_ESCAPE => {
                        ipc::pipe_write(kbd_target, b"\x1b");
                    }
                    KEY_UP => {
                        ipc::pipe_write(kbd_target, b"\x1b[A");
                    }
                    KEY_DOWN => {
                        ipc::pipe_write(kbd_target, b"\x1b[B");
                    }
                    KEY_RIGHT => {
                        ipc::pipe_write(kbd_target, b"\x1b[C");
                    }
                    KEY_LEFT => {
                        ipc::pipe_write(kbd_target, b"\x1b[D");
                    }
                    KEY_HOME => {
                        ipc::pipe_write(kbd_target, b"\x1b[H");
                    }
                    KEY_END => {
                        ipc::pipe_write(kbd_target, b"\x1b[F");
                    }
                    KEY_DELETE => {
                        ipc::pipe_write(kbd_target, b"\x1b[3~");
                    }
                    // Shift+PageUp/Down is handled globally for scrollback; only forward plain PageUp/Down
                    KEY_PAGE_UP if (mods & MOD_SHIFT) == 0 => {
                        ipc::pipe_write(kbd_target, b"\x1b[5~");
                    }
                    KEY_PAGE_DOWN if (mods & MOD_SHIFT) == 0 => {
                        ipc::pipe_write(kbd_target, b"\x1b[6~");
                    }
                    anyui::KEY_F1..=anyui::KEY_F12 => {
                        let key = anyos_std::keys::KEY_F1 + (key_code - anyui::KEY_F1);
                        ipc::pipe_write(kbd_target, anyos_std::keys::encode(key, &mut [0; 8]));
                    }
                    _ => {
                        if char_val > 0 {
                            if (mods & MOD_CTRL) != 0 && char_val < 128 {
                                let c = char_val as u8;
                                let ctrl_code = if c >= b'a' && c <= b'z' {
                                    c - b'a' + 1
                                } else if c >= b'A' && c <= b'Z' {
                                    c - b'A' + 1
                                } else {
                                    0
                                };
                                if ctrl_code > 0 {
                                    ipc::pipe_write(kbd_target, &[ctrl_code]);
                                }
                            } else if let Some(c) = char::from_u32(char_val) {
                                if !c.is_control() {
                                    let mut utf8_buf = [0u8; 4];
                                    let encoded = c.encode_utf8(&mut utf8_buf);
                                    ipc::pipe_write(kbd_target, encoded.as_bytes());
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    true
}

/// The here-document header has already been echoed and saved to history.
fn submit_line(sess: &mut Session, input: Option<Vec<u8>>) -> bool {
    let (cont, fg, su) = sess.shell.submit(&mut sess.buf, input);
    if !cont {
        return false;
    }
    if let Some(fp) = fg {
        sess.fg_proc = Some(fp);
    } else if let Some(user) = su {
        sess.su_pending_user = Some(user);
        sess.su_password.clear();
    } else {
        sess.show_prompt();
    }
    sess.dirty = true;
    true
}
