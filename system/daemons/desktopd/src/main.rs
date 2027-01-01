#![no_std]
#![no_main]

//! Per-session desktop. A transparent, non-activating backdrop keeps icons
//! independently interactive without creating a compositor window per file.
use alloc::{format, string::String, vec::Vec};
use anyos_std::{
    fs,
    i18n::{self, t},
    icons, ipc, process, user_dirs,
};
use libanyui_client as ui;
use libopen::{registry, Opened};
use ui::Widget;

anyos_std::entry!(main);

mod drives;
mod graphics;
mod old_files;
mod visit_drivers;
mod grid;
use libdesktop::label;
mod jobs;
mod paint;
use libfiles::{transfers, volumes};
use grid::{Grid, Positions, Slot, HEIGHT, WIDTH};
use volumes::Volume;

#[derive(Clone, PartialEq)]
struct Item {
    path: String,
    name: String,
    directory: bool,
    volume: Option<Volume>,
}
impl Item {
    fn drive(&self) -> bool {
        self.path == "/" || self.volume.is_some()
    }
    /// Applications show their name, not the ending of their bundle.
    fn label(&self) -> &str {
        self.name.strip_suffix(".app").filter(|name| self.directory && !name.is_empty()).unwrap_or(&self.name)
    }
    fn ext(&self) -> &str {
        self.name.rsplit_once('.').map_or("", |(_, ext)| ext)
    }
    fn image(&self, mime: &icons::MimeDb, size: u32) -> Option<ui::Icon> {
        let path = if self.drive() {
            let (body, mark) = match &self.volume {
                None => drives::style(true, "", 0, false),
                Some(v) => drives::style(false, &v.fs_type, v.transport, v.removable),
            };
            let (body, mark) = drives::files(body, mark);
            let mut icon = ui::Icon::load_scaled(body, size)?;
            if let Some(badge) = mark.and_then(|path| ui::Icon::load_scaled(path, size)) {
                icon.overlay(&badge);
            }
            return Some(icon);
        } else if self.directory && self.ext() == "app" {
            return ui::Icon::load(icons::app_icon_path(&self.path).as_str(), size);
        } else if self.directory {
            icons::FOLDER_ICON
        } else {
            mime.icon_for_ext(self.ext())
        };
        ui::Icon::load(path, size).or_else(|| ui::Icon::load(icons::DEFAULT_FILE_ICON, size))
    }
}

/// The installer, if this is the live system from the installer medium
fn installer() -> Option<Item> {
    const PATH: &str = "/Applications/Installer.app";
    (fs::stat("/System/live", &mut [0; 7]) == 0).then(|| Item {
        path: String::from(PATH),
        name: format!("{}.app", t("Install anyOS")),
        directory: true,
        volume: None,
    })
}

/// Tell what happens to files that are stored in the live system. The kernel
/// left the note.
fn explain_live() {
    const LOST: &str = "Changes are lost when you turn off the computer.";
    let (title, text) = match fs::read_to_string("/tmp/.live-changes").as_deref() {
        Err(_) | Ok("saved") => return,
        Ok("memory") => ("anyOS without installation", LOST),
        Ok("nowhere") => ("No place for saved data was found.", LOST),
        Ok("foreign") => ("The saved data belongs to another version of anyOS.", LOST),
        Ok("small") => ("The place for saved data is too small.", LOST),
        Ok(_) => ("The saved data cannot be read.", LOST),
    };
    ui::show_notification(t(title), t(text), None, 10_000);
}

struct Desktop {
    window: ui::Window,
    screen: (u32, u32),
    scale: u32,
    grid: Grid,
    positions: Positions,
    directory: Option<String>,
    items: Vec<Item>,
    cells: Vec<ui::Canvas>,
    visible: Vec<usize>,
    selected: Option<usize>,
    mime: icons::MimeDb,
    item_menu: ui::ContextMenu,
    volume_menu: ui::ContextMenu,
    pending: Option<(jobs::Transfer, Option<Slot>)>,
}

fn message(text: &str) {
    ui::show_notification(t("Desktop"), t(text), None, 4000);
}

