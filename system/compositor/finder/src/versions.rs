//! An open properties window keeps the file name and stable version IDs,
//! never an index into the (possibly already different) Finder directory.
use super::{fmt_size, fs, i18n, process, refresh_current, ui, String};
use alloc::{format, rc::Rc, vec};
use anyos_std::args::quoted;
use core::cell::{Cell, RefCell};
use libfiles::versions;

const FLAGS: u32 = ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MINIMIZE | ui::WIN_FLAG_NO_MAXIMIZE;

fn warn(key: &str) {
    ui::MessageBox::show(ui::MessageBoxType::Warning, i18n::t(key), None);
}

fn date(time: u64) -> String {
    if time == 0 || time > 253402300799 {
        return "--".into();
    }
    i18n::date_time(&anyos_std::timezone::local(time as i64))
}

pub(super) fn file_size_text(bytes: u64) -> String {
    if bytes >= 1024 {
        i18n::tf("{} ({} bytes)", &[&fmt_size(bytes), &bytes])
    } else {
        i18n::tf("{} bytes", &[&bytes])
    }
}

#[derive(Clone)]
pub(super) struct Properties {
    pub open: Rc<Cell<bool>>,
    pub size: ui::Label,
    pub modified: ui::Label,
    pub mode: Option<ui::Label>,
}

impl Properties {
    fn refresh(&self, path: &str) {
        if !self.open.get() {
            return;
        }
        let mut stat = [0; 7];
        if fs::stat(path, &mut stat) != 0 || stat[0] != 0 || stat[2] & 1 != 0 {
            self.size.set_text("--");
            self.modified.set_text("--");
            if let Some(mode) = &self.mode {
                mode.set_text("--");
            }
            return;
        }
        self.size
            .set_text(&file_size_text(fs::full_size(path, stat[1])));
        self.modified.set_text(&super::fmt_date(stat[6]));
        if let Some(mode) = &self.mode {
            mode.set_text(&super::fmt_mode(stat[5], false));
        }
    }
}

