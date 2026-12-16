//! Model preferences, one-shot generation and a login-time driver suggestion.
//! All UI controls stay on the event thread. Only owned data crosses threads.
#![no_std]
#![no_main]
use alloc::{
    boxed::Box,
    format,
    string::{String, ToString},
};
use anyos_std::process::{self, Thread};
use core::{
    ptr,
    sync::atomic::{AtomicPtr, Ordering},
};
use libai::{Device, Profile, Provider, Result, DEMO};
use libanyui_client as ui;
use zeroize::Zeroizing;
anyos_std::entry!(main);
mod wrap;

const OUTPUT_WIDTH: u32 = 614;
const OUTPUT_FONT: u16 = 13;

struct Request {
    profile: Profile,
    key: Zeroizing<String>,
    prompt: String,
    device: Option<Device>,
}
struct Finished {
    draft: bool,
    result: Result<String>,
}

// An app has a single window and exactly one in-flight request. The swap
// transfers sole ownership, keeping the model and network off the event loop.
static INPUT: AtomicPtr<Request> = AtomicPtr::new(ptr::null_mut());
static OUTPUT: AtomicPtr<Finished> = AtomicPtr::new(ptr::null_mut());
fn take<T>(slot: &AtomicPtr<T>) -> Option<Box<T>> {
    let p = slot.swap(ptr::null_mut(), Ordering::AcqRel);
    if p.is_null() {
        None
    } else {
        Some(unsafe { Box::from_raw(p) })
    }
}
fn worker() {
    let Some(req) = take(&INPUT) else { return };
    let result = if let Some(d) = req.device {
        req.profile.draft(&req.key, d)
    } else {
        req.profile.ask(&req.key, &req.prompt, 1024)
    };
    let done = Finished {
        draft: req.device.is_some(),
        result,
    };
    OUTPUT.store(Box::into_raw(Box::new(done)), Ordering::Release);
}
fn start(
    profile: Profile,
    key: ui::TextField,
    prompt: String,
    device: Option<Device>,
    status: ui::Label,
) {
    if app().worker.is_some() {
        return;
    }
    // thread::try_join needs process management rights on this system.
    if process::get_capabilities() & (1 << 5) == 0 {
        status.set_text("Für Hintergrundaufgaben fehlt die Prozessberechtigung.");
        return;
    }
    let mut secret = Zeroizing::new(String::new());
    if let Some(var) = profile.provider.variable() {
        secret = Zeroizing::new(value(&key));
        if secret.is_empty() {
            secret = profile.provider.session_key()
        }
        if secret.is_empty() {
            status.set_text(&format!("Schlüssel fehlt ({var})"));
            return;
        }
    }
    INPUT.store(
        Box::into_raw(Box::new(Request {
            profile,
            key: secret,
            prompt,
            device,
        })),
        Ordering::Release,
    );
    match Thread::spawn_with_stack(worker, 512 * 1024, "assistant-worker") {
        Ok(t) => {
            app().worker = Some(t);
            status.set_text(if device.is_some() {
                "Entwurf wird vorbereitet …"
            } else {
                "Antwort wird erstellt …"
            });
        }
        Err(_) => {
            drop(take(&INPUT));
            status.set_text("Hintergrundprozess konnte nicht starten.")
        }
    }
}
fn poll(
    status: ui::Label,
    output: Option<ui::TextArea>,
    open: ui::Button,
    generate: Option<ui::Button>,
) {
    ui::set_timer(100, move || {
        if app().worker.as_mut().and_then(Thread::try_join).is_none() {
            return;
        }
        app().worker = None;
        let Some(done) = take(&OUTPUT) else {
            status.set_text("Vorgang unterbrochen.");
            return;
        };
        match done.result {
            Ok(text) if done.draft => {
                app().path = Some(text);
                status.set_text("Entwurf gespeichert. Bitte vor der Verwendung prüfen.");
                if let Some(btn) = generate {
                    btn.set_visible(false)
                }
                open.set_visible(true)
            }
            Ok(text) => {
                if let Some(area) = output {
                    let visible = wrap::for_display(&text, OUTPUT_WIDTH - 32, |s| {
                        ui::measure_text(s, 0, OUTPUT_FONT).0
                    });
                    area.set_text(&visible);
                    area.set_cursor(0);
                }
                status.set_text("Fertig");
            }
            Err(err) => status.set_text(err),
        }
    });
    open.on_click(|_| {
        if let Some(path) = app().path.as_ref() {
            process::launch_app("/Applications/Notepad.app", &format!("Notepad {path}"));
        }
    });
}
struct State {
    worker: Option<Thread>,
    path: Option<String>,
    confirm: Option<(Device, String)>,
}
anyos_std::global_app_state!(State);