impl Desktop {
    fn list(&self) -> Vec<Item> {
        let mut items = alloc::vec![Item {
            path: String::from("/"),
            name: String::from("anyOS HD"),
            directory: true,
            volume: None
        }];
        items.extend(installer());
        for v in volumes::discover_volumes() {
            items.push(Item {
                path: v.mount_path.clone(),
                name: v.name.clone(),
                directory: true,
                volume: Some(v),
            });
        }
        if let Some(dir) = &self.directory {
            if let Ok(files) = fs::read_dir(dir) {
                let start = items.len();
                for f in files {
                    if f.name.starts_with('.') || f.name.contains('/') {
                        continue;
                    }
                    let path = format!("{}/{}", dir, f.name);
                    if path.len() > 255 {
                        continue;
                    }
                    items.push(Item {
                        path,
                        directory: f.is_dir(),
                        name: f.name,
                        volume: None,
                    });
                }
                items[start..].sort_unstable_by(|a, b| a.name.cmp(&b.name));
            }
        }
        items
    }

    fn save(&self) {
        if libconf_schema::profile("desktop")
            .write_string("desktop_positions", &self.positions.save())
            .is_err()
        {
            message("Could not save icon positions.");
        }
    }

    /// The screen has another size or scale than the symbols were placed for.
    fn outdated(&self) -> bool {
        self.screen != ui::screen_size() || self.scale != ui::theme::get_scale_factor()
    }

    fn refresh(&mut self, force: bool) {
        let items = self.list();
        let screen = ui::screen_size();
        let grid = Grid::new(ui::work_area());
        let scale = ui::theme::get_scale_factor();
        if !force
            && self.screen == screen
            && self.items == items
            && grid == self.grid
            && scale == self.scale
        {
            return;
        }
        if self.screen != screen || self.scale != scale {
            self.window.resize(screen.0, screen.1);
            self.window.move_to(0, 0);
        }
        self.grid = grid;
        self.scale = scale;
        self.screen = screen;
        self.selected = self
            .selected
            .and_then(|idx| items.iter().position(|item| item == &self.items[idx]));
        self.items = items;
        self.arrange();
    }

    fn arrange(&mut self) {
        let paths: Vec<_> = self.items.iter().map(|item| item.path.as_str()).collect();
        let slots = self.grid.arrange(&paths, &self.positions);
        // A saved position can make a late directory entry visible even
        // when thousands of entries before it no longer fit on this display.
        // Allocate only one backing canvas per visible cell.
        self.visible.clear();
        for (i, slot) in slots.into_iter().enumerate() {
            let Some(slot) = slot else { continue };
            let index = self.visible.len();
            self.visible.push(i);
            if index == self.cells.len() {
                let cell = ui::Canvas::new(WIDTH, HEIGHT);
                cell.set_interactive(true);
                cell.set_draggable(true);
                cell.on_click(move |_| on_cell(index, |d, i| d.select(Some(i))));
                cell.on_double_click(move |_| on_cell(index, Desktop::open_item));
                cell.on_context_menu(move |_| on_cell(index, |d, i| d.select(Some(i))));
                cell.on_drag_start(move |_| on_cell(index, Desktop::drag));
                self.window.add(&cell);
                self.cells.push(cell);
            }
            let cell = &self.cells[index];
            cell.set_visible(true);
            let (x, y) = self.grid.origin(slot);
            cell.set_position(x, y);
            let item = &self.items[i];
            cell.set_context_menu(if item.volume.as_ref().is_some_and(Volume::can_eject) {
                &self.volume_menu
            } else {
                &self.item_menu
            });
            self.paint(i);
        }
        for cell in self.cells.iter().skip(self.visible.len()) {
            cell.set_visible(false);
        }
    }

    fn paint(&self, index: usize) {
        let Some(cell) = self.visible.iter().position(|&i| i == index) else {
            return;
        };
        let item = &self.items[index];
        let icon = item.image(&self.mime, ui::dpi::scale_size(50, self.scale));
        paint::draw(
            &self.cells[cell],
            item.label(),
            icon.as_ref(),
            self.selected == Some(index),
            self.scale,
        );
    }

    fn select(&mut self, index: Option<usize>) {
        if self.selected == index {
            return;
        }
        let old = self.selected;
        self.selected = index;
        if let Some(i) = old {
            self.paint(i);
        }
        if let Some(i) = index {
            self.paint(i);
        }
    }

