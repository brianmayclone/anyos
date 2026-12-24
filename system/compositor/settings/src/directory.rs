//! Settings > Profile. Only the local administrator can manage directory accounts.
use alloc::{boxed::Box, format, rc::Rc, string::String, vec::Vec};
use anyos_std::{process, users};
use core::{
    cell::RefCell,
    ptr,
    sync::atomic::{AtomicPtr, Ordering},
};
use libanyui_client as ui;
use ui::Widget;
#[path = "machine.rs"]
pub mod machine;

#[allow(dead_code)]
mod syntax {
    use alloc::{vec, vec::Vec};
    include!("../../../../libs/stdlib/src/directory_profile.rs");
}

fn tr(en: &'static str, de: &'static str) -> &'static str {
    if anyos_std::i18n::lang() == "de" {
        de
    } else {
        en
    }
}

fn label(s: &str, x: i32, y: i32, w: u32, size: u32) -> ui::Label {
    let l = ui::Label::new(s);
    l.set_position(x, y);
    l.set_size(w, size + 12);
    l.set_font_size(size);
    l.set_color(0);
    if size > 15 {
        l.set_font(1);
    }
    l.set_text_color(ui::theme::colors().text);
    l
}
fn describe_rights(suffix: &str) -> String {
    let count = |key: &str| {
        suffix
            .split('|')
            .find_map(|s| s.strip_prefix(key))
            .map(|s| format!("{}", s.split(',').filter(|v| !v.is_empty()).count()))
            .unwrap_or_else(|| String::from("–"))
    };
    format!(
        "{} {}   ·   {} {}",
        tr("Allow", "Zulassen"),
        count("allow="),
        tr("Deny", "Sperren"),
        count("deny=")
    )
}
fn button(s: &str, x: i32, y: i32, w: u32) -> ui::Button {
    let b = ui::Button::new(s);
    b.set_size(w, 32);
    b.set_position(x, y);
    b
}
fn field(v: &ui::Card, title: &str, hint: &str, y: i32, limit: u32) -> ui::TextField {
    v.add(&label(title, 18, y + 3, 156, 13));
    let f = ui::TextField::new();
    f.set_position(178, y);
    f.set_size(404, 32);
    f.set_placeholder(hint);
    f.set_max_length(limit);
    v.add(&f);
    f
}
fn read(f: ui::TextField) -> String {
    let mut b = [0; 4098];
    let n = f.get_text(&mut b) as usize;
    let s = b
        .get(..n)
        .and_then(|b| core::str::from_utf8(b).ok())
        .unwrap_or("");
    let out = String::from(s);
    wipe(&mut b);
    out
}
fn wipe(bytes: &mut [u8]) {
    for b in bytes {
        unsafe { ptr::write_volatile(b, 0) }
    }
}
struct Request {
    host: String,
    domain: String,
    guid: String,
    user: String,
    password: String,
    result: Option<Result<(u32, String), &'static str>>,
}
impl Drop for Request {
    fn drop(&mut self) {
        wipe(unsafe { self.password.as_bytes_mut() });
    }
}
// One worker per Settings process. Ownership transfers through this slot.
static JOB: AtomicPtr<Request> = AtomicPtr::new(ptr::null_mut());
fn work() {
    let p = JOB.swap(ptr::null_mut(), Ordering::Acquire);
    if p.is_null() {
        return;
    }
    let r = unsafe { &mut *p };
    r.result = Some(crate::sysvol::fetch(
        &r.host,
        &r.domain,
        &r.guid,
        &r.user,
        &r.password,
    ));
    wipe(unsafe { r.password.as_bytes_mut() });
    JOB.store(p, Ordering::Release);
}
struct Form {
    selector: ui::ComboBox,
    backend: ui::ComboBox,
    fields: [ui::TextField; 6],
    group_field: ui::TextField,
    hours: ui::Checkbox,
    status: ui::Label,
    summary: ui::Label,
    save: ui::Button,
    disable: ui::Button,
    switch: ui::Button,
    fetch: ui::Button,
    confirm: ui::Checkbox,
    domain: ui::TextField,
    guid: ui::TextField,
    user: ui::TextField,
    password: ui::TextField,
    ids: Vec<u16>,
    uid: u16,
    suffix: String,
    pending: Option<[String; 4]>,
    import: ui::Button,
    confirm_disable: bool,
    thread: Option<process::Thread>,
}
impl Form {
    fn report(&self, msg: &str, ok: bool) {
        self.status.set_text_color(ui::theme::colors().text);
        self.status.set_mark(if ok { ui::Mark::Success } else { ui::Mark::Error });
        self.status.set_text(msg);
    }
    fn list(&mut self, uid: u16) {
        let mut raw = [0; 4096];
        let n = users::listusers(&mut raw) as usize;
        let mut items = String::from(tr("Add account", "Konto hinzufügen"));
        self.ids.clear();
        self.ids.push(0);
        for line in raw
            .get(..n)
            .and_then(|b| core::str::from_utf8(b).ok())
            .unwrap_or("")
            .lines()
        {
            let mut fields = line.split(':');
            let Some(id) = fields.next().and_then(|s| s.parse::<u16>().ok()) else {
                continue;
            };
            if users::directory_domain(id, &mut [0; 16]).is_some() {
                items.push('|');
                items.push_str(fields.next().unwrap_or("?"));
                self.ids.push(id);
            }
        }
        self.selector.set_items(&items);
        let idx = self.ids.iter().position(|&i| i == uid).unwrap_or(0);
        self.selector.set_selected_index(Some(idx as u32));
        self.load(idx);
    }
    fn load(&mut self, index: usize) {
        let Some(&id) = self.ids.get(index) else {
            return;
        };
        self.uid = id;
        self.suffix.clear();
        self.pending = None;
        self.import.set_visible(id == 0);
        self.confirm_disable = false;
        self.status.set_text("");
        self.confirm.set_state(0);
        for f in self.fields.iter().chain([
            &self.group_field,
            &self.guid,
            &self.user,
            &self.password,
            &self.domain,
        ]) {
            f.set_text("");
        }
        self.backend.set_selected_index(Some(0));
        self.hours.set_state(0);
        self.disable.set_text(tr("Disable", "Deaktivieren"));
        let disabled = id != 0 && !process::is_directory_user(id);
        self.disable.set_visible(id != 0 && !disabled);
        self.save.set_text(if disabled {
            tr("Reactivate", "Reaktivieren")
        } else {
            tr("Save", "Sichern")
        });
        self.backend.set_enabled(id == 0);
        self.fields[0].set_read_only(id != 0);
        self.fields[1].set_read_only(id != 0);
        self.fields[5].set_read_only(id != 0);
        self.save.set_enabled(true);
        self.summary.set_text(tr(
            "No imported console rights",
            "Keine importierten Anmelderechte",
        ));
        if id == 0 {
            return;
        }
        let mut b = [0; 4096];
        let profile = if disabled {
            users::disabled_directory_profile(id, &mut b)
        } else {
            process::directory_profile(id, &mut b)
        };
        let fields: Vec<_> = profile.unwrap_or("").trim_end().split('|').collect();
        if fields.len() < 7 {
            self.save.set_enabled(false);
            self.report(
                tr(
                    "Cannot verify this profile.",
                    "Profilprüfung fehlgeschlagen.",
                ),
                false,
            );
            return;
        }
        let mut name = [0; 16];
        let domain = users::directory_domain(id, &mut name).unwrap_or("");
        self.fill(&fields, domain);
    }
    fn fill(&mut self, fields: &[&str], domain: &str) {
        self.backend
            .set_selected_index(Some((fields[0] == "ldap") as u32));
        self.fields[1].set_text(domain);
        for (i, j) in [(0, 3), (2, 1), (3, 2), (4, 4), (5, 5)] {
            self.fields[i].set_text(fields[j]);
        }
        self.group_field.set_text(if fields[6] == "@tokenGroups" {
            ""
        } else {
            fields[6]
        });
        self.domain
            .set_text(fields[3].split_once('@').map(|x| x.1).unwrap_or(""));
        for &opt in &fields[7..] {
            if opt == "logonHours" {
                self.hours.set_state(1);
            } else {
                self.suffix.push('|');
                self.suffix.push_str(opt);
            }
        }
        if !self.suffix.is_empty() {
            self.summary.set_text(&describe_rights(&self.suffix));
        }
    }
    fn import_file(&mut self, path: &str) -> Option<()> {
        let mut st = [0; 7];
        if anyos_std::fs::stat(path, &mut st) != 0 || st[1] > 4096 || st[2] & 1 != 0 {
            return None;
        }
        let data = anyos_std::fs::read_to_string(path).ok()?;
        let fields: Vec<_> = data.trim_end_matches('\n').split('|').collect();
        let upn = *fields.get(3)?;
        syntax::Profile::parse(&data, upn)?;
        if upn.len() > 31 || fields[4].len() > 1024 || fields[6].len() > 1024 {
            return None;
        }
        let suggestion = upn
            .split_once('@')?
            .1
            .split('.')
            .next()?
            .to_ascii_uppercase();
        self.load(0);
        self.fill(
            &fields,
            if suggestion.len() <= 15 {
                &suggestion
            } else {
                ""
            },
        );
        self.report(
            tr(
                "Verify the server, NetBIOS name and rights before saving.",
                "Server, NetBIOS-Name und Rechte vor dem Sichern prüfen.",
            ),
            true,
        );
        Some(())
    }
    fn save(&mut self) {
        if let Some([host, domain, guid, upn]) = &self.pending {
            if host != &read(self.fields[2])
                || domain != &read(self.domain)
                || guid != &read(self.guid)
                || upn != &read(self.fields[0])
            {
                self.report(
                    tr(
                        "Source or account changed. Read SYSVOL again.",
                        "Quelle oder Konto geändert. SYSVOL erneut abrufen.",
                    ),
                    false,
                );
                return;
            }
        }
        let [upn, netbios, host, pin, dn, id] = self.fields.map(read);
        let ad = self.backend.selected_index() == Some(0);
        let mut group = read(self.group_field);
        if ad && group.is_empty() {
            group = String::from("@tokenGroups");
        }
        if [&upn, &netbios, &host, &pin, &dn, &id, &group]
            .iter()
            .any(|x| {
                x.trim().is_empty()
                    || x.trim() != x.as_str()
                    || x.contains('|')
                    || x.chars().any(char::is_control)
            })
        {
            self.report(
                tr("Check all account fields.", "Alle Kontofelder prüfen."),
                false,
            );
            return;
        }
        if !ad && (self.hours.get_state() != 0 || !self.suffix.is_empty()) {
            self.report(
                tr("Policies require AD.", "Richtlinien erfordern AD."),
                false,
            );
            return;
        }
        let mut profile = format!(
            "{}|{}|{}|{}|{}|{}|{}",
            if ad { "ad" } else { "ldap" },
            host,
            pin,
            upn,
            dn,
            id,
            group
        );
        if self.hours.get_state() != 0 {
            profile.push_str("|logonHours");
        }
        profile.push_str(&self.suffix);
        if profile.len() > 4096 || pin.len() != 64 || !pin.bytes().all(|b| b.is_ascii_hexdigit()) {
            self.report(
                tr(
                    "Check SHA-256 and profile size.",
                    "SHA-256 und Profilgröße prüfen.",
                ),
                false,
            );
            return;
        }
        if syntax::Profile::parse(&profile, &upn).is_none() {
            self.report(
                tr(
                    "Check the server, account, object ID and group DN.",
                    "Server, Konto, Objekt-ID und Gruppen-DN prüfen.",
                ),
                false,
            );
            return;
        }
        let id = users::configure_directory(self.uid, &netbios.to_ascii_uppercase(), &profile);
        if id == u32::MAX {
            self.report(
                tr(
                    "Not saved. Check identity and storage.",
                    "Nicht gesichert. Identität und Speicher prüfen.",
                ),
                false,
            );
            return;
        }
        self.list(id as u16);
        self.report(
            tr(
                "Saved. Sign out to test login.",
                "Gesichert. Zum Testen abmelden.",
            ),
            true,
        );
    }
    fn busy(&self, yes: bool) {
        for b in [self.fetch, self.switch, self.save, self.disable] {
            b.set_enabled(!yes);
        }
        self.save.set_enabled(false);
        for f in [self.domain, self.guid, self.user, self.password] {
            f.set_enabled(!yes);
        }
    }
    fn fetch(&mut self) {
        if self.thread.is_some()
            || self.confirm.get_state() == 0
            || self.backend.selected_index() != Some(0)
        {
            self.report(
                tr(
                    "Select AD and confirm the source.",
                    "AD auswählen und Quelle bestätigen.",
                ),
                false,
            );
            return;
        }
        let r = Box::new(Request {
            host: read(self.fields[2]),
            domain: read(self.domain),
            guid: read(self.guid),
            user: read(self.user),
            password: read(self.password),
            result: None,
        });
        self.password.set_text("");
        self.confirm.set_state(0);
        JOB.store(Box::into_raw(r), Ordering::Release);
        match process::Thread::spawn_with_stack(work, 512 * 1024, "sysvol") {
            Ok(t) => {
                self.thread = Some(t);
                self.busy(true);
                self.report(tr("Reading SYSVOL…", "SYSVOL wird gelesen…"), true);
                self.status.set_mark(ui::Mark::None);
            }
            Err(_) => {
                unsafe { drop(Box::from_raw(JOB.swap(ptr::null_mut(), Ordering::Acquire))) };
                self.report(tr("Cannot start worker.", "Dienst nicht verfügbar."), false);
            }
        }
    }
    fn poll(&mut self) {
        if self.thread.as_mut().and_then(|t| t.try_join()).is_none() {
            return;
        }
        self.thread = None;
        self.busy(false);
        let p = JOB.swap(ptr::null_mut(), Ordering::Acquire);
        if p.is_null() {
            self.report(anyos_std::i18n::t("SYSVOL unavailable"), false);
            return;
        }
        let mut r = unsafe { Box::from_raw(p) };
        match r.result.take().unwrap_or(Err("SYSVOL unavailable")) {
            Ok((version, suffix)) => {
                self.pending = Some([
                    r.host.clone(),
                    r.domain.clone(),
                    r.guid.clone(),
                    read(self.fields[0]),
                ]);
                self.suffix = suffix;
                self.summary.set_text(&format!(
                    "GPT {}   ·   {}",
                    version,
                    describe_rights(&self.suffix)
                ));
                self.report(
                    tr("Review and save the account.", "Konto prüfen und sichern."),
                    true,
                );
            }
            Err(msg) => self.report(anyos_std::i18n::t(msg), false),
        }
    }
}