fn value(c: &ui::Control) -> String {
    let mut b = Zeroizing::new([0u8; 4096]);
    let n = c.get_text(&mut b[..]) as usize;
    core::str::from_utf8(&b[..n.min(b.len())])
        .unwrap_or("")
        .trim()
        .into()
}
fn place(w: &ui::Window, c: &ui::Control, x: i32, y: i32, width: u32, height: u32) {
    c.set_position(x, y);
    c.set_size(width, height);
    w.add(c);
}
fn label(w: &ui::Window, s: &str, x: i32, y: i32, width: u32, size: u32) -> ui::Label {
    let l = ui::Label::new(s);
    l.set_font_size(size);
    if size <= 13 {
        l.set_text_color(ui::theme::colors().text_secondary)
    }
    place(w, &l, x, y, width, size + 10);
    l
}
fn button(w: &ui::Window, s: &str, x: i32, y: i32, width: u32) -> ui::Button {
    let b = ui::Button::new(s);
    place(w, &b, x, y, width, 32);
    b
}
fn field(w: &ui::Window, s: &str, x: i32, y: i32, width: u32) -> ui::TextField {
    let f = ui::TextField::new();
    f.set_max_length(512);
    f.set_text(s);
    place(w, &f, x, y, width, 32);
    f
}
fn notice(profile: Profile, device: Device) {
    let (screen, _) = ui::screen_size();
    let cloud = profile.provider.cloud_host().is_some();
    let w = ui::Window::new_with_flags(
        "Geräte",
        screen.saturating_sub(470) as i32,
        52,
        448,
        if cloud { 248 } else { 206 },
        ui::WIN_FLAG_NOT_RESIZABLE,
    );
    label(&w, "Gerät ohne passenden Treiber", 20, 14, 410, 19);
    label(&w, &device.description(), 20, 48, 414, 13);
    label(
        &w,
        "Treiberentwurf im Hintergrund erstellen?",
        20,
        76,
        410,
        15,
    );
    let note = if let Some(host) = profile.provider.cloud_host() {
        format!("Nur die PCI-Kennung oben geht an {host}.")
    } else {
        String::from("Lokal auf diesem Rechner. Keine automatische Installation.")
    };
    let status = label(&w, &note, 20, 104, 418, 13);
    let key = field(&w, "", 20, 137, 402);
    key.set_password_mode(true);
    key.set_placeholder("Sitzungsschlüssel, falls noch nicht gesetzt");
    key.set_visible(cloud);
    let y = if cloud { 186 } else { 144 };
    let later = button(&w, "Später", 140, y, 99);
    let yes = button(&w, "Entwurf erstellen", 249, y, 177);
    let open = button(&w, "Entwurf öffnen", 249, y, 177);
    open.set_visible(false);
    later.on_click(|_| ui::quit());
    yes.on_click(move |_| start(profile.clone(), key, String::new(), Some(device), status));
    poll(status, None, open, Some(yes));
    w.on_close(|_| ui::quit());
}
#[derive(Clone, Copy)]
struct Form {
    kind: ui::ComboBox,
    model: ui::TextField,
    port: ui::TextField,
    key: ui::TextField,
    suggest: ui::Checkbox,
}
impl Form {
    fn provider(&self) -> Provider {
        match self.kind.selected_index() {
            Some(1) => Provider::Local,
            Some(2) => Provider::OpenAI,
            Some(3) => Provider::Claude,
            _ => Provider::Native,
        }
    }
    fn profile(&self) -> Result<Profile> {
        let provider = self.provider();
        let port = if provider == Provider::Local {
            value(&self.port)
                .parse::<u16>()
                .map_err(|_| "Port prüfen")?
        } else {
            11434
        };
        Profile::new(
            provider,
            &value(&self.model),
            port,
            self.suggest.get_state() != 0,
        )
    }
    fn refresh(&self, hint: ui::Label) {
        let provider = self.provider();
        self.key.set_visible(provider.cloud_host().is_some());
        self.port.set_visible(provider == Provider::Local);
        self.key.set_text("");
        hint.set_text(match provider {
            Provider::Native => {
                "GGUF-Datei auf diesem Rechner. Das Beispielmodell ergänzt englische Geschichten."
            }
            Provider::Local => "Lokaler Dienst auf 127.0.0.1, kompatibel mit /v1/chat/completions.",
            Provider::OpenAI => {
                "Anfragen gehen an api.openai.com. Der Schlüssel bleibt in dieser Sitzung."
            }
            Provider::Claude => {
                "Anfragen gehen an api.anthropic.com. Der Schlüssel bleibt in dieser Sitzung."
            }
        });
    }
}
fn assistant(p: Profile, devices: alloc::vec::Vec<Device>) {
    let win = ui::Window::new_with_flags("Assistant", -1, -1, 658, 590, ui::WIN_FLAG_NOT_RESIZABLE);
    label(&win, "Modell", 22, 13, 300, 19);
    let kind = ui::ComboBox::new();
    kind.set_items("GGUF auf diesem Gerät|Lokaler Dienst|OpenAI|Claude");
    kind.set_selected_index(Some(match p.provider {
        Provider::Native => 0,
        Provider::Local => 1,
        Provider::OpenAI => 2,
        Provider::Claude => 3,
    }));
    place(&win, &kind, 22, 47, 194, 32);
    let model = field(&win, &p.model, 226, 47, 410);
    model.set_placeholder("Modellname oder Pfad zur GGUF-Datei");
    let hint = label(&win, "", 22, 84, 618, 13);
    let key = field(&win, "", 22, 112, 372);
    key.set_password_mode(true);
    key.set_placeholder("API-Schlüssel für diese Sitzung");
    let port = field(&win, &p.port.to_string(), 22, 112, 110);
    port.set_placeholder("Port");
    let suggest = ui::Checkbox::new("Bei fehlenden Treibern einen Entwurf anbieten");
    suggest.set_state(p.suggestions as u32);
    place(&win, &suggest, 22, 149, 406, 30);
    let save = button(&win, "Profil speichern", 480, 145, 156);
    let form = Form {
        kind,
        model,
        port,
        key,
        suggest,
    };
    form.refresh(hint);
    kind.on_selection_changed(move |_| {
        form.refresh(hint);
        model.set_text(if form.provider() == p.provider {
            &p.model
        } else if form.provider() == Provider::Native {
            DEMO
        } else {
            ""
        });
    });
    label(&win, "Eingabe", 22, 189, 180, 18);
    let prompt = field(&win, "Once upon a time", 22, 222, 482);
    prompt.set_max_length(2048);
    let ask = button(&win, "Senden", 514, 222, 122);
    let output = ui::TextArea::new();
    output.set_read_only(true);
    output.set_font_size(OUTPUT_FONT as u32);
    place(&win, &output, 22, 266, OUTPUT_WIDTH, 180);
    let status = label(
        &win,
        if process::get_capabilities() & (1 << 10) == 0 {
            "Für die Geräteübersicht fehlt die Systemberechtigung."
        } else {
            ""
        },
        22,
        453,
        610,
        13,
    );
    let open = button(&win, "Entwurf öffnen", 480, 520, 156);
    open.set_visible(false);
    let draft = button(&win, "Entwurf …", 480, 520, 156);
    let choose = ui::ComboBox::new();
    let descriptions = devices
        .iter()
        .map(|d| d.description())
        .collect::<alloc::vec::Vec<_>>()
        .join("|");
    choose.set_items(&descriptions);
    choose.set_selected_index(Some(0));
    place(&win, &choose, 22, 520, 448, 32);
    let missing = !devices.is_empty();
    label(
        &win,
        if missing {
            "Geräte ohne passenden Treiber"
        } else {
            "Keine offenen Treiberanfragen"
        },
        22,
        484,
        555,
        16,
    );
    choose.set_visible(missing);
    draft.set_visible(missing);
    save.on_click(move |_| {
        match form.profile().and_then(|p| {
            p.save()?;
            Ok(p.suggestions)
        }) {
            Ok(true) => status.set_text("Gespeichert. Hinweise erscheinen nach der Anmeldung."),
            Ok(false) if suggest.get_state() != 0 => {
                suggest.set_state(0);
                status.set_text("Gespeichert. Für Treiberentwürfe bitte ein Code-Modell wählen.")
            }
            Ok(false) => status.set_text("Gespeichert. Treiberhinweise sind ausgeschaltet."),
            Err(e) => status.set_text(e),
        }
    });
    ask.on_click(move |_| match form.profile() {
        Ok(p) => start(p, key, value(&prompt), None, status),
        Err(e) => status.set_text(e),
    });
    draft.on_click(move |_| {
        let Some(&d) = devices.get(choose.selected_index().unwrap_or(0) as usize) else {
            return;
        };
        if d.has_draft() {
            if let Ok(path) = d.path() {
                process::launch_app("/Applications/Notepad.app", &format!("Notepad {path}"));
            }
            return;
        }
        match form.profile() {
            Ok(p) => {
                if p.provider == Provider::Native && p.model == DEMO {
                    status.set_text("Bitte zuerst ein Code-Modell auswählen.");
                    return;
                }
                if app().confirm.as_ref() != Some(&(d, p.encode())) {
                    app().confirm = Some((d, p.encode()));
                    draft.set_text("Erstellen");
                    status.set_text(&format!(
                        "PCI {} an {} übergeben? Es wird nur eine Textdatei erstellt.",
                        d.id(),
                        p.provider.cloud_host().unwrap_or("lokales Modell")
                    ));
                } else {
                    app().confirm = None;
                    draft.set_text("Entwurf …");
                    start(p, key, String::new(), Some(d), status);
                }
            }
            Err(e) => status.set_text(e),
        }
    });
    poll(status, Some(output), open, Some(draft));
    win.on_close(|_| ui::quit());
}
fn main() {
    let mut args = [0; 512];
    let check = process::args(&mut args) == "--devices";
    let p = Profile::load().unwrap_or_default();
    if check && !p.suggestions {
        return;
    }
    let devices = libai::unmatched().unwrap_or_default();
    let first = devices.iter().find(|d| !d.has_draft()).copied();
    if check && first.is_none() {
        return;
    }
    if !ui::init() {
        return;
    }
    unsafe {
        APP = Some(State {
            worker: None,
            path: None,
            confirm: None,
        });
    }
    if check {
        notice(p, first.unwrap())
    } else {
        assistant(p, devices)
    }
    ui::run();
}