pub(super) fn show(path: &str, fields: &Properties) {
    let rows = match versions::list(path) {
        Ok(rows) if rows.is_empty() => {
            ui::MessageBox::show(
                ui::MessageBoxType::Info,
                i18n::t("No earlier versions."),
                None,
            );
            return;
        }
        Ok(rows) => rows,
        Err(message) => return warn(message),
    };
    let name = path.rsplit('/').next().unwrap_or(path);
    let title = i18n::tf("{} — Versions", &[&name]);
    let win = ui::Window::new_with_flags(&title, -1, -1, 600, 338, FLAGS);
    win.set_color(ui::theme::colors().window_bg);
    // Keep the kernel order. Header clicks must never change which ID a row acts on.
    for (x, key, width) in [
        (9, "Saved", 200),
        (219, "Modified", 200),
        (429, "Size", 140),
    ] {
        let header = ui::Label::new(i18n::t(key));
        header.set_position(x, 4);
        header.set_size(width, 22);
        win.add(&header);
    }
    let grid = ui::DataGrid::new(600, 256);
    grid.set_position(0, 30);
    grid.set_manual_sort(true);
    grid.set_row_height(27);
    grid.set_header_height(0);
    grid.set_columns(&[
        ui::ColumnDef::new(i18n::t("Saved")).width(210),
        ui::ColumnDef::new(i18n::t("Modified")).width(210),
        ui::ColumnDef::new(i18n::t("Size")).width(144),
    ]);
    grid.set_row_count(rows.len() as u32);
    for (i, row) in rows.iter().enumerate() {
        grid.set_cell(i as u32, 0, &date(row.saved));
        grid.set_cell(i as u32, 1, &date(row.modified));
        grid.set_cell(i as u32, 2, &fmt_size(row.size));
    }
    grid.set_selected_row(0);
    win.add(&grid);
    let rows = Rc::new(rows);
    let active = Rc::new(Cell::new(true));
    let pending = Rc::new(Cell::new(false));
    // The properties window can outlive a change of ownership. Check
    // again when opening the list. The system enforces access at restore.
    let uid = process::getuid() as u32;
    let mut stat = [0; 7];
    let can_restore = uid == 0 || (fs::stat(path, &mut stat) == 0 && stat[3] == uid);
    for (i, label) in ["Open", "Save a Copy…", "Restore", "Delete"]
        .iter()
        .enumerate()
    {
        let button = ui::Button::new(i18n::t(label));
        button.set_position(10 + 147 * i as i32, 297);
        button.set_size(139, 30);
        if i == 2 && !can_restore {
            button.set_enabled(false);
        }
        let path = String::from(path);
        let rows = rows.clone();
        let active = active.clone();
        let pending = pending.clone();
        let fields = fields.clone();
        button.on_click(move |_| {
            if pending.get() {
                return;
            }
            let selected = grid.selected_row();
            let Some(row) = rows.get(selected as usize) else {
                return;
            };
            let id = row.id;
            let file = path.rsplit('/').next().unwrap_or(&path);
            if i == 0 {
                preview(&path, id, row.size, &date(row.saved));
            } else if i == 1 {
                if let Some(target) = ui::FileDialog::save_file(file) {
                    if active.get() && !target.is_empty() {
                        start(
                            format!("versions save {} {id} {}", quoted(&path), quoted(&target)),
                            "Could not save the copy.",
                            |_| {},
                        );
                    }
                }
            } else {
                let (action, question, detail, failure) = if i == 2 {
                    (
                        "restore",
                        "Restore this version?",
                        "The current contents will be kept as a version.",
                        "Could not restore the file version.",
                    )
                } else {
                    (
                        "delete",
                        "Delete this version?",
                        "This version will be permanently deleted.",
                        "Could not delete the file version.",
                    )
                };
                let line = format!("versions {action} {} {id}", quoted(&path));
                let active = active.clone();
                let pending = pending.clone();
                let restore = (i == 2).then(|| (fields.clone(), path.clone()));
                ui::MessageBox::question(
                    &win,
                    i18n::t("Versions"),
                    i18n::t(question),
                    &format!(
                        "{}\n{} — {}",
                        i18n::t(detail),
                        date(row.saved),
                        short_name(file)
                    ),
                    i18n::t(label),
                    i == 3,
                    move |yes| {
                        if !yes || !active.get() || pending.get() {
                            return;
                        }
                        let alive = active.clone();
                        let running = pending.clone();
                        let restore = restore.clone();
                        pending.set(start(line.clone(), failure, move |status| {
                            running.set(false);
                            // The version list and its parent close independently.
                            if status == 0 {
                                if let Some((fields, path)) = &restore {
                                    fields.refresh(path);
                                }
                            }
                            if !alive.get() {
                                return;
                            }
                            if status == 0 {
                                alive.set(false);
                                win.destroy();
                            } else {
                                // A retry must still refer to the confirmed version.
                                grid.set_selected_row(selected);
                            }
                        }));
                    },
                );
            }
        });
        win.add(&button);
    }
    win.on_close(move |_| active.set(false));
}

// A restore or a copy may take a long time. Poll the child independently
// of the lifetime of the properties window.
fn start(line: String, failure: &'static str, mut done: impl FnMut(u32) + 'static) -> bool {
    if line.len() >= process::ARGS_MAX || line.contains('\0') {
        warn(failure);
        return false;
    }
    let child = process::spawn("/System/bin/versions", &line);
    if child == u32::MAX {
        warn(failure);
        return false;
    }
    let timer = Rc::new(Cell::new(0));
    let handle = timer.clone();
    timer.set(ui::set_timer(150, move || {
        let status = process::try_waitpid(child);
        if status == process::STILL_RUNNING || status == process::STOPPED {
            return;
        }
        ui::kill_timer(handle.get());
        done(status);
        if status == 0 {
            refresh_current();
        } else if status == versions::RESTORE_BUSY_EXIT {
            warn(versions::RESTORE_BUSY);
        } else {
            warn(failure);
        }
    }));
    true
}

