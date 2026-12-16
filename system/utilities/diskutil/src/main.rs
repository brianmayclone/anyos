//! Native disk and volume manager. Reads inventory on the UI thread, but
//! delegates both preview and execution to the same offline editor as the
//! terminal. A preview is tied to one immutable selection and command.
#![no_std]
#![no_main]

use anyos_std::{format, fs, ipc, process, vec, String, Vec};
use libanyui_client as ui;
use libvolume::{
    guest::{inventory, probe, Raw},
    table::Table,
    Device, Result,
};
use ui::Widget;

anyos_std::entry!(main);

fn capacity(n: u64) -> String {
    for (unit, scale) in [
        ("TiB", 1u64 << 31),
        ("GiB", 1 << 21),
        ("MiB", 1 << 11),
        ("KiB", 2),
    ] {
        if n >= scale {
            let frac = (n % scale) * 10 / scale;
            return if frac == 0 {
                format!("{} {}", n / scale, unit)
            } else {
                format!("{}.{} {}", n / scale, frac, unit)
            };
        }
    }
    format!("{} B", n * 512)
}
fn clean(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() && *c != '|')
        .take(32)
        .collect()
}
struct Row {
    dev: Option<Device>,
    start: u64,
    sectors: u64,
    max: u64,
    system: bool,
    active: bool,
    format: &'static str,
}

struct Job {
    tid: u32,
    pipe: u32,
    result: Vec<u8>,
    command: String,
    apply: bool,
}
struct Window {
    devices: Vec<Device>,
    rows: Vec<Row>,
    disk: Option<Device>,
    gpt: bool,
    editable: bool,
    mounted: bool,
    disk_picker: ui::DropDown,
    refresh: ui::Button,
    header: ui::Label,
    capacity: ui::Label,
    summary: ui::Label,
    bar: ui::Canvas,
    grid: ui::DataGrid,
    selected: ui::Label,
    detail: ui::Label,
    size: ui::TextField,
    resize: ui::Button,
    format: ui::DropDown,
    erase: ui::Button,
    remove: ui::Button,
    mount: ui::Button,
    boot: ui::Button,
    status: ui::Label,
    confirm: ui::Button,
    cancel: ui::Button,
    preview: Option<String>,
    job: Option<Job>,
    ticks: u32,
    theme: u32,
}
static mut WINDOW: Option<Window> = None;
fn app() -> &'static mut Window {
    unsafe { WINDOW.as_mut().unwrap() }
}