pub fn run() {
    let win = ui::Window::new_with_flags(
        tr("Directory accounts", "Domänenkonten"),
        -1,
        -1,
        656,
        548,
        ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MAXIMIZE,
    );
    let tc = ui::theme::colors();
    win.add(&label("AD / LDAP", 28, 16, 268, 22));
    let selector = ui::ComboBox::new();
    selector.set_position(308, 18);
    selector.set_size(320, 32);
    selector.set_editable(false);
    win.add(&selector);
    let account = ui::Card::new();
    let policy = ui::Card::new();
    for card in [&account, &policy] {
        card.set_position(28, 66);
        card.set_size(600, 384);
        card.set_color(tc.card_bg);
        win.add(card);
    }
    policy.set_visible(false);
    let backend = ui::ComboBox::new();
    backend.set_items("Active Directory|LDAP");
    backend.set_editable(false);
    backend.set_position(178, 14);
    backend.set_size(192, 32);
    account.add(&label(tr("Directory", "Verzeichnis"), 18, 17, 150, 13));
    account.add(&backend);
    let hours = ui::Checkbox::new(tr("Check sign-in hours", "Anmeldezeiten prüfen"));
    hours.set_position(384, 16);
    hours.set_size(206, 28);
    account.add(&hours);
    let fields = [
        field(&account, tr("Account", "Konto"), "alice@lab.test", 58, 31),
        field(&account, "NetBIOS", "LAB", 102, 15),
        field(&account, "LDAPS", "dc.lab.test", 146, 253),
        field(
            &account,
            tr("Certificate SHA-256", "Zertifikat SHA-256"),
            tr(
                "Trusted leaf certificate · 64 hex digits",
                "Vertrauenswürdiges Serverzertifikat · 64 Hexzeichen",
            ),
            190,
            64,
        ),
        field(
            &account,
            tr("User DN", "Benutzer-DN"),
            "CN=Alice,OU=People,DC=lab,DC=test",
            234,
            1024,
        ),
        field(
            &account,
            "GUID / UUID",
            tr(
                "AD wire hex or LDAP entryUUID",
                "AD in Bytefolge oder LDAP entryUUID",
            ),
            278,
            36,
        ),
    ];
    let group_field = field(
        &account,
        tr("Group DN", "Gruppen-DN"),
        tr(
            "AD uses domain policy by default",
            "AD nutzt standardmäßig die Domänenrichtlinie",
        ),
        322,
        1024,
    );
    policy.add(&label(
        tr("Console sign-in rights", "Lokale Anmelderechte"),
        18,
        12,
        552,
        18,
    ));
    let info = label("", 18, 44, 564, 13);
    info.set_text_color(tc.text_secondary);
    policy.add(&info);
    let domain = field(&policy, tr("DNS domain", "DNS-Domäne"), "lab.test", 82, 253);
    let guid = field(
        &policy,
        "GPO GUID",
        "{00000000-0000-0000-0000-000000000000}",
        126,
        38,
    );
    let user = field(
        &policy,
        tr("SYSVOL account", "SYSVOL-Konto"),
        r"LAB\alice",
        170,
        512,
    );
    let password = field(
        &policy,
        tr("Password", "Passwort"),
        tr("For this request only", "Nur für diesen Abruf"),
        214,
        1024,
    );
    password.set_password_mode(true);
    let confirm = ui::Checkbox::new(tr(
        "I trust this server and have verified the selected policy.",
        "Ich vertraue dem Server und habe die ausgewählte Richtlinie geprüft.",
    ));
    confirm.set_position(18, 264);
    confirm.set_size(563, 28);
    policy.add(&confirm);
    let fetch = button(tr("Read SYSVOL", "SYSVOL abrufen"), 420, 316, 162);
    let summary = label("", 18, 319, 400, 14);
    policy.add(&summary);
    policy.add(&fetch);
    let status = label("", 30, 456, 600, 13);
    win.add(&status);
    let switch = button(tr("Group Policy…", "Gruppenrichtlinie…"), 28, 494, 180);
    let import = button(tr("Import profile…", "Profil laden…"), 238, 494, 176);
    win.add(&import);
    let disable = button("", 320, 494, 144);
    let save = button("", 478, 494, 150);
    save.set_color(tc.accent);
    for b in [switch, disable, save] {
        win.add(&b);
    }
    let mut form = Form {
        selector,
        backend,
        fields,
        group_field,
        hours,
        status,
        summary,
        save,
        disable,
        switch,
        fetch,
        confirm,
        domain,
        guid,
        user,
        password,
        ids: Vec::new(),
        uid: 0,
        suffix: String::new(),
        pending: None,
        import,
        confirm_disable: false,
        thread: None,
    };
    form.list(0);
    let state = Rc::new(RefCell::new(form));
    let s = state.clone();
    import.on_click(move |_| {
        if let Some(path) = ui::FileDialog::open_file() {
            let mut f = s.borrow_mut();
            if f.uid == 0 && f.import_file(&path).is_none() {
                f.report(
                    tr(
                        "Invalid directory profile.",
                        "Ungültiges Verzeichnisprofil.",
                    ),
                    false,
                );
            }
        }
    });
    let s = state.clone();
    selector.on_selection_changed(move |_| {
        if let Ok(mut f) = s.try_borrow_mut() {
            if let Some(i) = selector.selected_index() {
                f.load(i as usize);
            }
        }
    });
    let s = state.clone();
    let mut on_policy = false;
    switch.on_click(move |_| {
        let f = s.borrow();
        if !on_policy && (backend.selected_index() != Some(0) || read(fields[2]).is_empty()) {
            f.report(
                tr(
                    "Select AD and enter a server first.",
                    "Zuerst AD und einen Server angeben.",
                ),
                false,
            );
            return;
        }
        let source = format!(
            "{}   ·   {}",
            tr("Signed SMB", "Signiertes SMB"),
            read(fields[2])
        );
        info.set_text(&source);
        info.set_tooltip(&source);
        if read(domain).is_empty() {
            if let Some((_, dns)) = read(fields[0]).split_once('@') {
                domain.set_text(dns);
            }
        }
        password.set_text("");
        confirm.set_state(0);
        on_policy = !on_policy;
        policy.set_visible(on_policy);
        account.set_visible(!on_policy);
        selector.set_enabled(!on_policy);
        import.set_visible(!on_policy && f.uid == 0);
        save.set_enabled(!on_policy);
        if on_policy || f.pending.is_none() {
            status.set_text("");
        } else {
            status.set_text(tr(
                "Save to apply the imported rights.",
                "Zum Anwenden der Rechte sichern.",
            ));
        }
        disable.set_visible(!on_policy && f.uid != 0 && process::is_directory_user(f.uid));
        switch.set_text(if on_policy {
            tr("Back to account", "Zurück zum Konto")
        } else {
            tr("Group Policy…", "Gruppenrichtlinie…")
        });
    });
    let s = state.clone();
    save.on_click(move |_| {
        password.set_text("");
        s.borrow_mut().save()
    });
    let s = state.clone();
    disable.on_click(move |_| {
        let mut f = s.borrow_mut();
        if !f.confirm_disable {
            f.confirm_disable = true;
            disable.set_text(tr("Confirm", "Bestätigen"));
            f.report(
                tr(
                    "Block the next sign-in? Home files will be kept.",
                    "Anmeldung sperren? Persönliche Dateien bleiben erhalten.",
                ),
                false,
            );
        } else if users::disable_directory(f.uid) == 0 {
            let uid = f.uid;
            f.list(uid);
            f.report(tr("Sign-in disabled.", "Anmeldung gesperrt."), true);
        } else {
            f.report(
                tr(
                    "Could not disable account.",
                    "Konto konnte nicht gesperrt werden.",
                ),
                false,
            );
        }
    });
    let s = state.clone();
    fetch.on_click(move |_| s.borrow_mut().fetch());
    let s = state.clone();
    ui::set_timer(150, move || s.borrow_mut().poll());
    for input in [domain, guid, user] {
        input.on_text_changed(move |_| confirm.set_state(0));
    }
    win.on_close_request(move |_| {
        if state.borrow().thread.is_none() {
            password.set_text("");
            ui::quit();
        }
    });
    ui::run();
}
