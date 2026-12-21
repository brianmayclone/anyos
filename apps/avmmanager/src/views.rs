use crate::{
    app,
    io::Task,
    model::{Machine, Source},
};
use anyos_std::{i18n::t, String, Vec};
use core::cell::Cell;
use libanyui_client::{self as ui, theme::colors};

pub const W: u32 = 696;
pub const H: u32 = 398;
pub const L: i32 = 201;
pub const R: i32 = 676;

// Window::get_position initially reports the content origin in physical
// pixels. User drags update it to the frame origin, but move_to itself does
// not generate a drag event. Keep our logical frame position between moves.
#[derive(Clone, Copy)]
pub struct Geometry {
    observed: (i32, i32),
    origin: (i32, i32),
    compact_origin: Option<(i32, i32)>,
}

impl Geometry {
    fn logical((x, y): (i32, i32)) -> (i32, i32) {
        let scale = ui::theme::get_scale_factor().clamp(100, 300) as i32;
        (x * 100 / scale, y * 100 / scale)
    }
    pub fn new(win: ui::Window) -> Self {
        let observed = win.get_position();
        let (x, y) = Self::logical(observed);
        Self {
            observed,
            origin: (x, y - 28),
            compact_origin: None,
        }
    }
    pub fn area(&mut self, win: ui::Window) -> (i32, i32, u32, u32) {
        let (old_w, _) = win.get_size();
        let observed = win.get_position();
        if observed != self.observed {
            self.origin = Self::logical(observed);
            self.observed = observed;
        }
        // Locate the current output using the same physical title midpoint
        // as the compositor, even after a "move to monitor" command.
        let scale = ui::theme::get_scale_factor().clamp(100, 300) as i32;
        let cx = (self.origin.0 + old_w as i32 / 2) * scale / 100;
        let cy = (self.origin.1 + 14) * scale / 100;
        match ui::Screen::at(cx, cy) {
            Some(m) if !m.primary => {
                let (x, y) = Self::logical((m.virtual_x, m.virtual_y));
                let (w, h) = Self::logical((m.width as i32, m.height as i32));
                (x, y, w as u32, h as u32)
            }
            _ => {
                let (x, y, w, h) = ui::work_area();
                (x as i32, y as i32, w, h)
            }
        }
    }
    pub fn resize(&mut self, win: ui::Window, w: u32, h: u32) {
        let (old_w, old_h) = win.get_size();
        if (old_w, old_h) == (w, h) {
            return;
        }
        let (left, top, sw, sh) = self.area(win);
        let x = self.origin.0 + (old_w as i32 - w as i32) / 2;
        let y = self.origin.1 + (old_h as i32 - h as i32) / 2;
        // Expansion can hit a work-area edge. Preserve the actual window
        // origin across the round trip, clamped to the current monitor.
        let (x, y) = if (old_w, old_h) == (CONSOLE_W, CONSOLE_H) && (w > CONSOLE_W || h > CONSOLE_H)
        {
            self.compact_origin = Some(self.origin);
            (x, y)
        } else if (w, h) == (CONSOLE_W, CONSOLE_H) {
            self.compact_origin.take().unwrap_or((x, y))
        } else {
            (x, y)
        };
        self.origin = (
            x.clamp(left, left + sw.saturating_sub(w) as i32),
            y.clamp(top, top + sh.saturating_sub(h + 28) as i32),
        );
        win.resize(w, h);
        win.move_to(self.origin.0, self.origin.1);
    }
}

pub fn attach(p: &ui::Container, c: &ui::Control, x: i32, y: i32, w: u32, h: u32) {
    c.set_position(x, y);
    c.set_size(w, h);
    p.add(c);
}

