#![no_std]
#![no_main]
anyos_std::entry!(main);
mod store;
use alloc::{format, string::String, vec::Vec};
use libanyui_client as ui;
use libentra::Provider;
use store::{valid_email, Entry, Store};
use ui::Widget;
fn load() -> Option<Store> {
    Store::parse(&libaccounts::call(2, b"read").ok()?)
}
fn save(s: &Store) -> Option<()> {
    let raw = s.encode();
    Store::parse(&raw)?;
    libaccounts::call(2, raw.as_bytes()).ok().map(|_| ())
}
fn handle(data: &[u8]) -> Option<String> {
    let (&service, id) = data.split_first()?;
    let mut s = load()?;
    if id.is_empty() {
        return s.list(service);
    }
    let id = core::str::from_utf8(id).ok()?;
    let provider = match service {
        1 => Provider::MicrosoftGraph,
        2 => Provider::MicrosoftCalendar,
        4 => Provider::MicrosoftContacts,
        _ => return None,
    };
    let e = s.find(service, id)?;
    if !libhttp_client::init() {
        return None;
    }
    let (access, refresh) = libentra::service_token(provider, &e.refresh).ok()?;
    if refresh != e.refresh {
        e.refresh = refresh;
        save(&s)?
    }
    // A concurrent permission change must take effect before delivery.
    load()?.find(service, id)?;
    Some(access)
}
fn tx(w: &impl Widget) -> String {
    let mut buf = [0u8; 2048];
    let n = ui::Control::from_id(w.id()).get_text(&mut buf) as usize;
    String::from(core::str::from_utf8(&buf[..n.min(buf.len())]).unwrap_or(""))
}

fn label(win: &ui::Window, s: &str, x: i32, y: i32, w: u32) -> ui::Label {
    let l = ui::Label::new(s);
    l.set_position(x, y);
    l.set_size(w, 18);
    l.set_font_size(12);
    l.set_text_color(ui::theme::colors().text_secondary);
    win.add(&l);
    l
}

fn field(win: &ui::Window, x: i32, y: i32, w: u32) -> ui::TextField {
    let f = ui::TextField::new();
    f.set_position(x, y);
    f.set_size(w, 28);
    win.add(&f);
    f
}

fn button(win: &ui::Window, s: &str, x: i32, y: i32, w: u32) -> ui::Button {
    let b = ui::Button::new(s);
    b.set_position(x, y);
    b.set_size(w, 30);
    win.add(&b);
    b
}