    fn drag(&mut self, i: usize) {
        self.select(Some(i));
        let item = &self.items[i];
        if item.drive() {
            ui::drag_set_payload(
                ui::DND_FORMAT_CUSTOM,
                item.path.as_bytes(),
                ui::DND_EFFECT_MOVE,
            );
        } else {
            ui::drag_set_files(&[&item.path], ui::DND_EFFECT_COPY);
        }
        if let Some(icon) = item.image(&self.mime, ui::dpi::scale_size(50, self.scale)) {
            ui::drag_set_image(
                &icon.pixels,
                icon.width,
                icon.height,
                (icon.width / 2) as i32,
                (icon.height / 2) as i32,
            );
        }
    }

    fn receive(&mut self) {
        let slot = ui::drag_pos().map(|(x, y)| self.grid.at(x, y));
        let mut files = ui::drag_get_files();
        if files.is_empty() && ui::drag_format() == ui::DND_FORMAT_CUSTOM {
            let (bytes, _) = ui::drag_get_payload();
            if let Some(item) = self
                .items
                .iter()
                .find(|item| item.drive() && item.path.as_bytes() == bytes)
            {
                files.push(item.path.clone());
            }
        }
        if files.len() == 1 && self.items.iter().any(|item| item.path == files[0]) {
            if let Some(slot) = slot {
                self.positions.place(&files[0], slot);
                self.arrange();
                self.save();
            }
            return;
        }
        let Some(dir) = self.directory.clone() else {
            message("Desktop folder unavailable.");
            return;
        };
        files.retain(|p| !transfers::in_directory(p, &dir));
        if files.is_empty() {
            return;
        }
        if self.pending.is_some() {
            message("A copy is already in progress.");
            return;
        }
        if let Some(job) = jobs::Transfer::start(files, dir) {
            self.pending = Some((job, slot));
        } else {
            message("Could not start copying.");
        }
    }

    fn poll(&mut self) {
        let Some((job, slot)) = &mut self.pending else {
            return;
        };
        let Some((copied, ok)) = job.poll() else {
            return;
        };
        if let (Some(first), Some(slot)) = (copied.first(), *slot) {
            self.positions.place(first, slot);
            self.save();
        }
        self.pending = None;
        if !ok {
            message("Some files could not be copied.");
        }
        self.refresh(true);
    }

    fn open_item(&mut self, idx: usize) {
        let Some(item) = self.items.get(idx) else {
            return;
        };
        if item.drive() {
            return finder(&item.path);
        }
        match libopen::ui::open(&item.path) {
            Opened::Folder(folder) => finder(&folder),
            Opened::Choose => finder(&format!("--choose {}", item.path)),
            _ => {}
        }
    }
    fn action(&mut self, action: u32) {
        let Some(i) = self.selected else {
            return;
        };
        match action {
            0 => self.open_item(i),
            1 => {
                ui::clipboard_set(&self.items[i].path);
            }
            2 => {
                if !self.items[i].volume.as_ref().is_some_and(Volume::eject) {
                    message("Could not eject this volume.");
                } else {
                    self.refresh(true);
                }
            }
            _ => {}
        }
    }
    fn new_folder(&mut self) {
        if let Some(dir) = &self.directory {
            if let Some(path) = transfers::available(dir, t("New Folder")) {
                if fs::mkdir(&path) == 0 {
                    self.refresh(false);
                    return;
                }
            }
        }
        message("Could not create folder.");
    }
}

fn on_cell(index: usize, action: fn(&mut Desktop, usize)) {
    let desktop = desktop();
    if let Some(&i) = desktop.visible.get(index) {
        action(desktop, i);
    }
}

fn finder(path: &str) {
    process::launch_app("/Applications/Finder.app", &format!("Finder {}", path));
}

static mut DESKTOP: Option<Desktop> = None;
fn desktop() -> &'static mut Desktop {
    unsafe { DESKTOP.as_mut().unwrap() }
}

const DESKTOP_MENU: &str = "New Folder|Open in Finder|Arrange Icons";
const ITEM_MENU: &str = "Open|Copy Path";
const VOLUME_MENU: &str = "Open|Copy Path|Eject";

fn menu_items(items: &str) -> String {
    i18n::t_items(items)
}