// Shared builders also cover the download page. Record custom colors only
// during construction, then move them to the window callback. The default
// window, title and divider colors follow the theme automatically.
enum Paint {
    Muted(ui::Label),
    Plain(ui::PlainButton),
    Symbol(ui::PlainButton, &'static str, u32),
    DangerText(ui::Control),
    Action(ui::Button),
    DangerAction(ui::Button),
    Disk(ui::ImageView),
}

impl Paint {
    fn apply(&self) {
        let tc = colors();
        match self {
            Paint::Plain(btn) => {
                let ink = tc.text & 0x00ffffff;
                btn.set_style(ui::STYLE_HOVER_BG, 0x14000000 | ink);
                btn.set_style(ui::STYLE_ACTIVE_BG, 0x26000000 | ink);
            }
            Paint::Symbol(btn, name, size) => {
                let scale = ui::theme::get_scale_factor().clamp(100, 300);
                let px = (size * scale + 50) / 100;
                btn.set_system_icon(name, ui::IconType::Outline, tc.text, px);
            }
            Paint::Muted(label) => label.set_text_color(tc.text_secondary),
            Paint::DangerText(ctrl) => ctrl.set_text_color(tc.destructive),
            Paint::Action(btn) => btn.set_color(tc.accent),
            Paint::DangerAction(btn) => btn.set_color(tc.destructive),
            Paint::Disk(icon) => {
                let size = 140;
                if let Some(pic) =
                    ui::Icon::system("database", ui::IconType::Outline, tc.accent, size)
                {
                    icon.set_pixels(&pic.pixels, pic.width, pic.height);
                }
            }
        }
    }
}

// The application creates its entire control tree synchronously before
// entering the event loop. No controls are added or removed afterwards.
static mut PAINT: Vec<Paint> = Vec::new();
fn paint(binding: Paint) {
    binding.apply();
    unsafe {
        (*core::ptr::addr_of_mut!(PAINT)).push(binding);
    }
}
pub fn bind_theme(win: &ui::Window) {
    let controls = unsafe { core::mem::take(&mut *core::ptr::addr_of_mut!(PAINT)) };
    win.on_theme_changed(move |_| {
        for binding in &controls {
            binding.apply();
        }
    });
}

pub fn panel(win: &ui::Window) -> ui::View {
    let p = ui::View::new();
    attach(win, &p, 0, 0, W, H);
    p
}

pub fn label(
    p: &ui::Container,
    x: i32,
    y: i32,
    w: u32,
    text: &str,
    size: u32,
    color: u32,
) -> ui::Label {
    let c = ui::Label::new(text);
    c.set_font_size(size);
    c.set_color(0);
    if color == colors().text_secondary {
        paint(Paint::Muted(c));
    } else if color == colors().destructive {
        paint(Paint::DangerText(*c));
    }
    if size >= 16 {
        c.set_font(1);
    }
    attach(p, &c, x, y, w, size + 12);
    c
}

pub fn line(p: &ui::Container, x: i32, y: i32, w: u32) {
    let c = ui::Divider::new();
    attach(p, &c, x, y, w, 1);
}

pub fn plain(
    p: &ui::Container,
    x: i32,
    y: i32,
    w: u32,
    text: &str,
    f: impl Fn() + 'static,
) -> ui::PlainButton {
    let b = ui::PlainButton::new(text);
    b.set_font_size(13);
    paint(Paint::Plain(b));
    attach(p, &b, x, y, w, 30);
    b.on_click(move |_| f());
    b
}

fn tool(
    p: &ui::Container,
    x: i32,
    y: i32,
    icon: &'static str,
    tip: &str,
    f: impl Fn() + 'static,
) -> ui::PlainButton {
    let b = plain(p, x, y, 38, "", f);
    b.set_size(38, 34);
    b.set_tooltip(tip);
    paint(Paint::Symbol(b, icon, 20));
    b
}

pub fn btn(
    p: &ui::Container,
    x: i32,
    y: i32,
    w: u32,
    text: &str,
    primary: bool,
    f: impl Fn() + 'static,
) -> ui::Button {
    let b = ui::Button::new(text);
    b.set_font_size(13);
    if primary {
        paint(Paint::Action(b));
        b.set_text_color(0xffffffff);
    }
    attach(p, &b, x, y, w, 30);
    b.on_click(move |_| f());
    b
}

pub fn field(
    p: &ui::Container,
    x: i32,
    y: i32,
    w: u32,
    placeholder: &str,
    max: u32,
) -> ui::TextField {
    let c = ui::TextField::new();
    c.set_placeholder(placeholder);
    c.set_max_length(max);
    c.set_font_size(13);
    attach(p, &c, x, y, w, 30);
    c
}

pub fn value(f: ui::TextField) -> String {
    let mut bytes = [0; 257];
    let len = f.get_text(&mut bytes) as usize;
    String::from(core::str::from_utf8(&bytes[..len]).unwrap_or("").trim())
}

fn choose(p: &ui::Container, y: i32, select: impl Fn(&str) + 'static) -> ui::PlainButton {
    plain(p, R - 94, y, 94, t("Browse…"), move || {
        if let Some(path) = ui::FileDialog::open_file() {
            if path.len() <= 255 {
                select(&path);
            } else {
                app().error("This path is too long.");
            }
        }
    })
}

pub fn artwork(iv: &ui::ImageView, source: Source) {
    let Some(src) = ui::Icon::from_bytes(match source {
        Source::Linux => include_bytes!("../art/linux.png"),
        Source::CustomIso => include_bytes!("../art/iso.png"),
        Source::Windows => include_bytes!("../art/windows.png"),
        Source::Kernel => include_bytes!("../art/kernel.png"),
    }) else {
        return;
    };
    // Downsample each preview once. The general ImageView stretch path
    // uses nearest-neighbour sampling, which loses fine edges on small rows.
    let scale = ui::theme::get_scale_factor().clamp(100, 300);
    let (w, h) = iv.get_size();
    let (w, h) = ((w * scale + 50) / 100, (h * scale + 50) / 100);
    let mut pixels = anyos_std::vec![0; (w*h) as usize];
    if libimage_client::scale_image(
        &src.pixels,
        src.width,
        src.height,
        &mut pixels,
        w,
        h,
        libimage_client::MODE_SCALE,
    ) {
        iv.set_pixels(&pixels, w, h);
    } else {
        iv.set_pixels(&src.pixels, src.width, src.height);
    }
}

pub fn image(p: &ui::Container, x: i32, y: i32) -> ui::ImageView {
    let iv = ui::ImageView::new(161, 76);
    attach(p, &iv, x, y, 161, 76);
    iv
}

/// Machine names can contain wide Unicode glyphs. Shorten against the
/// actual shaped text width, preserving the original in the tooltip.
pub fn title_text(label: ui::Label, text: &str, size: u32) {
    let scale = ui::theme::get_scale_factor().clamp(100, 300);
    let width = label.get_size().0.saturating_sub(4) * scale / 100;
    let font = ((size * scale + 50) / 100) as u16;
    let fits = |s: &str| ui::measure_text(s, 1, font).0 <= width;
    label.set_tooltip(text);
    if fits(text) {
        label.set_text(text);
        return;
    }
    let mut prefix = String::from(text);
    while prefix.pop().is_some() {
        prefix.push('…');
        if fits(&prefix) {
            break;
        }
        prefix.pop();
    }
    label.set_text(&prefix);
}

const ROW_H: u32 = 90;
pub const LIST_W: u32 = 554;

pub fn list_height(count: usize) -> u32 {
    // All pages have the same size, including a partial last page.
    let rows = if count == 0 {
        crate::CHOICES.len()
    } else {
        count.min(crate::PAGE_SIZE)
    };
    ROW_H * rows as u32
}

struct Row {
    root: ui::View,
    art: ui::ImageView,
    drawn: Cell<Option<Source>>,
    title: ui::Label,
    description: ui::Label,
    open: ui::PlainButton,
    settings: ui::PlainButton,
    start: ui::PlainButton,
    choose: ui::PlainButton,
}

impl Row {
    fn new(parent: &ui::View, i: usize) -> Self {
        let c = ui::View::new();
        attach(parent, &c, 0, (ROW_H * i as u32) as i32, LIST_W, ROW_H);
        if i > 0 {
            line(&c, 20, 0, LIST_W - 40);
        }
        let art = ui::ImageView::new(132, 62);
        attach(&c, &art, 20, 14, 132, 62);
        let title = label(&c, 170, 23, 270, "", 16, colors().text);
        let description = label(&c, 170, 48, 271, "", 13, colors().text_secondary);
        // Keep the entire preview and name a single keyboard and mouse target.
        let open = plain(&c, 10, 5, 430, "", move || app().select(i));
        open.set_size(430, ROW_H - 10);
        let settings = tool(&c, 448, 28, "settings", t("Settings"), move || {
            app().edit(i)
        });
        let start = tool(&c, 496, 28, "player-play", t("Start"), move || {
            app().select(i)
        });
        let choose = tool(&c, 496, 28, "chevron-right", t("Choose"), move || {
            app().select(i)
        });
        Self {
            root: c,
            art,
            drawn: Cell::new(None),
            title,
            description,
            open,
            settings,
            start,
            choose,
        }
    }

