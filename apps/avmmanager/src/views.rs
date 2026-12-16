use crate::{
    app,
    io::Task,
    model::{Machine, Source},
};
use anyos_std::{i18n::t, String, Vec};
use core::cell::Cell;
use libanyui_client::{self as ui, theme::colors};

pub const W: u32 = 846;
pub const H: u32 = 528;
pub const L: i32 = 286;
pub const R: i32 = 818;

pub fn attach(p: &ui::Container, c: &ui::Control, x: i32, y: i32, w: u32, h: u32) {
    c.set_position(x, y);
    c.set_size(w, h);
    p.add(c);
}

// Shared builders also cover the download page. Record custom colors only
// during construction, then move them to the window callback. The default
// window, title, card and divider colors follow the theme automatically.
enum Paint {
    Muted(ui::Label),
    DangerText(ui::Control),
    Action(ui::Button),
    DangerAction(ui::Button),
    Disk(ui::ImageView),
}

impl Paint {
    fn apply(&self) {
        let tc = colors();
        match self {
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
    attach(p, &b, x, y, w, 33);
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
    c.set_font_size(14);
    attach(p, &c, x, y, w, 33);
    c
}

pub fn value(f: ui::TextField) -> String {
    let mut bytes = [0; 257];
    let len = f.get_text(&mut bytes) as usize;
    String::from(core::str::from_utf8(&bytes[..len]).unwrap_or("").trim())
}

fn choose(p: &ui::Container, y: i32, f: ui::TextField) -> ui::Button {
    btn(p, R - 110, y, 110, t("Browse…"), false, move || {
        if let Some(path) = ui::FileDialog::open_file() {
            if path.len() <= 255 {
                f.set_text(&path);
            } else {
                app().error("This path is too long.");
            }
        }
    })
}

pub fn artwork(iv: &ui::ImageView, source: Source) {
    iv.load_from_bytes(match source {
        Source::Linux => include_bytes!("../art/linux.png"),
        Source::Windows => include_bytes!("../art/windows.png"),
        Source::Kernel => include_bytes!("../art/kernel.png"),
    });
}

pub fn image(p: &ui::Container, x: i32, y: i32) -> ui::ImageView {
    let iv = ui::ImageView::new(230, 108);
    attach(p, &iv, x, y, 230, 108);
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

pub struct Tile {
    pub card: ui::Card,
    art: ui::ImageView,
    drawn: Cell<Option<Source>>,
    title: ui::Label,
    description: ui::Label,
    state: ui::Label,
    configure: ui::Button,
    pub action: ui::Button,
}

impl Tile {
    pub fn new(parent: &ui::View, i: usize) -> Self {
        let c = ui::Card::new();
        c.set_style(ui::STYLE_RADIUS, 13);
        attach(parent, &c, 26 + 270 * i as i32, 119, 254, 286);
        let art = image(&c, 12, 12);
        let title = label(&c, 16, 130, 220, "", 17, colors().text);
        let description = label(&c, 16, 159, 222, "", 13, colors().text_secondary);
        let state = label(&c, 16, 186, 222, "", 12, colors().text_secondary);
        line(&c, 16, 219, 222);
        let configure = btn(&c, 14, 237, 112, t("Settings"), false, move || {
            app().edit(i)
        });
        let action = btn(&c, 134, 237, 106, t("Start"), true, move || app().select(i));
        Self {
            card: c,
            art,
            drawn: Cell::new(None),
            title,
            description,
            state,
            configure,
            action,
        }
    }
    pub fn draw(&self, source: Source, vm: Option<&Machine>, status: &str) {
        self.card.set_visible(true);
        if self.drawn.replace(Some(source)) != Some(source) {
            artwork(&self.art, source);
        }
        self.configure.set_visible(vm.is_some());
        if let Some(vm) = vm {
            title_text(self.title, &vm.name, 17);
            self.description.set_text(&anyos_std::format!(
                "{}  ·  {} CPU  ·  {} MiB",
                t(source.label()),
                vm.cpus,
                vm.ram
            ));
            self.state.set_text(status);
            self.action.set_position(134, 237);
            self.action.set_size(106, 33);
            self.action.set_text(t("Start"));
        } else {
            let (title, details, hint) = match source {
                Source::Linux => (
                    "Linux",
                    "Use an installation ISO",
                    "Ubuntu Desktop or your ISO",
                ),
                Source::Windows => (
                    "Windows",
                    "Use an installation ISO",
                    "Windows Server evaluation",
                ),
                Source::Kernel => (
                    "Linux kernel",
                    "Start directly from a kernel",
                    "Optional initial RAM disk",
                ),
            };
            self.title.set_text(t(title));
            self.title.set_tooltip("");
            self.description.set_text(t(details));
            self.state.set_text(t(hint));
            self.action.set_position(14, 237);
            self.action.set_size(226, 33);
            self.action.set_text(t("Choose"));
        }
    }
}

pub struct Library {
    pub root: ui::View,
    pub title: ui::Label,
    pub subtitle: ui::Label,
    pub tiles: [Tile; 3],
    pub add: ui::Button,
    pub back: ui::Button,
    pub prev: ui::Button,
    pub next: ui::Button,
    pub page: ui::Label,
    pub backend: ui::Label,
    pub test: ui::Button,
}

impl Library {
    pub fn new(win: &ui::Window) -> Self {
        let p = panel(win);
        let logo = ui::ImageView::new(50, 50);
        logo.load_ico("/Applications/AVM.app/Icon.ico", 50);
        attach(&p, &logo, 26, 28, 50, 50);
        let title = label(&p, 89, 20, 545, "", 23, colors().text);
        let subtitle = label(&p, 90, 54, 560, "", 13, colors().text_secondary);
        let add = btn(&p, 646, 34, 172, t("New machine"), true, || {
            app().library(true)
        });
        let back = btn(&p, 703, 34, 115, t("Cancel"), false, || {
            app().library(false)
        });
        let tiles = core::array::from_fn(|i| Tile::new(&p, i));
        line(&p, 28, 446, 790);
        let backend = label(
            &p,
            28,
            465,
            252,
            t("Checking hardware…"),
            13,
            colors().text_secondary,
        );
        let test = btn(&p, 666, 460, 152, t("Test hardware"), false, || {
            app().launch(Task::Test, None)
        });
        let prev = btn(&p, 332, 460, 48, "‹", false, || app().page(false));
        let next = btn(&p, 466, 460, 48, "›", false, || app().page(true));
        let page = label(&p, 381, 465, 84, "", 13, colors().text);
        page.set_text_align(1);
        Self {
            root: p,
            title,
            subtitle,
            tiles,
            add,
            back,
            backend,
            test,
            next,
            prev,
            page,
        }
    }
}

pub struct SourcePage {
    pub root: ui::View,
    pub title: ui::Label,
    pub art: ui::ImageView,
    pub platform: ui::Label,
    pub note: ui::Label,
    pub name: ui::TextField,
    pub media_label: ui::Label,
    pub medium: ui::TextField,
    pub initrd_label: ui::Label,
    pub initrd: ui::TextField,
    pub initrd_button: ui::Button,
    pub append_label: ui::Label,
    pub append: ui::TextField,
    pub download: ui::Button,
    pub eject: ui::Button,
    pub hint: ui::Label,
    pub remove: ui::Button,
}

fn form(p: &ui::View, title: &str, step: &str) -> (ui::Label, ui::ImageView, ui::Label, ui::Label) {
    let heading = label(p, 28, 20, 600, title, 23, colors().text);
    let st = label(p, 600, 26, 216, step, 13, colors().text_secondary);
    st.set_text_align(2);
    line(p, 28, 77, 790);
    let art = image(p, 28, 111);
    let platform = label(p, 30, 232, 230, "", 18, colors().text);
    let note = label(p, 30, 263, 228, "", 13, colors().text_secondary);
    line(p, 28, 443, 790);
    (heading, art, platform, note)
}

impl SourcePage {
    pub fn new(win: &ui::Window) -> Self {
        let p = panel(win);
        let (title, art, platform, note) = form(&p, "", t("1 of 2  ·  Boot media"));
        label(&p, L, 99, 500, t("Name"), 14, colors().text);
        let name = field(&p, L, 130, 532, "", 64);
        let media_label = label(&p, L, 176, 520, "", 14, colors().text);
        let medium = field(&p, L, 206, 411, "", 255);
        choose(&p, 206, medium);
        let download = btn(&p, L, 266, 265, "", false, || app().download_page());
        let eject = btn(&p, L + 276, 266, 150, t("Eject ISO"), false, move || {
            medium.set_text("")
        });
        let hint = label(
            &p,
            L,
            316,
            532,
            t("To start from an existing disk, leave the ISO field empty."),
            13,
            colors().text_secondary,
        );
        let initrd_label = label(
            &p,
            L,
            252,
            500,
            t("Initial RAM disk (optional)"),
            14,
            colors().text,
        );
        let initrd = field(&p, L, 282, 411, "initrd", 255);
        let initrd_button = choose(&p, 282, initrd);
        let append_label = label(
            &p,
            L,
            328,
            520,
            t("Additional kernel arguments"),
            14,
            colors().text,
        );
        let append = field(&p, L, 358, 532, "", 192);
        let remove = btn(&p, 28, 464, 163, t("Remove…"), false, || {
            app().confirm_remove()
        });
        paint(Paint::DangerText(*remove));
        btn(&p, 564, 464, 112, t("Cancel"), false, || {
            app().library(false)
        });
        btn(&p, 686, 464, 132, t("Continue"), true, || app().hardware());
        Self {
            root: p,
            title,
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
    pub disks: [ui::TextField; 2],
    pub order: ui::SegmentedControl,
    pub order_label: ui::Label,
    pub direct: ui::Label,
    pub save: ui::Button,
}

impl Hardware {
    pub fn new(win: &ui::Window) -> Self {
        let p = panel(win);
        let (_, art, platform, note) = form(&p, t("Hardware"), t("2 of 2  ·  Resources"));
        label(&p, L, 93, 260, t("Memory (MiB)"), 14, colors().text);
        let ram = ui::SegmentedControl::new(&crate::model::ram_choices());
        attach(&p, &ram, L, 122, 396, 32);
        label(&p, 698, 93, 120, t("Processors"), 14, colors().text);
        let cpus = field(&p, 698, 122, 120, "1–16", 2);
        let disks = core::array::from_fn(|i| {
            let y = 167 + i as i32 * 77;
            label(
                &p,
                L,
                y,
                510,
                t(if i == 0 {
                    "System disk"
                } else {
                    "Additional disk (optional)"
                }),
                14,
                colors().text,
            );
            let f = field(&p, L, y + 28, 319, t("No disk attached"), 255);
            choose(&p, y + 28, f);
            btn(&p, 616, y + 28, 80, t("New…"), false, move || {
                app().disk(i)
            });
            f
        });
        let order_label = label(&p, L, 326, 500, t("Start first from"), 14, colors().text);
        let order = ui::SegmentedControl::new(t("ISO image|System disk"));
        attach(&p, &order, L, 355, 340, 32);
        let direct = label(
            &p,
            L,
            351,
            525,
            t("Direct boot from the Linux kernel"),
            14,
            colors().text_secondary,
        );
        btn(&p, 28, 464, 110, t("Back"), false, || app().source_page());
        btn(&p, 564, 464, 112, t("Cancel"), false, || {
            app().library(false)
        });
        let save = btn(&p, 686, 464, 132, t("Save"), true, || app().save());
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
        label(&p, 28, 22, 650, t("New virtual disk"), 23, colors().text);
        line(&p, 28, 77, 790);
        let icon = ui::ImageView::new(70, 70);
        paint(Paint::Disk(icon));
        attach(&p, &icon, 96, 164, 70, 70);
        label(&p, L, 96, 520, t("Disk name"), 14, colors().text);
        let name = field(&p, L, 126, 532, "", 64);
        label(&p, L, 175, 520, t("Save in"), 14, colors().text);
        let folder = field(&p, L, 205, 410, "", 200);
        btn(&p, R - 110, 205, 110, t("Browse…"), false, move || {
            if let Some(path) = ui::FileDialog::open_folder() {
                if path.len() <= 200 {
                    folder.set_text(&path);
                } else {
                    app().error("This path is too long.");
                }
            }
        });
        label(&p, L, 255, 520, t("Capacity (GiB)"), 14, colors().text);
        let size = ui::SegmentedControl::new("4|8|16|32|64|128");
        attach(&p, &size, L, 285, 532, 33);
        label(
            &p,
            L,
            339,
            532,
            t("The file grows as the guest writes data."),
            13,
            colors().text_secondary,
        );
        label(
            &p,
            L,
            367,
            532,
            t("Canceling setup later will keep this disk."),
            13,
            colors().text_secondary,
        );
        line(&p, 28, 443, 790);
        btn(&p, 543, 464, 110, t("Cancel"), false, || app().hardware());
        btn(&p, 664, 464, 154, t("Create disk"), true, || {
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

pub struct Console {
    pub root: ui::View,
    pub title: ui::Label,
    pub status: ui::Label,
    backdrop: ui::View,
    pub screen: ui::Canvas,
    pub switch: ui::SegmentedControl,
    pub cad: ui::Button,
    pub viewing: bool,
    pub prefer_screen: bool,
    pub output: ui::TextArea,
    pub input: ui::TextField,
    pub send: ui::Button,
    pub action: ui::Button,
}

impl Console {
    pub fn new(win: &ui::Window) -> Self {
        let p = panel(win);
        let title = label(&p, 28, 16, 270, "", 20, colors().text);
        let switch = ui::SegmentedControl::new(t("Screen|Serial"));
        attach(&p, &switch, 300, 15, 194, 33);
        switch.on_active_changed(|ev| app().console_tab(ev.index == 0));
        let cad = btn(&p, 505, 15, 156, t("Ctrl + Alt + Del"), false, || {
            app().secure_attention()
        });
        use crate::viewport::{HEIGHT, WIDTH};
        let backdrop = ui::View::new();
        backdrop.set_color(0xff000000);
        attach(&p, &backdrop, 12, 65, WIDTH, HEIGHT);
        let screen = ui::Canvas::new(WIDTH, HEIGHT);
        attach(&backdrop, &screen, 0, 0, WIDTH, HEIGHT);
        crate::input::register(win, screen);
        let status = label(&p, 28, 50, 770, "", 13, colors().text_secondary);
        let output = ui::TextArea::new();
        output.set_read_only(true);
        output.set_font(2);
        output.set_font_size(13);
        attach(&p, &output, 28, 90, 790, 339);
        let input = field(&p, 28, 462, 515, t("Type a command"), 232);
        input.on_submit(|_| app().send());
        let send = btn(&p, 554, 462, 110, t("Send"), false, || app().send());
        let action = btn(&p, 677, 462, 141, t("Stop"), false, || app().end(false));
        Self {
            root: p,
            title,
            status,
            output,
            input,
            send,
            action,
            backdrop,
            screen,
            switch,
            cad,
            viewing: false,
            prefer_screen: false,
        }
    }
    pub fn view(&mut self, display: bool, running: bool) {
        self.viewing = display;
        self.output.set_visible(!display);
        self.status.set_visible(!display);
        self.input.set_visible(!display && running);
        self.send.set_visible(!display && running);
        self.backdrop.set_visible(display);
        self.cad.set_visible(display && running);
        self.switch.set_state(if display { 0 } else { 1 });
        self.action
            .set_position(677, if display { 15 } else { 462 });
        if display {
            self.screen.focus();
        }
    }
}

pub fn removal(win: &ui::Window) -> (ui::View, ui::Label) {
    let p = panel(win);
    let title = label(&p, 62, 132, 725, "", 23, colors().text);
    label(
        &p,
        62,
        199,
        725,
        t("Remove this machine from your library?"),
        16,
        colors().text,
    );
    label(
        &p,
        62,
        237,
        722,
        t("All disk images and installation files will be kept."),
        14,
        colors().text_secondary,
    );
    btn(&p, 493, 310, 126, t("Cancel"), false, || {
        app().source_page()
    });
    let confirm = btn(&p, 631, 310, 134, t("Remove"), false, || app().remove());
    paint(Paint::DangerAction(confirm));
    (p, title)
}