struct Panel {
    select: ui::DropDown,
    email: ui::TextField,
    checks: [ui::Checkbox; 3],
    status: ui::Label,
    apply: ui::Button,
    remove: ui::Button,
    entries: Vec<(String, String, u8)>,
    pending: Option<(String, u8)>,
    confirm: bool,
}
static mut PANEL: Option<Panel> = None;
fn panel() -> &'static mut Panel {
    unsafe { PANEL.as_mut().unwrap() }
}
impl Panel {
    fn selection(&self) -> Option<&(String, String, u8)> {
        self.entries
            .get((self.select.selected_index() as usize).wrapping_sub(1))
    }
    fn show(&mut self) {
        let selected = self.selection();
        let mask = selected.map_or(7, |e| e.2);
        self.email.set_text(selected.map_or("", |e| e.1.as_str()));
        self.email.set_enabled(selected.is_none());
        self.remove.set_enabled(selected.is_some());
        self.apply.set_text(if selected.is_some() {
            anyos_std::i18n::t("Save changes")
        } else {
            anyos_std::i18n::t("Sign in")
        });
        for (i, c) in self.checks.iter().enumerate() {
            ui::Control::from_id(c.id()).set_state(((mask >> i) & 1) as u32);
        }
        self.status
            .set_text(anyos_std::i18n::t("Only selected apps can access this account."));
        self.confirm = false;
        self.remove.set_text(anyos_std::i18n::t("Remove"));
    }
    fn reload(&mut self, focus: &str) {
        let Some(s) = load() else {
            self.status
                .set_text(anyos_std::i18n::t("Internet Accounts is unavailable. Try again later."));
            self.apply.set_enabled(false);
            self.remove.set_enabled(false);
            return;
        };
        self.entries = s
            .entries
            .into_iter()
            .map(|e| (e.id, e.email, e.enabled))
            .collect();
        let mut items = String::from("Add Microsoft 365 account");
        let mut idx = 0;
        for (i, (_, mail, _)) in self.entries.iter().enumerate() {
            items.push('|');
            items.push_str(mail);
            if focus == mail {
                idx = i + 1
            }
        }
        self.select.set_items(&items);
        self.select.set_selected_index(idx as u32);
        self.show()
    }
    fn submit(&mut self) {
        if self.pending.is_some() {
            return;
        }
        let email = String::from(tx(&self.email).trim());
        let mut mask = 0u8;
        for (i, c) in self.checks.iter().enumerate() {
            if ui::Control::from_id(c.id()).get_state() != 0 {
                mask |= 1 << i
            }
        }
        if !valid_email(&email) {
            self.status.set_text(anyos_std::i18n::t("Enter a valid email address."));
            return;
        }
        if mask == 0 {
            self.status
                .set_text(anyos_std::i18n::t("Select a service or remove this account."));
            return;
        }
        if let Some((_, _, prior)) = self.selection() {
            if mask & !prior == 0 {
                self.commit(email, mask, None);
                return;
            }
        } else if self
            .entries
            .iter()
            .any(|e| e.1.eq_ignore_ascii_case(&email))
        {
            self.status
                .set_text(anyos_std::i18n::t("Already connected. Select the account above."));
            return;
        }
        let provider = Provider::MicrosoftServices {
            mail: mask & 1 != 0,
            calendar: mask & 2 != 0,
            contacts: mask & 4 != 0,
        };
        if !libentra::is_configured(provider) {
            self.status
                .set_text(anyos_std::i18n::t("Microsoft sign-in needs an Entra application ID."));
            return;
        }
        if libentra::start_login(provider, &email).is_err() {
            self.status.set_text(anyos_std::i18n::t("Could not start Microsoft sign-in."));
            return;
        }
        self.pending = Some((email, mask));
        self.busy(true);
        self.status
            .set_text(anyos_std::i18n::t("Finish signing in through your browser."));
    }
    fn busy(&self, b: bool) {
        self.select.set_enabled(!b);
        self.apply.set_enabled(!b);
        self.remove.set_enabled(!b && self.selection().is_some());
        self.email.set_enabled(!b && self.selection().is_none());
        for c in &self.checks {
            c.set_enabled(!b)
        }
    }
    fn commit(&mut self, email: String, mask: u8, refresh: Option<String>) {
        self.status
            .set_text(anyos_std::i18n::t("Account changed or storage unavailable. Try again."));
        let Some(mut s) = load() else { return };
        if let Some((id, _, prior)) = self.selection() {
            let Some(e) = s
                .entries
                .iter_mut()
                .find(|e| e.id == *id && e.enabled == *prior)
            else {
                return;
            };
            if mask == 0 {
                s.entries.retain(|e| e.id != *id)
            } else {
                e.enabled = mask;
                if let Some(r) = refresh {
                    e.refresh = r
                }
            }
        } else {
            let mut bytes = [0; 16];
            if !anyos_std::sys::random_strong(&mut bytes) {
                return;
            }
            let id = bytes.iter().map(|b| format!("{b:02x}")).collect();
            let Some(refresh) = refresh else { return };
            s.entries.push(Entry {
                id,
                email: email.clone(),
                enabled: mask,
                refresh,
            });
        }
        if save(&s).is_some() {
            self.reload(&email);
            self.status.set_text(if mask == 0 {
                anyos_std::i18n::t("Account removed from this device.")
            } else {
                anyos_std::i18n::t("Account saved.")
            });
        }
    }
}
fn main() {
    let mut args = [0u8; anyos_std::process::ARGS_MAX];
    if anyos_std::process::args(&mut args).trim() == "--broker" {
        let mut buf = [0; 64];
        libaccounts::serve(&mut buf, |_, data| handle(data));
        return;
    }
    if !ui::init() || !libhttp_client::init() {
        return;
    }
    anyos_std::i18n::init();
    let win = ui::Window::new(anyos_std::i18n::t("Internet Accounts"), -1, -1, 484, 370);
    let title = label(&win, "Microsoft 365", 26, 20, 400);
    title.set_size(400, 29);
    title.set_font_size(21);
    title.set_text_color(ui::theme::colors().text);
    let select = ui::DropDown::new(anyos_std::i18n::t("Add Microsoft 365 account"));
    select.set_position(26, 64);
    select.set_size(432, 30);
    win.add(&select);
    let email = field(&win, 26, 108, 432);
    email.set_placeholder(anyos_std::i18n::t("Email address"));
    label(&win, anyos_std::i18n::t("Use this account with"), 26, 161, 420);
    let checks = [
        ui::Checkbox::new(anyos_std::i18n::t("Mail")),
        ui::Checkbox::new(anyos_std::i18n::t("Calendar")),
        ui::Checkbox::new(anyos_std::i18n::t("Contacts")),
    ];
    for (i, c) in checks.iter().enumerate() {
        c.set_position(26 + 143 * i as i32, 191);
        c.set_size(135, 30);
        win.add(c)
    }
    let status = label(&win, "", 26, 247, 432);
    status.set_size(432, 36);
    let remove = button(&win, anyos_std::i18n::t("Remove"), 26, 310, 148);
    let apply = button(&win, anyos_std::i18n::t("Sign in"), 308, 310, 150);
    unsafe {
        PANEL = Some(Panel {
            select,
            email,
            checks,
            status,
            apply,
            remove,
            entries: Vec::new(),
            pending: None,
            confirm: false,
        })
    }
    panel().reload("");
    panel().select.on_selection_changed(|_| panel().show());
    panel().apply.on_click(|_| panel().submit());
    panel().remove.on_click(|_| {
        let p = panel();
        if p.confirm {
            p.commit(String::new(), 0, None)
        } else {
            p.confirm = true;
            p.remove.set_text(anyos_std::i18n::t("Confirm removal"));
            p.status
                .set_text(anyos_std::i18n::t("Disconnect all three apps on this device?"));
        }
    });
    ui::set_timer(250, || {
        let p = panel();
        match libentra::poll() {
            libentra::Poll::Done(g) => {
                p.busy(false);
                if let Some((email, mask)) = p.pending.take() {
                    if email == g.email {
                        p.commit(email, mask, Some(g.refresh))
                    }
                }
            }
            libentra::Poll::Failed(_) => {
                p.pending = None;
                p.busy(false);
                p.status.set_text(anyos_std::i18n::t("Sign-in failed. Please try again."));
            }
            _ => {}
        }
    });
    win.on_close(|_| {
        libentra::cancel_login();
        ui::quit()
    });
    ui::run()
}
