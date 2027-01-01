//! Drivers from a folder: search in the background and choice, for anyOS drivers
//! and Windows packages alike. The updater installs and removes them, after
//! the desktop has asked for an administrator.
use super::{
    drivers, message,
    model::Hardware,
    online, place, question, t,
    windows::{self, Candidate},
    Manager, Node,
};
use alloc::{format, rc::Rc, string::String, vec::Vec};
use anyos_std::process::Thread;
use core::cell::RefCell;
use core::sync::atomic::{AtomicU32, Ordering};
use libanyui_client as ui;
use ui::Widget;

type State = Rc<RefCell<Manager>>;

pub fn installed(hw: Hardware, board: Option<&libinf::Hardware>) -> bool {
    let Some((at, _, _)) = hw.target() else { return false };
    drivers::installed(hw) || board.is_some_and(|b| windows::installed(at, b))
}
/// Bridges belong to the kernel.
pub fn possible(hw: Hardware) -> bool {
    hw.target().is_some()
}

#[derive(Clone)]
pub struct Target {
    key: String,
    name: String,
    pub hw: Hardware,
    board: libinf::Hardware,
}
/// The device that is selected in the list, if a driver can be installed
pub fn selected(m: &Manager) -> Option<Target> {
    let Some(Node::Item(idx)) = m.nodes.get(m.tree.selected() as usize) else { return None };
    let d = &m.devices[*idx];
    let (hw, board) = (d.hardware?, d.board?);
    Some(Target { key: d.key.clone(), name: d.name.clone(), hw, board })
}
struct Search {
    folder: String,
    target: Target,
    found: Vec<Candidate>,
    /// The one that the user wants
    chosen: Option<usize>,
    /// What the updater has to do for it. A graphics package has gigabytes to
    /// read for this, so the window does not wait.
    order: Option<Result<String, String>>,
}
// The state says who may use the search: the window or the thread.
const IDLE: u32 = 0;
const RUNNING: u32 = 1;
const DONE: u32 = 2;
static STATE: AtomicU32 = AtomicU32::new(IDLE);
static mut SEARCH: Option<Search> = None;
/// Owns the stack of the running search.
static mut THREAD: Option<Thread> = None;

fn worker() {
    let search = unsafe { (*core::ptr::addr_of_mut!(SEARCH)).as_mut() };
    if let Some(s) = search {
        if let Some(chosen) = s.chosen.and_then(|i| s.found.get(i)) {
            s.order = Some(chosen.order().map(|(kind, digest, folder)| format!("{kind} {digest} {folder}")));
            STATE.store(DONE, Ordering::Release);
            return;
        }
        s.found = windows::search(&s.folder, s.target.hw, &s.target.board);
    }
    STATE.store(DONE, Ordering::Release);
}

/// Install a driver for the selected device, or remove the added one.
pub fn start(state: &State) {
    let (owner, target) = {
        let m = state.borrow();
        let Some(target) = selected(&m) else { return };
        (m.win, target)
    };
    if installed(target.hw, Some(&target.board)) {
        return remove(state, &owner, target);
    }
    if STATE.load(Ordering::Acquire) != IDLE {
        return;
    }
    let Some(folder) = ui::FileDialog::open_folder() else { return };
    search(state, folder, target);
}
/// Offer the driver of an INF file that was opened with Device Manager, for
/// example by the setup of a Windows program.
pub fn open(state: &State, path: &str) {
    let target = {
        let mut m = state.borrow_mut();
        let all: Vec<_> = m
            .devices
            .iter()
            .filter_map(|d| Some((d.key.clone(), d.name.clone(), d.hardware?, d.board?)))
            .filter(|(_, _, hw, _)| possible(*hw))
            .collect();
        let boards: Vec<_> = all.iter().map(|(.., board)| *board).collect();
        let found = windows::fitting(path, &boards).and_then(|i| all.into_iter().nth(i));
        found.map(|(key, name, hw, board)| {
            m.show(&key);
            Target { key, name, hw, board }
        })
    };
    let folder = path.rsplit_once('/').map(|(folder, _)| folder).filter(|f| !f.is_empty());
    match (target, folder) {
        (Some(target), _) if installed(target.hw, Some(&target.board)) => message(t(
            "This device has an added driver already. Remove it first.",
            "Für dieses Gerät ist schon ein Treiber installiert. Bitte zuerst entfernen.",
        )),
        (Some(target), Some(folder)) => search(state, folder.into(), target),
        _ => message(t(
            "This package has no driver for a device of this computer.",
            "Dieses Paket enthält keinen Treiber für ein Gerät dieses Computers.",
        )),
    }
}
/// Look for drivers of a device in a folder and offer them.
pub fn search(state: &State, folder: String, target: Target) {
    run(state, Search { folder, target, found: Vec::new(), chosen: None, order: None });
}
fn run(state: &State, search: Search) {
    if STATE.load(Ordering::Acquire) != IDLE {
        return;
    }
    let doing = match search.chosen {
        Some(_) => t("Checking the package…", "Paket wird geprüft…"),
        None => t("Searching folder…", "Ordner wird durchsucht…"),
    };
    unsafe { SEARCH = Some(search) };
    STATE.store(RUNNING, Ordering::Release);
    match Thread::spawn_with_stack(worker, 256 * 1024, "driver-search") {
        Ok(thread) => unsafe { THREAD = Some(thread) },
        Err(_) => {
            STATE.store(IDLE, Ordering::Release);
            return message(t("The search could not start.", "Die Suche konnte nicht starten."));
        }
    }
    let mut m = state.borrow_mut();
    m.searching = Some(doing);
    m.details();
}
pub fn connect(state: &State) {
    let state = state.clone();
    ui::set_timer(150, move || {
        if STATE.load(Ordering::Acquire) != DONE {
            return;
        }
        let thread = unsafe { &mut *core::ptr::addr_of_mut!(THREAD) };
        if thread.as_mut().is_some_and(|t| t.try_join().is_none()) {
            return;
        }
        *thread = None;
        let search = unsafe { (*core::ptr::addr_of_mut!(SEARCH)).take() };
        STATE.store(IDLE, Ordering::Release);
        {
            let mut m = state.borrow_mut();
            m.searching = None;
            m.populate(false);
        }
        let Some(search) = search else { return };
        if let Some(order) = search.order {
            let order = order.and_then(|order| {
                let (kind, rest) = order.split_once(' ').unwrap_or_default();
                Ok(format!("driver-add {kind} {} {rest}", place_of(&search.target)?))
            });
            return change(&state, order);
        }
        if search.found.is_empty() {
            return message(t(
                "This folder and its subfolders contain no driver for this device.",
                "Dieser Ordner und seine Unterordner enthalten keinen Treiber für dieses Gerät.",
            ));
        }
        choose(&state, search);
    });
}