fn main() {
    if !ui::init() {
        return;
    }
    i18n::init();
    let schema = libconf_schema::profile("desktop");
    let _ = schema.register();
    let positions = Positions::load(&schema.read_string("desktop_positions").unwrap_or_default());
    anyos_std::user_dirs::ensure();
    let directory = volumes::desktop_path().filter(|dir| {
        let mut stat = [0; 7];
        dir.len() < 255
            && if fs::stat(dir, &mut stat) == 0 {
                stat[0] == 1
            } else {
                fs::mkdir(dir) == 0
            }
    });
    if directory.is_none() {
        message("Desktop folder unavailable.");
    }
    let screen = ui::screen_size();
    let flags = ui::WIN_FLAG_DESKTOP
        | ui::WIN_FLAG_BORDERLESS
        | ui::WIN_FLAG_NOT_RESIZABLE
        | ui::WIN_FLAG_NO_CLOSE
        | ui::WIN_FLAG_NO_MINIMIZE
        | ui::WIN_FLAG_NO_MAXIMIZE
        | ui::WIN_FLAG_NO_ACTIVATE;
    let window = ui::Window::new_with_flags("Desktop", 0, 0, screen.0, screen.1, flags);
    window.set_color(0);
    window.on_close_request(|_| {});
    window.on_click(|_| desktop().select(None));
    window.set_drop_target(true);
    window.set_drop_formats(
        ui::dnd_format_mask(ui::DND_FORMAT_FILES) | ui::dnd_format_mask(ui::DND_FORMAT_CUSTOM),
    );
    window.on_drag_enter(|_| {
        ui::drag_accept(if ui::drag_format() == ui::DND_FORMAT_CUSTOM {
            ui::DND_EFFECT_MOVE
        } else {
            ui::DND_EFFECT_COPY
        });
    });
    window.on_drop(|_| desktop().receive());
    let menu = ui::ContextMenu::new(&menu_items(DESKTOP_MENU));
    window.add(&menu);
    window.set_context_menu(&menu);
    menu.on_item_click(|e| {
        let desktop = desktop();
        match e.index {
            0 => desktop.new_folder(),
            1 => {
                if let Some(dir) = &desktop.directory {
                    finder(dir);
                }
            }
            2 => {
                desktop.positions = Positions::default();
                desktop.arrange();
                desktop.save();
            }
            _ => {}
        }
    });
    let item_menu = ui::ContextMenu::new(&menu_items(ITEM_MENU));
    let volume_menu = ui::ContextMenu::new(&menu_items(VOLUME_MENU));
    for menu in [&item_menu, &volume_menu] {
        window.add(menu);
        menu.on_item_click(|e| desktop().action(e.index));
    }
    let subscription = ipc::evt_sys_subscribe(0);
    let language = i18n::Changes::subscribe();
    unsafe {
        DESKTOP = Some(Desktop {
            window,
            screen,
            scale: ui::theme::get_scale_factor(),
            grid: Grid::new(ui::work_area()),
            directory,
            items: Vec::new(),
            cells: Vec::new(),
            visible: Vec::new(),
            positions,
            selected: None,
            mime: icons::MimeDb::load(),
            item_menu,
            volume_menu,
            pending: None,
        });
    }
    desktop().refresh(true);
    let mut ticks = 0;
    user_dirs::ensure();
    let mut programs_read = false;
    let mut old_files_read = false;
    let mut old_files: Option<old_files::Notice> = None;
    // The notification service starts together with the desktop.
    let mut wait = 10;
    let mut explained = false;
    ui::set_timer(300, move || {
        wait -= 1;
        if wait == 0 {
            if !explained {
                explained = true;
                explain_live();
            }
            graphics::check();
            visit_drivers::check();
            // They come back if the user deleted them.
            user_dirs::ensure();
            if !programs_read {
                programs_read = registry::refresh_own();
            }
            if !old_files_read {
                old_files_read = true;
                old_files = old_files::Notice::show();
            }
            wait = 60;
        }
        desktop().poll();
        if let Some(folder) = old_files.as_mut().and_then(old_files::Notice::clicked) {
            finder(folder);
        }
        if language.apply() {
            let desktop = desktop();
            menu.set_text(&menu_items(DESKTOP_MENU));
            desktop.item_menu.set_text(&menu_items(ITEM_MENU));
            desktop.volume_menu.set_text(&menu_items(VOLUME_MENU));
            desktop.refresh(true);
        }
        ticks += 1;
        let due = volumes::mounts_changed(subscription) || ticks >= 6 || desktop().outdated();
        if due && !ui::drag_is_active() {
            ticks = 0;
            desktop().refresh(false);
        }
    });
    ui::run();
}
