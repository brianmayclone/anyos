//! Keep network I/O in the central updater. Bind confirmation to the signed
//! package digest so an intervening publication cannot change the download.
use super::*;
use anyos_std::{ipc, process};

pub(super) struct Job {
    id: String,
    install: bool,
    tid: u32,
    pipe: u32,
    reply: Vec<u8>,
}

impl Job {
    pub(super) fn status(&self) -> &'static str {
        if self.install {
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
        let id = {
            let m = manager.borrow();
            let Some(Node::Item(idx)) = m.nodes.get(m.tree.selected() as usize) else {
                return;
            };
            let Some(model::Hardware::Pci { id: [v, d], .. }) = m.devices[*idx].hardware else {
                return;
            };
            format!("{v:04x}{d:04x}")
        };
        start(&manager, id, None);
    });
}

fn start(state: &State, id: String, pin: Option<&str>) {
    if state.borrow().job.is_some() {
        return;
    }
    let args = match pin {
        Some(pin) => format!("sysupdate driver-install {id} {pin}"),
        None => format!("sysupdate driver-check {id}"),
    };
    let pipe = ipc::pipe_create(&format!("drivers-{}", process::getpid()));
    if pipe != 0 && pipe != u32::MAX {
        let tid = process::spawn_piped("/System/bin/sysupdate", &args, pipe);
        if tid > 0 && tid < process::STOPPED {
            if pin.is_some() {
                process::detach(tid);
            }
            let mut m = state.borrow_mut();
            m.job = Some(Job {
                id,
                install: pin.is_some(),
                tid,
                pipe,
                reply: Vec::new(),
            });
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
    let (kind, text) = match (exit, reply) {
        (0, "DRIVER INSTALLED") if job.install => (
            ui::MessageBoxType::Info,
            t(
                "Restart to activate the driver.",
                "Zum Aktivieren des Treibers neu starten.",
            ),
        ),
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
            return message(t(
                "Cannot reach System Update.",
                "Systemupdate ist nicht erreichbar.",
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
    desc.set_text(if process::getuid() != 0 {
        t(
            "Sign in as an administrator to install.",
            "Zur Installation als Administrator anmelden.",
        )
    } else {
        t(
            "Applies to all matching devices after restart.",
            "Gilt nach Neustart für alle passenden Geräte.",
        )
    });
    place(&desc, 20, 54, 428, 26);
    win.add(&desc);
    let cancel = ui::Button::new(t("Cancel", "Abbrechen"));
    let ok = ui::Button::new(t("Install", "Installieren"));
    ok.set_enabled(process::getuid() == 0);
    place(&cancel, 196, 108, 116, 32);
    place(&ok, 322, 108, 126, 32);
    win.add(&cancel);
    win.add(&ok);
    cancel.on_click(move |_| win.destroy());
    let owner = state.clone();
    ok.on_click(move |_| {
        win.destroy();
        start(&owner, id.clone(), Some(&pin));
    });
}