    fn draw(&self, source: Source, vm: Option<&Machine>, enabled: bool) {
        self.root.set_visible(true);
        if self.drawn.replace(Some(source)) != Some(source) {
            artwork(&self.art, source);
        }
        self.settings.set_visible(vm.is_some());
        self.start.set_visible(vm.is_some());
        self.choose.set_visible(vm.is_none());
        self.open
            .set_size(if vm.is_some() { 430 } else { 480 }, ROW_H - 10);
        self.start.set_enabled(enabled);
        self.open.set_enabled(enabled);
        self.choose.set_enabled(enabled);
        if let Some(vm) = vm {
            title_text(self.title, &vm.name, 16);
            self.open
                .set_tooltip(&anyos_std::format!("{} · {}", t("Start"), vm.name));
            let (memory, unit) = if vm.ram % 1024 == 0 {
                (vm.ram / 1024, "GiB")
            } else {
                (vm.ram, "MiB")
            };
            self.description.set_text(&anyos_std::format!(
                "{}   ·   {} {}   ·   {} {}",
                t("Stopped"),
                vm.cpus,
                t(if vm.cpus == 1 { "CPU" } else { "CPUs" }),
                memory,
                unit
            ));
        } else {
            let (title, hint) = match source {
                Source::Linux => ("Ubuntu Desktop", "Download Ubuntu Desktop…"),
                Source::CustomIso => ("Custom ISO", "Install from a local ISO"),
                Source::Windows => ("Windows", "Windows Server evaluation"),
                Source::Kernel => ("Linux kernel", "Start directly from a kernel"),
            };
            self.title.set_text(t(title));
            self.title.set_tooltip("");
            self.open.set_tooltip("");
            self.description.set_text(t(hint));
        }
    }
}

pub struct Library {
    pub root: ui::View,
    rows: [Row; crate::CHOICES.len()],
}

impl Library {
    pub fn new(win: &ui::Window) -> Self {
        let root = panel(win);
        let rows = core::array::from_fn(|i| Row::new(&root, i));
        Self { root, rows }
    }