fn place<T: Widget>(parent: &impl Widget, widget: T, x: i32, y: i32, width: u32, height: u32) -> T {
    let c = ui::Control::from_id(widget.id());
    c.set_position(x, y);
    c.set_size(width, height);
    ui::Control::from_id(parent.id()).add_child(widget.id());
    widget
}
fn label(
    parent: &impl Widget,
    text: &str,
    x: i32,
    y: i32,
    width: u32,
    size: u32,
    bold: bool,
) -> ui::Label {
    let l = place(parent, ui::Label::new(text), x, y, width, size + 9);
    l.set_font_size(size);
    if bold {
        l.set_font(1);
    }
    l.set_text_color(if bold {
        ui::theme::colors().text
    } else {
        ui::theme::colors().text_secondary
    });
    l
}
fn main() {
    if !ui::init() {
        return;
    }
    let w = ui::Window::new_with_flags(
        "Disk Utility",
        -1,
        -1,
        808,
        548,
        ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MAXIMIZE,
    );
    w.set_color(ui::theme::colors().window_bg);
    let header = label(&w, "Storage", 22, 17, 260, 22, true);
    let disk_picker = place(&w, ui::DropDown::new("No disks"), 302, 16, 374, 32);
    let refresh = place(&w, ui::Button::new("Refresh"), 686, 16, 100, 32);
    let overview = place(&w, ui::Card::new(), 20, 62, 768, 102);
    let capacity = label(&overview, "", 18, 11, 266, 16, true);
    let summary = label(&overview, "", 280, 13, 468, 13, false);
    summary.set_text_align(ui::TEXT_ALIGN_RIGHT);
    let bar = place(&overview, ui::Canvas::new(730, 46), 19, 42, 730, 46);
    let grid = place(&w, ui::DataGrid::new(768, 158), 20, 178, 768, 158);
    grid.set_columns(&[
        ui::ColumnDef::new("Volume").width(176),
        ui::ColumnDef::new("Format").width(94),
        ui::ColumnDef::new("Capacity").width(106),
        ui::ColumnDef::new("Available").width(114),
        ui::ColumnDef::new("Location").width(275),
    ]);
    grid.set_row_height(32);
    grid.set_header_height(28);
    let controls = place(&w, ui::Card::new(), 20, 350, 768, 126);
    let selected = label(&controls, "", 18, 11, 476, 16, true);
    let detail = label(&controls, "", 18, 38, 478, 12, false);
    let mount = place(&controls, ui::Button::new("Mount"), 618, 16, 132, 32);
    let boot = place(&controls, ui::Button::new("Boot flag"), 506, 16, 102, 32);
    let size = place(&controls, ui::TextField::new(), 18, 76, 108, 32);
    size.set_max_length(9);
    size.set_placeholder("Size");
    label(&controls, "MiB", 133, 82, 32, 12, false);
    let resize = place(&controls, ui::Button::new("Resize…"), 166, 76, 112, 32);
    let format = place(
        &controls,
        ui::DropDown::new("exFAT|CoreFS"),
        316,
        76,
        128,
        32,
    );
    format.set_selected_index(0);
    let erase = place(&controls, ui::Button::new("Format…"), 454, 76, 112, 32);
    let remove = place(&controls, ui::Button::new("Delete…"), 618, 76, 132, 32);
    let status = label(&w, "", 23, 502, 760, 13, false);
    let cancel = place(&w, ui::Button::new("Cancel"), 586, 494, 88, 34);
    let confirm = place(&w, ui::Button::new("Apply"), 684, 494, 102, 34);
    unsafe {
        WINDOW = Some(Window {
            devices: Vec::new(),
            rows: Vec::new(),
            disk: None,
            gpt: false,
            editable: false,
            mounted: false,
            disk_picker,
            refresh,
            header,
            capacity,
            summary,
            bar,
            grid,
            selected,
            detail,
            size,
            resize,
            format,
            erase,
            remove,
            mount,
            boot,
            status,
            confirm,
            cancel,
            preview: None,
            job: None,
            ticks: 0,
            theme: 0,
        });
    }
    let a = app();
    w.on_close(|_| ui::quit());
    a.disk_picker.on_selection_changed(|e| {
        let a = app();
        if a.busy() {
            return;
        }
        a.disk = a
            .devices
            .iter()
            .filter(|d| d.index.is_none())
            .nth(e.index as usize)
            .cloned();
        a.show_disk();
    });
    a.grid.on_selection_changed(|_| {
        let a = app();
        if !a.busy() {
            a.select();
        }
    });
    a.refresh.on_click(|_| app().reload(true));
    a.mount.on_click(|_| app().request("mount"));
    a.resize.on_click(|_| app().request("resize"));
    a.erase.on_click(|_| app().request("format"));
    a.remove.on_click(|_| app().request("delete"));
    a.boot.on_click(|_| app().request("boot"));
    a.cancel.on_click(|_| {
        let a = app();
        a.preview = None;
        a.select();
        a.notice("Preview discarded. No changes were made.", false);
    });
    a.confirm.on_click(|_| {
        let a = app();
        if let Some(cmd) = a.preview.take() {
            a.start(cmd, true);
        }
    });
    if ui::set_timer_raw(125, poll, 0) == 0 {
        ui::MessageBox::show(
            ui::MessageBoxType::Warning,
            "Could not start the disk monitor.",
            Some("Disk Utility"),
        );
        return;
    }
    a.reload(true);
    ui::run();
}
impl Window {
    fn busy(&self) -> bool {
        self.preview.is_some() || self.job.is_some()
    }
    fn notice(&self, msg: &str, error: bool) {
        let t = ui::theme::colors();
        self.status.set_text_color(if error {
            t.destructive
        } else {
            t.text_secondary
        });
        self.status.set_text(msg);
    }
    fn reload(&mut self, force: bool) {
        if self.job.is_some() {
            return;
        }
        let (mut current, error) = match inventory() {
            Ok(list) => (list, None),
            Err(e) => (Vec::new(), Some(e)),
        };
        current.sort_by_key(|d| (d.disk, d.index));
        if !force && current == self.devices && self.theme == ui::theme::colors().window_bg {
            return;
        }
        self.theme = ui::theme::colors().window_bg;
        self.preview = None;
        self.devices = current;
        let disks: Vec<_> = self.devices.iter().filter(|d| d.index.is_none()).collect();
        let pos = disks
            .iter()
            .position(|d| Some(d.disk) == self.disk.as_ref().map(|x| x.disk))
            .or_else(|| {
                disks.iter().position(|d| {
                    !self
                        .devices
                        .iter()
                        .any(|v| v.disk == d.disk && v.mount.as_deref() == Some("/"))
                })
            })
            .unwrap_or(0);
        let mut names = String::new();
        for d in &disks {
            if !names.is_empty() {
                names.push('|');
            }
            let model = clean(&d.label);
            let name = if d.removable {
                "USB / SD"
            } else if model.is_empty() {
                "Disk"
            } else {
                model.as_str()
            };
            names.push_str(&format!(
                "{}    {}    {}",
                d.name(),
                name,
                capacity(d.sectors)
            ));
        }
        self.disk_picker.set_items(if names.is_empty() {
            "No disks detected"
        } else {
            &names
        });
        self.disk_picker.set_selected_index(pos as u32);
        self.disk = disks.get(pos).map(|d| (*d).clone());
        self.show_disk();
        if let Some(e) = error {
            self.notice(e, true);
        }
    }

