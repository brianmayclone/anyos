//! Native disk and volume manager. Reads inventory on the UI thread, but
//! delegates both preview and execution to the same offline editor as the
//! terminal. A preview is tied to one immutable selection and command.
#![no_std]
#![no_main]

mod plan;

use anyos_std::{format, fs, ipc, process, vec, String, Vec};
use anyos_std::i18n::{t as tr, tf};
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
                format!("{} {}", anyos_std::i18n::decimal(n / scale * 10 + frac), unit)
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
    can_resize: bool,
    active: bool,
    format: &'static str,
}

const EDITOR: &str = "/System/sbin/fdisk";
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
    initialize: ui::Button,
    setup: bool,
    header: ui::Label,
    capacity: ui::Label,
    summary: ui::Label,
    overview: ui::Card,
    controls: ui::Card,
    bar: ui::Canvas,
    grid: ui::DataGrid,
    selected: ui::Label,
    detail: ui::Label,
    main: ui::Window,
    dialog: Option<ui::Window>,
    resize: ui::Button,
    manage: ui::Button,
    mount: ui::Button,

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
/// Fits a screen of 1024x768 at 150 %.
const MIN_W: u32 = 620;
const MIN_H: u32 = 370;

fn main() {
    if !ui::init() {
        return;
    }
    anyos_std::i18n::init();
    let (_, _, area_w, area_h) = ui::work_area();
    let w = ui::Window::new_with_flags(
        tr("Disk Utility"),
        -1,
        -1,
        area_w.saturating_sub(28).clamp(MIN_W, 808),
        area_h.saturating_sub(40).clamp(MIN_H, 548),
        0,
    );
    w.set_min_size(MIN_W, MIN_H);
    w.set_color(ui::theme::colors().window_bg);
    let header = label(&w, tr("Storage"), 22, 17, 260, 22, true);
    let initialize = place(&w, ui::Button::new(tr("Erase disk…")), 168, 16, 124, 32);
    let disk_picker = place(&w, ui::DropDown::new(tr("No disks")), 302, 16, 374, 32);
    let refresh = place(&w, ui::Button::new(tr("Refresh")), 686, 16, 100, 32);
    let overview = place(&w, ui::Card::new(), 20, 62, 768, 102);
    let capacity = label(&overview, "", 18, 11, 266, 16, true);
    let summary = label(&overview, "", 280, 13, 468, 13, false);
    summary.set_text_align(ui::TEXT_ALIGN_RIGHT);
    let bar = place(&overview, ui::Canvas::new(730, 46), 19, 42, 730, 46);
    let grid = place(&w, ui::DataGrid::new(768, 202), 20, 178, 768, 202);
    grid.set_columns(&[
        ui::ColumnDef::new(tr("Volume name")).width(176),
        ui::ColumnDef::new(tr("Format")).width(94),
        ui::ColumnDef::new(tr("Capacity")).width(106),
        ui::ColumnDef::new(tr("Available")).width(114),
        ui::ColumnDef::new(tr("Location")).width(275),
    ]);
    grid.set_row_height(32);
    grid.set_header_height(28);
    let controls = place(&w, ui::Card::new(), 20, 394, 768, 82);
    let selected = label(&controls, "", 18, 14, 360, 16, true);
    let detail = label(&controls, "", 18, 43, 376, 12, false);
    let manage = place(&controls, ui::Button::new(tr("More…")), 406, 24, 96, 34);
    let resize = place(&controls, ui::Button::new(tr("Resize…")), 512, 24, 112, 34);
    let mount = place(&controls, ui::Button::new(tr("Mount")), 634, 24, 116, 34);
    let status = label(&w, "", 23, 502, 760, 13, false);
    let cancel = place(&w, ui::Button::new(tr("Cancel")), 586, 494, 88, 34);
    let confirm = place(&w, ui::Button::new(tr("Apply")), 684, 494, 102, 34);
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
            initialize,
            setup: false,
            header,
            capacity,
            summary,
            overview,
            controls,
            bar,
            grid,
            selected,
            detail,
            main: w,
            dialog: None,
            resize,
            manage,
            mount,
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
    w.on_theme_changed(|_| app().show_disk());
    w.on_resize(|_| {
        let a = app();
        a.layout();
        a.paint_bar();
    });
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
    a.initialize.on_click(|_| app().initialize_dialog());
    a.refresh.on_click(|_| app().reload(true));
    a.mount.on_click(|_| app().request("mount"));
    a.resize.on_click(|_| app().size_dialog());
    a.manage.on_click(|_| app().manage_dialog());
    a.cancel.on_click(|_| {
        let a = app();
        a.preview = None;
        a.select();
        a.notice(tr("Preview discarded. No changes were made."), false);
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
            tr("Could not start the disk monitor."),
            Some(tr("Disk Utility")),
        );
        return;
    }
    a.layout();
    a.reload(true);
    ui::run();
}
impl Window {
    fn busy(&self) -> bool {
        self.preview.is_some() || self.job.is_some() || self.dialog.is_some()
    }
    fn notice(&self, msg: &str, error: bool) {
        let t = ui::theme::colors();
        self.status.set_text_color(if error { t.text } else { t.text_secondary });
        self.status.set_mark(if error { ui::Mark::Error } else { ui::Mark::None });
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
        self.close_dialog();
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
                tr("Disk")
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
            tr("No disks detected")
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

    fn bar_width(&self) -> u32 {
        self.main.get_size().0.max(MIN_W) - 78
    }
    /// Lists and buttons follow the size of the window.
    fn layout(&self) {
        let (w, h) = self.main.get_size();
        let (w, h) = (w.max(MIN_W), h.max(MIN_H));
        let at = |id: u32, x: u32, y: u32, width: u32, height: u32| {
            let c = ui::Control::from_id(id);
            c.set_position(x as i32, y as i32);
            c.set_size(width, height);
        };
        let card = w - 40;
        // Less air on a small screen leaves room for the list.
        let tight = h < 460;
        let (top, foot) = if tight { (54, 40) } else { (62, 54) };
        let (card_h, gap) = if tight { (74, 8) } else { (82, 14) };
        let controls = h - foot - card_h - if tight { 4 } else { 18 };
        at(self.disk_picker.id(), 302, 16, w - 434, 32);
        at(self.refresh.id(), w - 122, 16, 100, 32);
        at(self.overview.id(), 20, top, card, 102);
        at(self.summary.id(), 220, 13, card - 240, 22);
        at(self.bar.id(), 19, 42, self.bar_width(), 46);
        at(self.grid.id(), 20, top + 102 + gap, card, controls - top - 102 - 2 * gap);
        self.grid.set_column_width(4, (card - 510).max(70));
        at(self.controls.id(), 20, controls, card, card_h);
        at(self.selected.id(), 18, if tight { 10 } else { 14 }, card - 390, 25);
        at(self.detail.id(), 18, if tight { 38 } else { 43 }, card - 390, 21);
        at(self.manage.id(), card - 362, 24, 96, 34);
        at(self.mount.id(), card - 134, 24, 116, 34);
        ui::Control::from_id(self.status.id()).set_position(23, (h - foot + 8) as i32);
        at(self.cancel.id(), w - 222, h - foot, 88, 34);
        at(self.confirm.id(), w - 124, h - foot, 102, 34);
        self.buttons();
    }
    /// The partitions of the disk side by side, and what the colours mean
    fn paint_bar(&self) {
        let t = ui::theme::colors();
        self.bar.clear(t.card_bg);
        let Some(d) = &self.disk else { return };
        let width = self.bar_width() as u64;
        let sectors = d.sectors.max(1);
        self.bar.fill_rect(0, 0, width as u32, 16, t.separator);
        for r in self.rows.iter().filter(|r| r.dev.is_some()) {
            let x = (r.start.saturating_mul(width) / sectors).min(width - 1) as i32;
            let part = (r.sectors.saturating_mul(width) / sectors).clamp(2, width) as u32;
            self.bar.fill_rect(x, 0, part - 1, 16, volume_color(r.format));
        }
        for (x, name) in [
            (0, "exFAT"),
            (128, "Other"),
            (264, "Unallocated"),
        ] {
            let color = if name == "Unallocated" {
                t.separator
            } else {
                volume_color(name)
            };
            self.bar.fill_circle(x + 6, 35, 5, color);
            self.bar
                .draw_text(x + 20, 27, t.text_secondary, 0, 12, tr(name));
        }
    }
    fn show_disk(&mut self) {
        // The same place on the same disk stays selected after a change.
        let shown = self.rows.iter().find_map(|r| r.dev.as_ref()).map(|d| d.disk);
        let selected = self.row().map(|r| r.start)
            .filter(|_| shown.is_some() && shown == self.disk.as_ref().map(|d| d.disk));
        self.rows.clear();
        self.editable = false;
        self.gpt = false;
        self.mounted = false;
        self.setup = self.disk.as_ref().is_some_and(libvolume::guest::setup_target);
        let mut data = Vec::new();
        let t = ui::theme::colors();
        self.capacity.set_text("");
        self.summary.set_text("");
        self.header.set_text(tr("Storage"));
        if let Some(d) = &self.disk {
            let table = libvolume::guest::layout(d);
            self.gpt = table.as_ref().is_some_and(|t| t.gpt);
            // Whoever is not root is asked before a change.
            self.editable = table.is_some();
            self.header.set_text(if d.removable && !self.setup {
                tr("Removable storage")
            } else {
                tr("Storage")
            });
            self.capacity
                .set_text(&tf("{} capacity", &[&capacity(d.sectors)]));
            let ntfs_helper = fs::stat(libvolume::ntfs::HELPER_PATH, &mut [0; 7]) == 0;
            for v in self.devices.iter().filter(|v| v.disk == d.disk) {
                self.mounted |= v.mount.is_some();
                if let Some(i) = v.index {
                    let p = table.as_ref().and_then(|t| t.part(i));
                    let max = p
                        .and_then(|p| table.as_ref().map(|t| t.space(p)))
                        .unwrap_or(v.sectors);
                    let format = probe(v);
                    self.rows.push(Row {
                        can_resize: (format != "NTFS" || ntfs_helper) && p.is_some_and(|p| {
                            p.start == v.start
                                && p.sectors == v.sectors
                                && libvolume::resize_candidate(p, self.gpt, format)
                        }),
                        dev: Some(v.clone()),
                        start: v.start,
                        sectors: v.sectors,
                        max,
                        system: p.is_none_or(|p| p.protected),
                        active: p.is_some_and(|p| p.active),
                        format,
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
                        can_resize: sectors >= 2048,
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
                    can_resize: false,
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
                tr("Read only")
            };
            self.summary.set_text(&if volumes == 1 {
                tf("{}    ·    {} partition    ·    {} allocated", &[&scheme, &volumes, &capacity(allocated)])
            } else {
                tf("{}    ·    {} partitions    ·    {} allocated", &[&scheme, &volumes, &capacity(allocated)])
            });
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
                        .unwrap_or_else(|| String::from(tr("Not mounted")));
                    let free = v
                        .mount
                        .as_ref()
                        .and_then(|m| fs::statfs(m))
                        .map(|s| capacity(s.free_bytes / 512))
                        .unwrap_or_else(|| String::from("—"));
                    (name, free, path)
                } else {
                    (
                        String::from(tr("Unallocated")),
                        capacity(r.sectors),
                        String::new(),
                    )
                };
                data.push(vec![
                    name,
                    String::from(tr(r.format)),
                    capacity(r.sectors),
                    free,
                    path,
                ]);
            }
        }
        let refs: Vec<Vec<&str>> = data
            .iter()
            .map(|r| r.iter().map(String::as_str).collect())
            .collect();
        self.paint_bar();
        self.grid.set_data(&refs);
        let row = self.rows.iter().position(|r| Some(r.start) == selected).unwrap_or(0);
        self.grid
            .set_selected_row(if refs.is_empty() { u32::MAX } else { row as u32 });
        self.select();
    }
    fn row(&self) -> Option<&Row> {
        self.rows.get(self.grid.selected_row() as usize)
    }
    fn select(&self) {
        let mut status = tr("Select a partition or an unallocated range.");
        let r = self.row();
        if let Some(r) = r {
            if let Some(d) = &r.dev {
                self.selected.set_text(&format!(
                    "{}    ·    {}    ·    {}",
                    d.name(),
                    tr(r.format),
                    capacity(r.sectors)
                ));
                self.detail.set_text(&format!("{}{}",
                    tf("Maximum {}", &[&capacity(if r.format == "NTFS" { r.sectors } else { r.max })]),
                    if r.active { tr("    ·    Bootable") } else { "" }));
                self.resize.set_text(tr(if r.format == "NTFS" { "Shrink…" } else { "Resize…" }));
                self.mount.set_text(if d.mount.is_some() {
                    tr("Unmount")
                } else {
                    tr("Mount")
                });
                status = tr("Preview changes before applying them. Keep a backup of important files.");
                if !r.can_resize {
                    status = tr("This partition does not support resizing.");
                } else if r.format == "NTFS" {
                    status = tr("Shrink an offline NTFS volume to make room for another partition.");
                }
                if r.system || r.active {
                    status = if self.setup && !self.mounted {
                        tr("System partition. Choose More to delete it. Resizing is unavailable.")
                    } else { tr("This partition is protected.") };
                }
            } else {
                self.selected.set_text(tr("New partition"));
                self.detail
                    .set_text(&tf("Up to {} available here.", &[&capacity(r.sectors)]));
                self.resize.set_text(tr("Create…"));
                self.mount.set_text(tr("Mount"));
                status = tr("Create a partition here, then format it separately.");
            }
        } else {
            self.selected.set_text(tr("No selection"));
            self.detail.set_text("");
        }
        if self.mounted {
            status = tr("Unmount all volumes on this disk before editing partitions.");
        }
        if !self.editable {
            status = tr("Read only. This disk has no partitions that can be edited.");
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
        let can_resize = edit && r.is_some_and(|r| r.can_resize);
        self.disk_picker.set_enabled(ready);
        self.refresh.set_enabled(ready);
        self.grid.set_enabled(ready);
        self.initialize.set_visible(self.setup);
        self.initialize.set_enabled(ready && self.setup && !self.mounted);
        let manage = target && (writable || (self.setup && self.editable && !self.mounted));
        self.manage.set_visible(manage);
        self.manage.set_enabled(manage);
        self.resize.set_visible(can_resize);
        let right = self.bar_width() as i32 + 38;
        self.resize.set_position(right - if target { 256 } else { 130 }, 24);
        self.resize.set_enabled(can_resize);
        self.mount.set_visible(target);
        self.mount.set_enabled(
            ready
                && target
                && d.is_some_and(|d| !matches!(d.mount.as_deref(), Some("/" | "/boot")))
                && r.is_some_and(|r| r.format != "Unknown"),
        );
        self.confirm.set_visible(self.preview.is_some());
        self.cancel.set_visible(self.preview.is_some());
        self.status
            .set_size(self.bar_width() - if self.preview.is_some() { 176 } else { 0 }, 26);
    }
    fn close_dialog(&mut self) {
        if let Some(dialog) = self.dialog.take() {
            dialog.destroy();
        }
    }

    fn modal(&mut self, title: &str, height: u32) -> ui::Window {
        anyos_std::i18n::init();
    let w = ui::Window::new_with_flags(
            title,
            -1,
            -1,
            456,
            height,
            ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MAXIMIZE | ui::WIN_FLAG_NO_MINIMIZE,
        );
        w.set_color(ui::theme::colors().window_bg);
        w.set_modal(&self.main);
        w.on_close_request(|_| app().close_dialog());
        w.on_key_down(|e| {
            if e.keycode == ui::KEY_ESCAPE {
                app().close_dialog();
            }
        });
        self.dialog = Some(w);
        w
    }

    fn size_dialog(&mut self) {
        if self.busy() || !self.editable || self.mounted {
            return;
        }
        let Some(row) = self.row().filter(|r| r.can_resize) else {
            return;
        };
        let Some(dev) = row.dev.as_ref().or(self.disk.as_ref()) else {
            return;
        };
        let create = row.dev.is_none();
        let shrink = row.format == "NTFS";
        let name = dev.name();
        let title = format!(
            "{} {}",
            if create {
                tr("Create a partition on")
            } else if shrink {
                tr("Shrink")
            } else {
                tr("Resize")
            },
            name
        );
        let available = row.max;
        let current = row.sectors;
        let max = if shrink { current.saturating_sub(1) } else { available } / 2048;
        let prefix = if create {
            format!("create {} {}", name, row.start)
        } else {
            format!("resize {}", name)
        };
        let identity = dev.identity();
        let w = self.modal(
            if create {
                tr("Create partition")
            } else if shrink {
                tr("Shrink NTFS partition")
            } else {
                tr("Resize partition")
            },
            272,
        );
        label(&w, &title, 22, 18, 412, 19, true);
        label(
            &w,
            &tf("{} {}    ·    Maximum {} MiB", &[&(if create { tr("Available") } else { tr("Current size") }), &capacity(current), &max]),
            22,
            52,
            412,
            13,
            false,
        );
        label(&w, tr("New size"), 22, 100, 133, 14, true);
        let size = place(&w, ui::TextField::new(), 156, 90, 218, 36);
        size.set_max_length(9);
        if create || (!shrink && current % 2048 == 0) {
            size.set_text(&format!("{}", current / 2048));
        }
        label(&w, "MiB", 386, 100, 46, 14, false);
        let hint = label(&w, "", 22, 143, 412, 13, false);
        label(
            &w,
            tr("Preview checks the layout without writing to disk."),
            22,
            172,
            412,
            13,
            false,
        );
        let cancel = place(&w, ui::Button::new(tr("Cancel")), 218, 216, 96, 34);
        let preview = place(&w, ui::Button::new(tr("Preview")), 324, 216, 110, 34);
        preview.set_color(ui::theme::colors().accent);
        let update = move || {
            let mut buf = [0; 32];
            let len = size.get_text(&mut buf) as usize;
            let mib = buf
                .get(..len)
                .and_then(|b| core::str::from_utf8(b).ok())
                .and_then(|s| s.trim().parse::<u64>().ok())
                .filter(|n| *n > 0 && *n <= max);
            let valid = mib.is_some_and(|n| create || n * 2048 != current);
            preview.set_enabled(valid);
            let colors = ui::theme::colors();
            hint.set_text_color(if mib.is_none() {
                colors.destructive
            } else {
                colors.text_secondary
            });
            match mib {
                None => hint.set_text(&tf("Enter a whole number between 1 and {} MiB.", &[&max])),
                Some(_) if !valid => hint.set_text(tr("Enter a different size to preview the change.")),
                Some(n) => hint.set_text(&tf("{} will remain unallocated.", &[&capacity(available - n * 2048)])),
            }
            mib.filter(|_| valid)
        };
        update();
        size.on_text_changed(move |_| {
            update();
        });
        let submit = move || {
            if let Some(n) = update() {
                let a = app();
                if a.dialog.as_ref().map(|d| d.id()) != Some(w.id()) {
                    return;
                }
                a.close_dialog();
                a.start(format!("{} {}M --expect {}", prefix, n, identity), false);
            }
        };
        let submit_key = submit.clone();
        size.on_submit(move |_| submit_key());
        preview.on_click(move |_| submit());
        cancel.on_click(|_| app().close_dialog());
        size.focus();
        size.select_all();
    }

    fn initialize_dialog(&mut self) {
        if self.busy() || !self.setup || self.mounted { return; }
        let Some(disk) = self.disk.clone() else { return };
        let w = self.modal(tr("Erase entire disk"), 230);
        label(&w, &format!("{}   ·   {}", disk.name(), capacity(disk.sectors)), 22, 16, 412, 18, true);
        label(&w, tr("All partitions, operating systems and files will be lost."), 22, 52, 412, 13, false);
        label(&w, tr("Choose GPT for UEFI or MBR for legacy BIOS."), 22, 78, 412, 13, false);
        let scheme = place(&w, ui::DropDown::new("GPT|MBR"), 22, 112, 412, 32);
        scheme.set_selected_index(0);
        place(&w, ui::Button::new(tr("Cancel")), 198, 174, 106, 34).on_click(|_| app().close_dialog());
        place(&w, ui::Button::new(tr("Preview")), 314, 174, 120, 34).on_click(move |_| {
            let kind = if scheme.selected_index() == 1 { "mbr" } else { "gpt" };
            let a = app();
            a.close_dialog();
            a.start(format!("initialize {} {} --expect {}", disk.name(), kind, disk.identity()), false);
        });
    }

    fn manage_dialog(&mut self) {
        if self.busy() || !self.editable || self.mounted {
            return;
        }
        let Some(row) = self.row().filter(|r| !r.system || self.setup) else {
            return;
        };
        let Some(dev) = &row.dev else { return };
        let title = format!("{}    ·    {}", dev.name(), capacity(row.sectors));
        let active = row.active;
        let system = row.system;
        let boot = !self.gpt && !system;
        let w = self.modal(tr("Partition actions"), if boot { 262 } else { 212 });
        label(&w, &title, 22, 18, 412, 19, true);
        label(
            &w,
            tr("Review each change before applying it."),
            22,
            50,
            412,
            13,
            false,
        );
        // anyOS uses exFAT, there is nothing to choose.
        let format = place(&w, ui::Button::new(tr("Format…")), 22, 92, 412, 32);
        format.set_enabled(!active && !system);
        format.on_click(move |_| {
            app().close_dialog();
            app().request("format exfat");
        });
        if boot {
            let flag = place(
                &w,
                ui::Button::new(if active {
                    tr("Clear boot flag…")
                } else {
                    tr("Set boot flag…")
                }),
                22,
                142,
                412,
                32,
            );
            flag.on_click(|_| {
                app().close_dialog();
                app().request("boot");
            });
        }
        let y = if boot { 206 } else { 156 };
        let delete = place(&w, ui::Button::new(tr("Delete partition…")), 22, y, 184, 34);
        delete.set_enabled(self.setup || !active);
        delete.on_click(|_| {
            app().close_dialog();
            app().request("delete");
        });
        place(&w, ui::Button::new(tr("Cancel")), 328, y, 106, 34).on_click(|_| app().close_dialog());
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
            "format exfat" => format!("format {} exfat", name),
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
        let admin = process::getuid() == 0;
        if !apply && !admin {
            // The check reads the disk itself, which needs the password. So it
            // happens together with the change, and there is one question.
            return self.offer(command, "");
        }
        let args = format!("fdisk {}{}", command, if apply { " --apply" } else { "" });
        let mounts = command.starts_with("mount ") || command.starts_with("unmount ");
        let (program, args) = if mounts {
            (String::from(EDITOR), args)
        } else {
            anyos_std::authorization::as_admin(EDITOR, &args)
        };
        let pipe = ipc::pipe_create(&format!("diskutil-{}", process::getpid()));
        if pipe != 0 && pipe != u32::MAX {
            let tid = process::spawn_piped(&program, &args, pipe);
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
                    if apply && !admin && !mounts {
                        tr("Waiting for an administrator to agree.")
                    } else if apply {
                        tr("Applying changes. Keep this disk connected.")
                    } else {
                        tr("Checking volume layout and available space…")
                    },
                    false,
                );
                return;
            }
            ipc::pipe_close(pipe);
        }
        self.buttons();
        self.notice(tr("Could not start the disk editor."), true);
    }
    /// Show what a change would do. The button below starts it.
    fn offer(&mut self, command: String, detail: &str) {
        let danger = command.starts_with("initialize ") || command.starts_with("format ") || command.starts_with("delete ");
        let name = command.split(' ').nth(1).unwrap_or("");
        let sectors = self.devices.iter().find(|d| d.name() == name).map_or(0, |d| d.sectors);
        let text = plan::describe(&command, sectors, detail, capacity)
            .unwrap_or_else(|| String::from(detail.get(5..).unwrap_or(&command)));
        self.preview = Some(command);
        self.confirm.set_color(if danger {
            ui::theme::colors().destructive
        } else {
            ui::theme::colors().accent
        });
        self.confirm
            .set_text(if danger { tr("Erase") } else { tr("Apply") });
        self.buttons();
        self.notice(&text, danger);
        if danger {
            self.status.set_mark(ui::Mark::Warning);
        }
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
            self.offer(job.command, message);
        } else if code == anyos_std::authorization::NOT_ALLOWED {
            self.notice(tr("Nothing was changed. An administrator has to agree."), true);
            self.buttons();
        } else {
            self.reload(true);
            if job.apply && code == 0 && message.starts_with("OK ") {
                self.notice(tr("Changes applied. The disk list has been refreshed."), false);
            } else {
                self.notice(
                    message.strip_prefix("ERROR ").map(tr).unwrap_or(
                        tr("Could not verify the operation. Check the disk before continuing."),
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
