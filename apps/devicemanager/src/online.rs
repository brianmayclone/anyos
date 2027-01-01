//! Keep network I/O in the central updater. Bind confirmation to the signed
//! package digest so an intervening publication cannot change the download.
use super::*;
use anyos_std::{ipc, process};

pub(super) struct Job {
    id: String,
    /// Search for a Windows driver of this device
    windows: Option<install::Target>,
    /// Device to look for among Windows drivers if anyOS has none
    then: Option<install::Target>,
    install: bool,
    removes: bool,
    tid: u32,
    pipe: u32,
    reply: Vec<u8>,
}

impl Job {
    pub(super) fn status(&self) -> &'static str {
        if self.windows.is_some() {
            t("Searching Microsoft Update Catalog…", "Microsoft-Katalog wird durchsucht…")
        } else if self.removes {
            t("Removing driver…", "Treiber wird entfernt…")
        } else if self.install {
            t("Installing driver…", "Treiber wird installiert…")
        } else {
            t("Searching for drivers…", "Treibersuche läuft…")
        }
    }
}

type State = Rc<RefCell<Manager>>;

pub(super) fn connect(state: &State) {
    let owner = state.clone();
    if ui::set_timer(150, move || poll(&owner)) == 0 {
        state.borrow().online.set_enabled(false);
        return;
    }
    let manager = state.clone();
    state.borrow().online.on_click(move |_| {
        let (target, problem) = {
            let m = manager.borrow();
            let Some(target) = install::selected(&m) else { return };
            let Some(Node::Item(idx)) = m.nodes.get(m.tree.selected() as usize) else { return };
            (target, m.devices[*idx].binding.problem())
        };
        let Some((_, [v, d], _)) = target.hw.target() else { return };
        // The signed list has PCI devices only.
        let problem = problem && matches!(target.hw, model::Hardware::Pci { .. });
        // The signed list of anyOS is for devices without a driver.
        if problem {
            start(&manager, format!("{v:04x}{d:04x}"), None, Some(target));
        } else {
            windows(&manager, target);
        }
    });
}

/// Fetch a driver package for this device from Microsoft.
fn windows(state: &State, target: install::Target) {
    let Some(([b, d, f], ..)) = target.hw.target() else { return };
    let args = format!("sysupdate windows-driver {b:02x}:{d:02x}.{f}");
    spawn(state, &args, |tid, pipe| Job {
        id: String::new(),
        windows: Some(target),
        then: None,
        install: false,
        removes: false,
        tid,
        pipe,
        reply: Vec::new(),
    });
}
fn start(state: &State, id: String, pin: Option<&str>, then: Option<install::Target>) {
    let args = match pin {
        Some(pin) => format!("sysupdate driver-install {id} {pin}"),
        None => format!("sysupdate driver-check {id}"),
    };
    let install = pin.is_some();
    spawn(state, &args, |tid, pipe| {
        if install {
            process::detach(tid);
        }
        Job { id, windows: None, then, install, removes: false, tid, pipe, reply: Vec::new() }
    });
}
/// Install or remove a driver from a folder, see `install`.
pub(super) fn change(state: &State, order: &str) {
    let removes = order.starts_with("driver-remove ");
    spawn(state, &format!("sysupdate {order}"), |tid, pipe| {
        // Closing the window does not take back what was agreed to.
        process::detach(tid);
        Job { id: String::new(), windows: None, then: None, install: true, removes, tid, pipe, reply: Vec::new() }
    });
}
fn spawn(state: &State, args: &str, job: impl FnOnce(u32, u32) -> Job) {
    if state.borrow().job.is_some() {
        return;
    }
    let pipe = ipc::pipe_create(&format!("drivers-{}", process::getpid()));
    if pipe != 0 && pipe != u32::MAX {
        const UPDATER: &str = "/System/bin/sysupdate";
        // To look for a driver nobody has to agree.
        let looks = ["sysupdate driver-check ", "sysupdate windows-driver "];
        let (program, args) = match looks.iter().any(|order| args.starts_with(order)) {
            true => (UPDATER.into(), args.into()),
            false => anyos_std::authorization::as_admin(UPDATER, args),
        };
        let tid = process::spawn_piped(&program, &args, pipe);
        if tid > 0 && tid < process::STOPPED {
            let mut m = state.borrow_mut();
            m.job = Some(job(tid, pipe));
            m.details();
            return;
        }
        ipc::pipe_close(pipe);
    }
    message(t(
        "System Update is unavailable.",
        "Systemupdate ist nicht verfügbar.",
    ));
}

