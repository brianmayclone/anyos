//! Building blocks that several pages of the control center share. Colours
//! from the palette follow a change of the theme without further work.
use crate::model::Machine;
use anyos_std::{format, i18n, String, Vec};
use libanyui_client::{self as ui, form, theme::colors, Widget};
use libavm::systems::{self, Family, System};

/// Room for captions in the lines of `libanyui_client::form`.
const CAPTION_W: i32 = 170;

pub fn attach(p: &ui::Container, c: &ui::Control, x: i32, y: i32, w: u32, h: u32) {
    c.set_position(x, y);
    c.set_size(w, h);
    p.add(c);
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
    c.set_text_color(color);
    if size >= 16 {
        c.set_font(1);
    }
    attach(p, &c, x, y, w, size + 12);
    c
}

/// A page of the window next to the list of machines. Hidden at first.
pub fn page(parent: &ui::Container) -> ui::View {
    let p = ui::View::new();
    p.set_dock(ui::DOCK_FILL);
    p.set_color(colors().window_bg);
    p.set_visible(false);
    parent.add(&p);
    p
}

/// Headline and explanation at the top of a page with a form.
pub fn heading(p: &ui::Container, title: &str, note: &str) -> (ui::Label, ui::Label) {
    let head = ui::View::new();
    head.set_dock(ui::DOCK_TOP);
    head.set_size(400, 74);
    head.set_color(colors().window_bg);
    let title = label(&head, 26, 16, 560, title, 20, colors().text);
    let note = label(&head, 26, 46, 600, note, 13, colors().text_secondary);
    p.add(&head);
    (title, note)
}

pub fn value(f: ui::TextField) -> String {
    let mut bytes = [0; 257];
    let len = (f.get_text(&mut bytes) as usize).min(256);
    String::from(core::str::from_utf8(&bytes[..len]).unwrap_or("").trim())
}

/// Memory as people know it from the shop: "512 MB", "1.5 GB", "2 GB".
pub fn memory_text(mib: u32) -> String {
    if mib < 1024 {
        format!("{} MB", mib)
    } else if mib % 1024 == 0 {
        format!("{} GB", mib / 1024)
    } else {
        format!("{} GB", i18n::decimal(mib as u64 * 10 / 1024))
    }
}

pub fn cpu_text(count: u32) -> String {
    format!("{}", count)
}

/// Bytes for files and downloads, whole numbers without a decimal place.
pub fn size_text(bytes: u64) -> String {
    let (unit, name) = if bytes < 1 << 30 {
        (1 << 20, "MB")
    } else {
        (1 << 30, "GB")
    };
    let tenths = bytes.saturating_mul(10) / unit;
    if tenths % 10 == 0 {
        format!("{} {}", tenths / 10, name)
    } else {
        format!("{} {}", i18n::decimal(tenths), name)
    }
}

/// A line with a value that cannot be changed here.
pub fn value_line(card: &ui::Card, title: &str, last: bool) -> (ui::View, ui::Label) {
    let row = form::line(card, title, last);
    let text = ui::Label::new("");
    text.set_dock(ui::DOCK_FILL);
    text.set_margin(CAPTION_W, 14, 0, 8);
    text.set_font_size(13);
    text.set_text_color(colors().text_secondary);
    row.add(&text);
    (row, text)
}

/// A list of numbers. A saved value that is not offered is added.
pub struct Choice {
    pub control: ui::DropDown,
    values: Vec<u32>,
}

impl Choice {
    pub fn new(card: &ui::Card, title: &str, last: bool) -> Self {
        let control = ui::DropDown::new("");
        control.set_dock(ui::DOCK_RIGHT);
        control.set_size(180, 28);
        control.set_margin(8, 8, 0, 8);
        form::line(card, title, last).add(&control);
        Self {
            control,
            values: Vec::new(),
        }
    }

    pub fn fill(&mut self, offered: &[u32], current: u32, name: impl Fn(u32) -> String) {
        self.values = offered.to_vec();
        if !offered.contains(&current) {
            let at = offered.iter().position(|v| *v > current).unwrap_or(offered.len());
            self.values.insert(at, current);
        }
        let mut items = String::new();
        for (i, value) in self.values.iter().enumerate() {
            if i > 0 {
                items.push('|');
            }
            items.push_str(&name(*value));
        }
        self.control.set_items(&items);
        let index = self.values.iter().position(|v| *v == current).unwrap_or(0);
        self.control.set_selected_index(index as u32);
    }