    pub fn update(
        &self,
        vms: &[Machine],
        choosing: bool,
        offset: usize,
        available: bool,
        ready: bool,
    ) {
        for (i, row) in self.rows.iter().enumerate() {
            if choosing {
                row.draw(crate::CHOICES[i], None, available);
            } else if let Some(vm) = vms.get(offset + i).filter(|_| i < crate::PAGE_SIZE) {
                row.draw(vm.source, Some(vm), ready);
            } else {
                row.root.set_visible(false);
            }
        }
    }
}

pub struct SourcePage {
    pub root: ui::View,
    pub art: ui::ImageView,
    pub platform: ui::Label,
    pub note: ui::Label,
    pub name: ui::TextField,
    pub media_label: ui::Label,
    pub medium: ui::TextField,
    pub initrd_label: ui::Label,
    pub initrd: ui::TextField,
    pub initrd_button: ui::PlainButton,
    pub append_label: ui::Label,
    pub append: ui::TextField,
    pub download: ui::PlainButton,
    pub eject: ui::PlainButton,
    pub hint: ui::Label,
    pub remove: ui::PlainButton,
}

fn form(p: &ui::View) -> (ui::ImageView, ui::Label, ui::Label) {
    let art = image(p, 20, 30);
    let platform = label(p, 20, 113, 165, "", 16, colors().text);
    let note = label(p, 20, 140, 165, "", 12, colors().text_secondary);

    (art, platform, note)
}

impl SourcePage {
    pub fn new(win: &ui::Window) -> Self {
        let p = panel(win);
        let (art, platform, note) = form(&p);
        line(&p, 0, 341, W);
        label(&p, L, 16, 475, t("Name"), 13, colors().text);
        let name = field(&p, L, 43, 475, "", 64);
        let media_label = label(&p, L, 86, 475, "", 13, colors().text);
        let medium = field(&p, L, 113, 375, "", 255);
        choose(&p, 113, |path| app().set_medium(path));
        let download = plain(&p, L, 161, 250, "", || app().download_page());
        paint(Paint::Symbol(download, "download", 17));
        let eject = plain(&p, L + 323, 161, 152, t("Eject ISO"), || {
            app().set_medium("")
        });
        medium.on_text_changed(move |_| {
            eject.set_visible(!value(medium).is_empty() && app().kind != Source::Kernel)
        });
        let hint = label(
            &p,
            L,
            202,
            475,
            t("To start from an existing disk, leave the ISO field empty."),
            13,
            colors().text_secondary,
        );
        let initrd_label = label(
            &p,
            L,
            156,
            475,
            t("Initial RAM disk (optional)"),
            13,
            colors().text,
        );
        let initrd = field(&p, L, 183, 375, "initrd", 255);
        let initrd_button = choose(&p, 183, move |path| initrd.set_text(path));
        let append_label = label(
            &p,
            L,
            226,
            475,
            t("Additional kernel arguments"),
            13,
            colors().text,
        );
        let append = field(&p, L, 253, 475, "", 192);
        let remove = plain(&p, 10, 354, 122, t("Remove…"), || app().confirm_remove());
        paint(Paint::DangerText(*remove));
        plain(&p, 444, 354, 106, t("Cancel"), || app().library(false));
        btn(&p, 562, 354, 114, t("Continue"), true, || app().hardware());
        Self {
            root: p,
            art,
            platform,
            note,
            name,
            media_label,
            medium,
            initrd_label,
            initrd,
            initrd_button,
            append_label,
            append,
            download,
            eject,
            hint,
            remove,
        }
    }
}

pub struct Hardware {
    pub root: ui::View,
    pub art: ui::ImageView,
    pub platform: ui::Label,
    pub note: ui::Label,
    pub ram: ui::SegmentedControl,
    pub cpus: ui::TextField,
    pub disks: [ui::TextField; 3],
    pub order: ui::SegmentedControl,
    pub nics: [ui::SegmentedControl; 2],
    pub nic_labels: [ui::Label; 2],
    pub order_label: ui::Label,
    pub direct: ui::Label,
    pub save: ui::Button,
}

impl Hardware {
    pub fn new(win: &ui::Window) -> Self {
        let p = panel(win);
        let (art, platform, note) = form(&p);
        label(&p, L, 16, 260, t("Memory (MiB)"), 13, colors().text);
        let ram = ui::SegmentedControl::new(&crate::model::ram_choices());
        attach(&p, &ram, L, 43, 364, 30);
        label(&p, 576, 16, 100, t("Processors"), 13, colors().text);
        let cpus = field(&p, 576, 43, 100, "1–16", 2);
        let disks = core::array::from_fn(|i| {
            let y = 86 + i as i32 * 70;
            label(
                &p,
                L,
                y,
                475,
                t(match i {
                    0 => "System disk",
                    1 => "Data disk 1",
                    _ => "Data disk 2",
                }),
                13,
                colors().text,
            );
            let f = field(&p, L, y + 27, 264, t("No disk attached"), 255);
            tool(
                &p,
                467,
                y + 25,
                "x",
                t("Detach disk without deleting the file"),
                move || f.set_text(""),
            );
            choose(&p, y + 27, move |path| f.set_text(path));
            plain(&p, 508, y + 27, 68, t("New…"), move || app().disk(i));
            f
        });
        let nic_labels = core::array::from_fn(|i| {
            label(
                &p,
                L + i as i32 * 243,
                357,
                232,
                t(if i == 0 {
                    "Network adapter 1"
                } else {
                    "Network adapter 2"
                }),
                13,
                colors().text,
            )
        });
        let nics = core::array::from_fn(|i| {
            let modes = ui::SegmentedControl::new(t("Off|NAT|LAN 1|LAN 2"));
            attach(&p, &modes, L + i as i32 * 243, 382, 232, 30);
            modes
        });
        let order_label = label(&p, L, 296, 475, t("Start first from"), 13, colors().text);
        let order = ui::SegmentedControl::new(t("ISO image|System disk"));
        attach(&p, &order, L, 323, 340, 30);
        let direct = label(
            &p,
            L,
            318,
            475,
            t("Direct boot from the Linux kernel"),
            13,
            colors().text_secondary,
        );
        line(&p, 0, 447, W);
        plain(&p, 10, 460, 98, t("Back"), || app().source_page());
        plain(&p, 444, 460, 106, t("Cancel"), || app().library(false));
        let save = btn(&p, 562, 460, 114, t("Save"), true, || app().save());
        Self {
            root: p,
            art,
            platform,
            note,
            ram,
            cpus,
            disks,
            order,
            order_label,
            nics,
            nic_labels,
            direct,
            save,
        }
    }
}

pub struct Disk {
    pub root: ui::View,
    pub name: ui::TextField,
    pub folder: ui::TextField,
    pub size: ui::SegmentedControl,
}

impl Disk {
    pub fn new(win: &ui::Window) -> Self {
        let p = panel(win);
        let icon = ui::ImageView::new(70, 70);
        paint(Paint::Disk(icon));
        attach(&p, &icon, 65, 39, 70, 70);
        label(&p, L, 16, 475, t("Disk name"), 13, colors().text);
        let name = field(&p, L, 43, 475, "", 64);
        label(&p, L, 86, 475, t("Save in"), 13, colors().text);
        let folder = field(&p, L, 113, 375, "", 200);
        plain(&p, R - 94, 113, 94, t("Browse…"), move || {
            if let Some(path) = ui::FileDialog::open_folder() {
                if path.len() <= 200 {
                    folder.set_text(&path);
                } else {
                    app().error("This path is too long.");
                }
            }
        });
        label(&p, L, 156, 475, t("Capacity (GiB)"), 13, colors().text);
        let size = ui::SegmentedControl::new("4|8|16|32|64|128");
        attach(&p, &size, L, 183, 475, 30);
        label(
            &p,
            L,
            227,
            475,
            t("The file grows as the guest writes data."),
            13,
            colors().text_secondary,
        );
        label(
            &p,
            L,
            252,
            475,
            t("Canceling setup later will keep this disk."),
            13,
            colors().text_secondary,
        );
        line(&p, 0, 341, W);
        plain(&p, 422, 354, 106, t("Cancel"), || app().hardware());
        btn(&p, 536, 354, 140, t("Create disk"), true, || {
            app().new_disk()
        });
        Self {
            root: p,
            name,
            folder,
            size,
        }
    }
}

pub const CONSOLE_W: u32 = crate::viewport::WIDTH;
pub const CONSOLE_H: u32 = crate::viewport::HEIGHT;
pub struct Console {
    pub area: (u32, u32),
    pub root: ui::View,
    pub status: ui::Label,
    pub backdrop: ui::View,
    pub import: crate::import::Import,
    pub screen: ui::Canvas,
    pub key_menu: ui::View,
    pub pad_anchor: ui::View,
    pub pad_menu: ui::ContextMenu,
    pub pad_choices: Vec<u32>,
    pub power_menu: ui::View,
    pub eject_menu: ui::View,
    pub ejectable: Option<usize>,
    pub close_after_stop: bool,
    pub viewing: bool,
    pub wheel_pending: bool,
    pub prefer_screen: bool,
    pub output: ui::TextArea,
    pub input: ui::TextField,
    send: ui::PlainButton,
}

impl Console {
    pub fn new(win: &ui::Window) -> Self {
        let p = panel(win);
        // A keyboard glyph opens an explicit choice. It must never
        // send a reset sequence merely because the user explored the bar.
        let key_menu = ui::View::new();
        attach(&p, &key_menu, CONSOLE_W as i32 - 200, 0, 1, 1);
        let mut keys = String::new();
        for &(name, _) in crate::shortcuts::SHORTCUTS {
            if !keys.is_empty() {
                keys.push('|');
            }
            keys.push_str(t(name));
        }
        let menu = ui::ContextMenu::new(&keys);
        menu.on_item_click(|e| app().guest_shortcut(e.index));
        key_menu.set_context_menu(&menu);
        let pad_anchor = ui::View::new();
        attach(&p, &pad_anchor, CONSOLE_W as i32 - 320, 0, 1, 1);
        let pad_menu = ui::ContextMenu::new("");
        pad_menu.on_item_click(|e| app().select_pad(e.index));
        pad_anchor.set_context_menu(&pad_menu);
        let power_menu = ui::View::new();
        attach(&p, &power_menu, CONSOLE_W as i32 - 222, 0, 1, 1);
        let menu = ui::ContextMenu::new(t("Turn off virtual machine"));
        menu.on_item_click(|_| {
            let state = app();
            if state
                .session
                .as_ref()
                .is_some_and(|s| s.task == Task::Guest)
            {
                state.end(state.console.close_after_stop);
            }
        });
        power_menu.set_context_menu(&menu);
        let eject_menu = ui::View::new();
        attach(&p, &eject_menu, CONSOLE_W as i32 - 330, 0, 1, 1);
        let menu = ui::ContextMenu::new(t("Eject ISO and start from disk"));
        menu.on_item_click(|_| app().eject_and_start());
        eject_menu.set_context_menu(&menu);
        use crate::viewport::{HEIGHT, WIDTH};
        let backdrop = ui::View::new();
        backdrop.set_color(0xff000000);
        attach(&p, &backdrop, 0, 0, WIDTH, HEIGHT);
        let screen = ui::Canvas::new(WIDTH, HEIGHT);
        attach(&backdrop, &screen, 0, 0, WIDTH, HEIGHT);
        crate::input::register(win, screen);
        let status = label(&p, 16, 10, 790, "", 13, colors().text_secondary);
        let output = ui::TextArea::new();
        output.set_read_only(true);
        output.set_font(2);
        output.set_font_size(13);
        attach(&p, &output, 14, 38, 794, 355);
        let input = field(&p, 14, 406, 686, t("Type a command"), 232);
        input.on_submit(|_| app().send());
        let send = plain(&p, 710, 406, 98, t("Send"), || app().send());
        Self {
            root: p,
            status,
            output,
            input,
            send,
            area: (WIDTH, HEIGHT),
            import: crate::import::Import::new(&p, screen),
            backdrop,
            screen,
            key_menu,
            pad_anchor,
            pad_menu,
            pad_choices: Vec::new(),
            power_menu,
            eject_menu,
            ejectable: None,
            close_after_stop: false,
            viewing: false,
            wheel_pending: false,
            prefer_screen: false,
        }
    }

    pub fn view(&mut self, display: bool, running: bool) {
        self.viewing = display;
        self.output.set_visible(!display);
        self.output.set_size(794, if running { 355 } else { 399 });
        self.status.set_visible(!display);
        self.input.set_visible(!display && running);
        self.send.set_visible(!display && running);
        self.backdrop.set_visible(display);
        if display {
            self.screen.focus();
        }
    }
}

pub const CONFIRM_W: u32 = 490;
pub const CONFIRM_H: u32 = 202;

pub fn removal(win: &ui::Window) -> (ui::View, ui::Label) {
    let p = panel(win);
    let title = label(&p, 22, 15, 446, "", 18, colors().text);
    label(
        &p,
        22,
        57,
        446,
        t("Remove this machine from your library?"),
        14,
        colors().text,
    );
    label(
        &p,
        22,
        84,
        446,
        t("All disk images and installation files will be kept."),
        13,
        colors().text_secondary,
    );
    plain(&p, 238, 153, 110, t("Cancel"), || app().source_page());
    let confirm = btn(&p, 358, 153, 110, t("Remove"), false, || app().remove());
    paint(Paint::DangerAction(confirm));
    (p, title)
}