/// Delete what the online search put into the folder of the user.
pub fn forget_download() {
    if let Some(folder) = windows::own_download() {
        windows::clear(&folder);
    }
}

fn choose(state: &State, search: Search) {
    let owner = state.borrow().win;
    let first = search.found[0].device().unwrap_or(&search.target.name);
    let (win, info, ok) = question(
        &owner,
        t("Install driver", "Treiber installieren"),
        first,
        "",
        t("Install", "Installieren"),
        206,
    );
    let mut items = String::new();
    for (i, c) in search.found.iter().enumerate() {
        items.push_str(if i > 0 { "|" } else { "" });
        items.push_str(&c.title().replace('|', "/"));
    }
    let list = ui::DropDown::new(&items);
    place(&list, 20, 92, 480, 32);
    win.add(&list);
    let notes: Vec<_> = search.found.iter().map(|c| (c.note(), c.allowed())).collect();
    let show = move |index: usize| {
        let Some((text, allowed)) = notes.get(index) else { return };
        info.set_text(text);
        ok.set_enabled(*allowed);
    };
    show(0);
    list.on_selection_changed(move |_| show(list.selected_index() as usize));
    let state = state.clone();
    let chosen = RefCell::new(Some(search));
    ok.on_click(move |_| {
        let index = list.selected_index() as usize;
        let Some(mut search) = chosen.borrow_mut().take() else { return };
        win.destroy();
        search.chosen = Some(index);
        run(&state, search);
    });
}
/// Address and number of a device for the updater, if it is still there
fn place_of(target: &Target) -> Result<String, String> {
    let here = super::inventory::scan().iter().any(|d| d.key == target.key && d.hardware == Some(target.hw));
    match target.hw.target() {
        Some(([bus, device, function], [vendor, product], _)) if here => {
            Ok(format!("{bus:02x}:{device:02x}.{function} {vendor:04x}:{product:04x}"))
        }
        _ => Err(t("Device changed. Refresh and retry.", "Gerät geändert. Bitte aktualisieren.").into()),
    }
}
fn change(state: &State, order: Result<String, String>) {
    match order {
        Ok(order) => online::change(state, &order),
        Err(text) => message(&text),
    }
}

fn remove(state: &State, owner: &ui::Window, target: Target) {
    let (win, _, ok) = question(
        owner,
        t("Remove added driver", "Installierten Treiber entfernen"),
        &target.name,
        t(
            "The device then uses its anyOS driver, if there is one.",
            "Das Gerät nutzt danach den anyOS-Treiber, falls vorhanden.",
        ),
        t("Remove", "Entfernen"),
        158,
    );
    let state = state.clone();
    ok.on_click(move |_| {
        ok.set_enabled(false);
        win.destroy();
        change(&state, place_of(&target).map(|place| format!("driver-remove {place}")));
    });
}