mod page;
use page::PAGE;

// Never launch an executable or make a visible temporary copy. Hold the
// descriptor until the preview closes, even if the original moves.
fn preview(path: &str, id: u64, size: u64, saved: &str) {
    let file = match versions::open(path, id) {
        Ok(file) => file,
        Err(message) => return warn(message),
    };
    let name = path.rsplit('/').next().unwrap_or(path);
    let win = ui::Window::new_with_flags(&format!("{name} — {saved}"), -1, -1, 560, 360, FLAGS);
    win.set_color(ui::theme::colors().window_bg);
    let area = ui::TextArea::new();
    area.set_size(560, 310);
    area.set_state(3); // Soft wrap long lines.
    area.set_read_only(true);
    win.add(&area);
    let back = ui::Button::new(i18n::t("Previous"));
    let next = ui::Button::new(i18n::t("Next"));
    let number = ui::Label::new("");
    number.set_position(154, 321);
    number.set_size(168, 28);
    win.add(&number);
    let hex = ui::Checkbox::new("Hex");
    hex.set_position(328, 321);
    hex.set_size(84, 28);
    win.add(&hex);
    let held = Rc::new(RefCell::new(Some(file)));
    let reader = held.clone();
    let at = Rc::new(Cell::new(0u64));
    let pages = size.div_ceil(PAGE).max(1);
    let selected = at.clone();
    let first_read = Rc::new(Cell::new(true));
    let load = move |index: u64| {
        if index >= pages {
            return;
        }
        let Some(fd) = reader.borrow().as_ref().map(fs::File::fd) else {
            return;
        };
        let offset = index * PAGE;
        let first = offset.min(3);
        let len = (size - offset).min(PAGE);
        let mut bytes = vec![0; (first + (size - offset).min(PAGE + 3)) as usize];
        let start = offset - first;
        if (start != 0 || !first_read.replace(false))
            && fs::lseek64(fd, start as i64, fs::SEEK_SET) != Some(start)
        {
            return warn("Could not read the file version.");
        }
        let mut used = 0;
        while used < bytes.len() {
            let n = fs::read(fd, &mut bytes[used..]) as usize;
            if n == 0 || n > bytes.len() - used {
                return warn("Could not read the file version.");
            }
            used += n;
        }
        let content = if hex.get_state() != 0 {
            page::hex(&bytes[first as usize..(first + len) as usize])
        } else {
            page::render(&bytes, first as usize, len as usize)
        };
        area.set_text(&content);
        area.set_cursor(0);
        number.set_text(&format!("{} / {}", index + 1, pages));
        back.set_enabled(index != 0);
        next.set_enabled(index + 1 < pages);
        selected.set(index);
    };
    load(0);
    for (button, x, forward) in [(back, 12, false), (next, 422, true)] {
        button.set_position(x, 321);
        button.set_size(126, 28);
        let read = load.clone();
        let pos = at.clone();
        button.on_click(move |_| {
            read(if forward {
                pos.get() + 1
            } else {
                pos.get().saturating_sub(1)
            })
        });
        win.add(&button);
    }
    hex.on_checked_changed(move |_| load(at.get()));
    win.on_close(move |_| {
        drop(held.borrow_mut().take());
    });
}

// MessageBox wraps at spaces. Keep both ends of a long unbroken file name.
fn short_name(file: &str) -> String {
    if ui::measure_text(file, 0, 12).0 <= 316 {
        return file.into();
    }
    let mut chars = file.chars();
    let prefix: String = chars.by_ref().take(12).collect();
    let tail: alloc::vec::Vec<_> = chars.rev().take(10).collect();
    format!("{prefix}…{}", tail.into_iter().rev().collect::<String>())
}