    fn show_disk(&mut self) {
        self.rows.clear();
        self.editable = false;
        self.gpt = false;
        self.mounted = false;
        let mut data = Vec::new();
        let t = ui::theme::colors();
        self.bar.clear(t.card_bg);
        self.capacity.set_text("");
        self.summary.set_text("");
        self.header.set_text("Storage");
        if let Some(d) = &self.disk {
            let table = Raw::from_disk(d).and_then(|raw| Table::load(&raw)).ok();
            self.gpt = table.as_ref().is_some_and(|t| t.is_gpt());
            self.editable = table.is_some() && process::getuid() == 0;
            self.header.set_text(if d.removable {
                "Removable storage"
            } else {
                "Storage"
            });
            self.capacity
                .set_text(&format!("{} capacity", capacity(d.sectors)));
            for v in self.devices.iter().filter(|v| v.disk == d.disk) {
                self.mounted |= v.mount.is_some();
                if let Some(i) = v.index {
                    let p = table.as_ref().and_then(|t| t.part(i).ok());
                    let max = p
                        .and_then(|p| table.as_ref().map(|t| t.space(p)))
                        .unwrap_or(v.sectors);
                    self.rows.push(Row {
                        dev: Some(v.clone()),
                        start: v.start,
                        sectors: v.sectors,
                        max,
                        system: p.is_none_or(|p| p.protected),
                        active: p.is_some_and(|p| p.active),
                        format: probe(v),
                    });
                }
            }
            let volumes = self.rows.len();
            let allocated = self
                .rows
                .iter()
                .fold(0u64, |sum, r| sum.saturating_add(r.sectors));
            if let Some(table) = table {
                for (start, sectors) in table.gaps() {
                    self.rows.push(Row {
                        dev: None,
                        start,
                        sectors,
                        max: sectors,
                        system: false,
                        active: false,
                        format: "",
                    });
                }
            }
            if self.rows.is_empty() {
                self.rows.push(Row {
                    dev: Some(d.clone()),
                    start: 0,
                    sectors: d.sectors,
                    max: d.sectors,
                    system: true,
                    active: false,
                    format: probe(d),
                });
            }
            self.rows.sort_by_key(|r| r.start);
            let scheme = if self.gpt {
                "GPT"
            } else if self.editable {
                "MBR"
            } else {
                "Read only"
            };
            self.summary.set_text(&format!(
                "{}    ·    {} partition{}    ·    {} allocated",
                scheme,
                volumes,
                if volumes == 1 { "" } else { "s" },
                capacity(allocated)
            ));
            self.bar.fill_rect(0, 0, 730, 16, t.separator);
            for r in &self.rows {
                let (name, free, path) = if let Some(v) = &r.dev {
                    let label = clean(&v.label);
                    let name = if label.is_empty() {
                        v.name()
                    } else {
                        format!("{}  {}", v.name(), label)
                    };
                    let path = v
                        .mount
                        .as_deref()
                        .map(clean)
                        .unwrap_or_else(|| String::from("Not mounted"));
                    let free = v
                        .mount
                        .as_ref()
                        .and_then(|m| fs::statfs(m))
                        .map(|s| capacity(s.free_bytes / 512))
                        .unwrap_or_else(|| String::from("—"));
                    let x = (r.start.saturating_mul(730) / d.sectors.max(1)).min(729) as i32;
                    let width =
                        (r.sectors.saturating_mul(730) / d.sectors.max(1)).clamp(2, 730) as u32;
                    self.bar
                        .fill_rect(x, 0, width - 1, 16, volume_color(r.format));
                    (name, free, path)
                } else {
                    (
                        String::from("Unallocated"),
                        capacity(r.sectors),
                        String::new(),
                    )
                };
                data.push(vec![
                    name,
                    String::from(r.format),
                    capacity(r.sectors),
                    free,
                    path,
                ]);
            }
            for (x, name) in [
                (0, "exFAT"),
                (128, "CoreFS"),
                (266, "Other"),
                (402, "Unallocated"),
            ] {
                let color = if name == "Unallocated" {
                    t.separator
                } else {
                    volume_color(name)
                };
                self.bar.fill_circle(x + 6, 35, 5, color);
                self.bar
                    .draw_text(x + 20, 27, t.text_secondary, 0, 12, name);
            }
        }
        let refs: Vec<Vec<&str>> = data
            .iter()
            .map(|r| r.iter().map(String::as_str).collect())
            .collect();
        self.grid.set_data(&refs);
        self.grid
            .set_selected_row(if refs.is_empty() { u32::MAX } else { 0 });
        self.select();
    }
    fn row(&self) -> Option<&Row> {
        self.rows.get(self.grid.selected_row() as usize)
    }
    fn select(&self) {
        let mut status = "Select a partition or an unallocated range.";
        let r = self.row();
        if let Some(r) = r {
            self.size.set_text(&format!("{}", r.sectors / 2048));
            if let Some(d) = &r.dev {
                self.selected.set_text(&format!(
                    "{}    ·    {}    ·    {}",
                    d.name(),
                    r.format,
                    capacity(r.sectors)
                ));
                self.detail.set_text(&format!(
                    "First sector {}    ·    Maximum size {} MiB{}",
                    r.start,
                    r.max / 2048,
                    if r.active { "    ·    Bootable" } else { "" }
                ));
                self.resize.set_text("Resize…");
                self.mount.set_text(if d.mount.is_some() {
                    "Unmount"
                } else {
                    "Mount"
                });
                status = "Preview changes before applying them. Keep a backup of important files.";
                if r.system || r.active {
                    status = "This partition is protected.";
                }
            } else {
                self.selected.set_text("New partition");
                self.detail.set_text(&format!(
                    "Up to {} MiB available here. Format the new partition separately.",
                    r.sectors / 2048
                ));
                self.resize.set_text("Create…");
                self.mount.set_text("Mount");
                status = "Enter a size to preview a new unformatted partition.";
            }
        } else {
            self.selected.set_text("No selection");
            self.detail.set_text("");
            self.size.set_text("");
        }
        if self.mounted {
            status = "Unmount all volumes on this disk before editing partitions.";
        }
        if !self.editable {
            status = "Read only. Check disk layout and administrator access.";
        }
        self.buttons();
        self.notice(status, false);
    }
    fn buttons(&self) {
        let ready = !self.busy();
        let r = self.row();
        let d = r.and_then(|r| r.dev.as_ref());
        let target = d.is_some_and(|d| d.index.is_some());
        let writable = ready && self.editable && !self.mounted && r.is_some_and(|r| !r.system);
        let edit = writable && r.is_some_and(|r| !r.active);
        let resize = edit && (!target || r.is_some_and(|r| matches!(r.format, "exFAT" | "CoreFS")));
        self.disk_picker.set_enabled(ready);
        self.refresh.set_enabled(ready);
        self.grid.set_enabled(ready);
        self.size.set_enabled(resize);
        self.resize.set_enabled(resize);
        self.format.set_enabled(edit && target);
        self.erase.set_enabled(edit && target);
        self.remove.set_enabled(edit && target);
        self.boot.set_enabled(writable && target && !self.gpt);
        self.mount.set_enabled(
            ready
                && target
                && d.is_some_and(|d| !matches!(d.mount.as_deref(), Some("/" | "/boot")))
                && r.is_some_and(|r| r.format != "Unknown"),
        );
        self.confirm.set_visible(self.preview.is_some());
        self.cancel.set_visible(self.preview.is_some());
        self.status
            .set_size(if self.preview.is_some() { 554 } else { 760 }, 26);
    }
    fn request(&mut self, action: &str) {
        if self.busy() {
            return;
        }
        let Some(r) = self.row() else {
            return;
        };
        let Some(d) = r.dev.as_ref().or(self.disk.as_ref()) else {
            return;
        };
        let name = d.name();
        let cmd = match action {
            "resize" => {
                let mut buf = [0; 32];
                let len = self.size.get_text(&mut buf) as usize;
                let Some(mib) = buf
                    .get(..len)
                    .and_then(|b| core::str::from_utf8(b).ok())
                    .and_then(|s| s.trim().parse::<u64>().ok())
                    .filter(|n| *n > 0 && *n <= r.max / 2048)
                else {
                    self.notice(
                        "Enter a positive whole number of MiB within the available space.",
                        true,
                    );
                    return;
                };
                if r.dev.is_some() {
                    format!("resize {} {}M", name, mib)
                } else {
                    format!("create {} {} {}M", name, r.start, mib)
                }
            }
            "format" => format!(
                "format {} {}",
                name,
                if self.format.selected_index() == 1 {
                    "corefs"
                } else {
                    "exfat"
                }
            ),
            "mount" if d.mount.is_some() => format!("unmount {}", name),
            _ => format!("{} {}", action, name),
        };
        self.start(
            format!("{} --expect {}", cmd, d.identity()),
            action == "mount",
        );
    }
    fn start(&mut self, command: String, apply: bool) {
        if self.job.is_some() {
            return;
        }
        let args = format!("fdisk {}{}", command, if apply { " --apply" } else { "" });
        let pipe = ipc::pipe_create(&format!("diskutil-{}", process::getpid()));
        if pipe != 0 && pipe != u32::MAX {
            let tid = process::spawn_piped("/System/sbin/fdisk", &args, pipe);
            if tid > 0 && tid < process::STOPPED {
                if apply {
                    process::detach(tid);
                }
                self.job = Some(Job {
                    tid,
                    pipe,
                    command,
                    apply,
                    result: Vec::new(),
                });
                self.buttons();
                self.notice(
                    if apply {
                        "Applying changes. Keep this disk connected."
                    } else {
                        "Checking volume layout and available space…"
                    },
                    false,
                );
                return;
            }
            ipc::pipe_close(pipe);
        }
        self.buttons();
        self.notice("Could not start the disk editor.", true);
    }
    fn done(&mut self, job: Job, code: u32) {
        ipc::pipe_close(job.pipe);
        let text = String::from_utf8_lossy(&job.result);
        let message = text
            .lines()
            .filter_map(|s| s.strip_prefix("VOLUME "))
            .last()
            .unwrap_or("");
        if code == 0 && !job.apply && message.starts_with("PLAN ") {
            let danger = job.command.starts_with("format ") || job.command.starts_with("delete ");
            self.preview = Some(job.command);
            self.confirm.set_color(if danger {
                ui::theme::colors().destructive
            } else {
                ui::theme::colors().accent
            });
            self.confirm
                .set_text(if danger { "Erase" } else { "Apply" });
            self.buttons();
            self.notice(&message[5..], danger);
        } else {
            self.reload(true);
            if job.apply && code == 0 && message.starts_with("OK ") {
                self.notice("Changes applied. The disk list has been refreshed.", false);
            } else {
                self.notice(
                    message.strip_prefix("ERROR ").unwrap_or(
                        "Could not verify the operation. Check the disk before continuing.",
                    ),
                    true,
                );
            }
        }
    }
}
fn volume_color(fs: &str) -> u32 {
    match fs {
        "exFAT" => 0xff3686ef,
        "CoreFS" => 0xff22af93,
        _ => 0xff9574e2,
    }
}
extern "C" fn poll(_: u32, _: u32, _: u64) {
    let a = app();
    if let Some(j) = a.job.as_mut() {
        let status = process::try_waitpid(j.tid);
        let mut buf = [0; 512];
        for _ in 0..8 {
            let n = ipc::pipe_read(j.pipe, &mut buf) as usize;
            if n == 0 || n > buf.len() {
                break;
            }
            if j.result.len() < 8192 {
                j.result.extend_from_slice(&buf[..n]);
            }
        }
        if status != process::STILL_RUNNING && status != process::STOPPED {
            let job = a.job.take().unwrap();
            a.done(job, status);
        }
    } else {
        a.ticks += 1;
        if a.ticks == 12 {
            a.ticks = 0;
            a.reload(false);
        }
    }
}