    pub fn get(&self) -> u32 {
        self.values
            .get(self.control.selected_index() as usize)
            .copied()
            .unwrap_or(0)
    }
}

/// A small button at the right end of a line. Add the outermost one first.
pub fn line_button(row: &ui::View, text: &str, width: u32, f: impl Fn() + 'static) -> ui::Button {
    let b = ui::Button::new(text);
    b.set_dock(ui::DOCK_RIGHT);
    b.set_size(width, 28);
    b.set_margin(8, 8, 0, 8);
    b.set_font_size(13);
    b.on_click(move |_| f());
    row.add(&b);
    b
}

/// A path with buttons behind it.
pub fn path_line(
    card: &ui::Card,
    title: &str,
    hint: &str,
    last: bool,
    buttons: impl FnOnce(&ui::View, ui::TextField),
) -> (ui::View, ui::TextField) {
    let row = form::line(card, title, last);
    let field = ui::TextField::new();
    field.set_max_length(255);
    buttons(&row, field);
    field.set_dock(ui::DOCK_FILL);
    field.set_margin(CAPTION_W, 8, 0, 8);
    field.set_font_size(13);
    field.set_placeholder(hint);
    row.add(&field);
    (row, field)
}

pub fn choose_file(field: ui::TextField, done: impl Fn() + 'static) -> impl Fn() + 'static {
    move || {
        if let Some(path) = ui::FileDialog::open_file() {
            if path.len() <= 255 {
                field.set_text(&path);
                done();
            } else {
                crate::app().error("This path is too long.");
            }
        }
    }
}

pub fn choose_folder(field: ui::TextField, done: impl Fn() + 'static) -> impl Fn() + 'static {
    move || {
        if let Some(path) = ui::FileDialog::open_folder() {
            if path.len() <= 200 {
                field.set_text(&path);
                done();
            } else {
                crate::app().error("This path is too long.");
            }
        }
    }
}

/// The entry in the list of systems, also for profiles that have none.
pub fn system_of(vm: &Machine) -> &'static System {
    use crate::model::Source;
    if !vm.system.is_empty() {
        return systems::by_id(&vm.system);
    }
    systems::by_id(match vm.source {
        Source::Kernel => "linux-kernel",
        Source::Linux => "ubuntu",
        Source::Windows => "windows-server-2022",
        Source::CustomIso => "other",
    })
}

fn physical(size: u32) -> u32 {
    ui::dpi::scale_size(size, ui::theme::get_scale_factor())
}

/// The tile of a system, or the older scene if the tiles are not installed.
pub fn system_picture(view: ui::ImageView, system: &System, size: u32) {
    let px = physical(size);
    let path = format!("/System/media/icons/guests/{}.ico", system.family.icon());
    if let Some(icon) = ui::Icon::load_scaled(&path, px) {
        return view.set_pixels(&icon.pixels, icon.width, icon.height);
    }
    let Some(scene) = ui::Icon::from_bytes(match system.family {
        _ if system.id == "linux-kernel" => include_bytes!("../art/kernel.png"),
        Family::Linux => include_bytes!("../art/linux.png"),
        Family::Windows | Family::WindowsServer => include_bytes!("../art/windows.png"),
        Family::Other => include_bytes!("../art/iso.png"),
    }) else {
        return;
    };
    let mut pixels = anyos_std::vec![0; (px * px) as usize];
    if libimage_client::scale_image(
        &scene.pixels,
        scene.width,
        scene.height,
        &mut pixels,
        px,
        px,
        libimage_client::MODE_CONTAIN,
    ) {
        view.set_pixels(&pixels, px, px);
    }
}

/// An outline symbol of the system in the given colour.
pub fn symbol(view: ui::ImageView, name: &str, color: u32, size: u32) {
    if let Some(icon) = ui::Icon::system(name, ui::IconType::Outline, color, physical(size)) {
        view.set_pixels(&icon.pixels, icon.width, icon.height);
    }
}

/// Names can contain wide characters. Shorten them to the measured width and
/// keep the full name as a tooltip.
pub fn fit_text(label: ui::Label, text: &str, font: u16, size: u32) {
    let width = physical(label.get_size().0.saturating_sub(4));
    let fits = |s: &str| ui::measure_text(s, font, physical(size) as u16).0 <= width;
    if fits(text) {
        label.set_tooltip("");
        return label.set_text(text);
    }
    label.set_tooltip(text);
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

/// The last part of a path. The whole path belongs in a tooltip.
pub fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}