fn poll(state: &State) {
    let (job, exit) = {
        let mut m = state.borrow_mut();
        let Some(job) = m.job.as_mut() else { return };
        let status = process::try_waitpid(job.tid);
        let mut buf = [0; 512];
        for _ in 0..4 {
            let n = ipc::pipe_read(job.pipe, &mut buf) as usize;
            if n == 0 || n > buf.len() {
                break;
            }
            if job.reply.len() < 1024 {
                job.reply.extend_from_slice(&buf[..n]);
            }
        }
        if status == process::STILL_RUNNING || status == process::STOPPED {
            return;
        }
        ipc::pipe_close(job.pipe);
        let job = m.job.take().unwrap();
        m.populate(true);
        (job, status)
    };
    let reply = core::str::from_utf8(&job.reply).unwrap_or("").trim();
    let windows_search = job.windows.is_some();
    if job.install {
        install::forget_download();
    }
    if let (0, Some(folder)) = (exit, reply.strip_prefix("DRIVER FOLDER ")) {
        if let Some(target) = job.windows {
            return install::search(state, folder.into(), target);
        }
    }
    if matches!(reply, "DRIVER NONE" | "UPDATE ERROR unpublished") {
        if let Some(target) = job.then {
            return windows(state, target);
        }
    }
    if exit == 0 && !job.install {
        if let Some(fields) = reply.strip_prefix("DRIVER AVAILABLE ") {
            let Some((pin, size)) = fields.split_once(' ') else {
                return message("Invalid catalog");
            };
            if pin.len() == 64 && pin.bytes().all(|v| v.is_ascii_hexdigit()) {
                if let Ok(bytes) = size.parse::<u32>() {
                    return confirm(state, job.id, String::from(pin), bytes);
                }
            }
        }
    }
    if exit == 0 && job.install {
        if let Some(text) = super::windows::message(reply).or(super::drivers::activation_message(reply)) {
            ui::MessageBox::show(ui::MessageBoxType::Info, text, None);
            // The driver reports its state a moment later.
            return state.borrow_mut().populate(true);
        }
    }
    let (kind, text) = match (exit, reply) {
        (0, "DRIVER NONE") => (
            ui::MessageBoxType::Info,
            t(
                "No compatible driver found.",
                "Kein passender Treiber gefunden.",
            ),
        ),
        (_, "UPDATE ERROR unpublished") => (
            ui::MessageBoxType::Info,
            t(
                "No driver catalog has been published for this build.",
                "Für diesen Build ist noch kein Treiberkatalog verfügbar.",
            ),
        ),
        (_, "UPDATE ERROR network") => {
            return message(if windows_search {
                t(
                    "Cannot reach the Microsoft Update Catalog. Check the network connection.",
                    "Der Microsoft-Katalog ist nicht erreichbar. Bitte die Netzwerkverbindung prüfen.",
                )
            } else {
                t(
                    "Check your internet connection and try again.",
                    "Prüfe deine Internetverbindung und versuche es noch einmal.",
                )
            })
        }
        (anyos_std::authorization::NOT_ALLOWED, _) => {
            return message(t(
                "Nothing was changed. An administrator has to agree.",
                "Es wurde nichts geändert. Ein Administrator muss zustimmen.",
            ))
        }
        (_, "UPDATE ERROR admin") => {
            return message(t(
                "Administrator access required.",
                "Administratorrechte erforderlich.",
            ))
        }
        (_, "UPDATE ERROR signature" | "UPDATE ERROR manifest" | "UPDATE ERROR changed") => {
            return message(t(
                "The package could not be verified.",
                "Paketprüfung fehlgeschlagen.",
            ))
        }
        (_, "UPDATE ERROR device" | "UPDATE ERROR installed") => {
            return message(t(
                "Device status changed. Refresh and retry.",
                "Gerätestatus geändert. Bitte aktualisieren.",
            ))
        }
        (_, "UPDATE ERROR busy") => {
            return message(t(
                "Another driver is being installed or searched for. Try again in a moment.",
                "Gerade wird ein anderer Treiber installiert oder gesucht. Bitte gleich noch einmal versuchen.",
            ))
        }
        (_, "UPDATE ERROR storage") if job.removes => {
            return message(t(
                "The driver could not be removed completely. Restart anyOS and try again.",
                "Der Treiber konnte nicht vollständig entfernt werden. Bitte anyOS neu starten und noch einmal versuchen.",
            ))
        }
        (_, "UPDATE ERROR storage") => {
            return message(t(
                "The driver could not be saved. Check the free disk space.",
                "Der Treiber konnte nicht gespeichert werden. Bitte den freien Speicherplatz prüfen.",
            ))
        }
        _ => return message(t("Driver update failed.", "Treiberupdate fehlgeschlagen.")),
    };
    ui::MessageBox::show(kind, text, None);
}

fn confirm(state: &State, id: String, pin: String, size: u32) {
    let win = ui::Window::new(t("Optional driver", "Optionaler Treiber"), -1, -1, 468, 164);
    win.set_modal(&state.borrow().win);
    let title = label(16, true);
    title.set_text(&format!(
        "PCI {}:{}   ·   {} KiB",
        &id[..4],
        &id[4..],
        size.div_ceil(1024)
    ));
    place(&title, 20, 16, 428, 30);
    win.add(&title);
    let desc = label(13, false);
    desc.set_text(t(
        "Activates on all compatible devices when possible.",
        "Wird auf passenden Geräten möglichst sofort aktiviert.",
    ));
    place(&desc, 20, 54, 428, 26);
    win.add(&desc);
    let cancel = ui::Button::new(t("Cancel", "Abbrechen"));
    let ok = ui::Button::new(t("Install", "Installieren"));
    place(&cancel, 196, 108, 116, 32);
    place(&ok, 322, 108, 126, 32);
    win.add(&cancel);
    win.add(&ok);
    cancel.on_click(move |_| win.destroy());
    let owner = state.clone();
    ok.on_click(move |_| {
        win.destroy();
        start(&owner, id.clone(), Some(&pin), None);
    });
}
