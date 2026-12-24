//! Guided Active Directory enrollment. Discovery never sends credentials.
use super::*;
use crate::domain::{self, Endpoint};

enum Action {
    Find(String),
    Join(Endpoint, String, String),
    Sync,
}
enum Done {
    Found(Endpoint),
    Joined,
    Current,
}
struct Job {
    action: Action,
    result: Option<Result<Done, &'static str>>,
}
impl Drop for Job {
    fn drop(&mut self) {
        if let Action::Join(_, _, password) = &mut self.action {
            wipe(unsafe { password.as_bytes_mut() })
        }
    }
}
static TASK: AtomicPtr<Job> = AtomicPtr::new(ptr::null_mut());
fn execute() {
    let p = TASK.swap(ptr::null_mut(), Ordering::Acquire);
    if p.is_null() {
        return;
    }
    let job = unsafe { &mut *p };
    job.result = Some(match &mut job.action {
        Action::Find(dns) => domain::discover(dns).map(Done::Found),
        Action::Join(e, user, password) => {
            let result = domain::enroll(e, user, password);
            wipe(unsafe { password.as_bytes_mut() });
            result.map(|_| Done::Joined)
        }
        Action::Sync => domain::verify().and_then(|_| {
            let tid = process::spawn("/System/bin/domain-sync", "domain-sync --once");
            if tid != 0 && tid != u32::MAX && process::waitpid(tid) == 0 {
                Ok(Done::Current)
            } else {
                Err("Policy refresh failed.")
            }
        }),
    });
    TASK.store(p, Ordering::Release);
}
struct Wizard {
    endpoint: Option<Endpoint>,
    thread: Option<process::Thread>,
    title: ui::Label,
    info: ui::Label,
    status: ui::Label,
    peer: ui::Label,
    digest: ui::Label,
    trust: ui::Checkbox,
    domain: ui::TextField,
    user: ui::TextField,
    password: ui::TextField,
    next: ui::Button,
    other: ui::Button,
    advanced: ui::Button,
}
impl Wizard {
    fn show(&mut self, e: Option<Endpoint>) {
        let joined = matches!(domain::identity(), Ok(Some((_, _, true))));
        let ready = e.is_some();
        let confirm = e.as_ref().is_some_and(|s| !s.trusted);
        self.endpoint = e;
        self.title.set_text(if joined {
            tr("Domain accounts", "Domänenkonten")
        } else {
            tr("Join a domain", "Domäne beitreten")
        });
        self.info.set_text(if joined {
            tr(
                "Add another account or refresh this computer’s policies.",
                "Konto hinzufügen oder Richtlinien für diesen Computer abrufen.",
            )
        } else {
            tr(
                "Connect to your organization’s network and enter its domain.",
                "Mit dem Firmennetz verbinden und die Domäne eingeben.",
            )
        });
        self.next.set_text(if !ready {
            tr("Continue", "Weiter")
        } else if joined {
            tr("Add account", "Hinzufügen")
        } else {
            tr("Join", "Beitreten")
        });
        self.other.set_visible(ready);
        self.other.set_text(if joined {
            tr("Sync policies", "Abgleichen")
        } else {
            tr("Back", "Zurück")
        });
        if let Some(server) = &self.endpoint {
            self.domain.set_text(&server.dns);
            self.peer
                .set_text(&format!("{}  ·  {}", server.host, server.name));
            self.digest.set_text(&format!("SHA-256  {}", server.pin));
        }
        self.trust.set_state(0);
        self.trust.set_visible(confirm);
        self.peer.set_visible(ready);
        self.digest.set_visible(confirm);
        self.status.set_text(if confirm {
            tr(
                "Confirm this certificate with IT before continuing.",
                "Zertifikat vor dem Fortfahren mit der IT abgleichen.",
            )
        } else {
            ""
        });
        self.busy(false);
    }
    fn busy(&self, yes: bool) {
        self.domain.set_enabled(!yes && self.endpoint.is_none());
        for f in [self.user, self.password] {
            f.set_enabled(!yes && self.endpoint.is_some())
        }
        for b in [self.next, self.other, self.advanced] {
            b.set_enabled(!yes)
        }
        self.trust.set_enabled(!yes);
    }
    fn start(&mut self, action: Action) {
        if self.thread.is_some() {
            return;
        }
        self.password.set_text("");
        self.status.set_text(match &action {
            Action::Find(_) => tr(
                "Finding a domain controller…",
                "Domänencontroller wird gesucht…",
            ),
            Action::Join(..) => tr(
                "Checking the account and applying policies…",
                "Konto wird geprüft und Richtlinien werden angewendet…",
            ),
            Action::Sync => tr("Refreshing policies…", "Richtlinien werden abgerufen…"),
        });
        TASK.store(
            Box::into_raw(Box::new(Job {
                action,
                result: None,
            })),
            Ordering::Release,
        );
        match process::Thread::spawn_with_stack(execute, 512 * 1024, "domain-join") {
            Ok(t) => {
                self.thread = Some(t);
                self.busy(true)
            }
            Err(_) => {
                unsafe { drop(Box::from_raw(TASK.swap(ptr::null_mut(), Ordering::Acquire))) };
                self.status
                    .set_text(tr("Cannot start worker.", "Dienst nicht verfügbar."))
            }
        }
    }
    fn poll(&mut self) {
        if self.thread.as_mut().and_then(|t| t.try_join()).is_none() {
            return;
        }
        self.thread = None;
        self.busy(false);
        let p = TASK.swap(ptr::null_mut(), Ordering::Acquire);
        let result = if p.is_null() {
            None
        } else {
            unsafe { Box::from_raw(p) }.result.take()
        };
        match result {
            Some(Ok(Done::Found(e))) => self.show(Some(e)),
            Some(Ok(Done::Joined)) => {
                self.show(domain::endpoint().ok().flatten());
                self.user.set_text("");
                self.status.set_text(tr(
                    "Account ready. Sign out to use your domain account.",
                    "Konto eingerichtet. Zur Domänenanmeldung bitte abmelden.",
                ));
            }
            Some(Ok(Done::Current)) => self
                .status
                .set_text(tr("Policies are up to date.", "Richtlinien sind aktuell.")),
            Some(Err(e)) => self.status.set_text(anyos_std::i18n::t(e)),
            None => self
                .status
                .set_text(tr("Check interrupted.", "Prüfung unterbrochen.")),
        }
    }
}
pub fn run(first: bool) {
    let win = ui::Window::new_with_flags(
        "Active Directory",
        -1,
        -1,
        656,
        430,
        ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MAXIMIZE,
    );
    let title = label("", 28, 18, 600, 22);
    let info = label("", 28, 54, 600, 14);
    win.add(&title);
    win.add(&info);
    let card = ui::Card::new();
    card.set_position(28, 92);
    card.set_size(600, 152);
    card.set_color(ui::theme::colors().card_bg);
    win.add(&card);
    let domain = field(&card, tr("Domain", "Domäne"), "example.org", 14, 253);
    let user = field(
        &card,
        tr("Username", "Benutzername"),
        tr("Name or email address", "Name oder E-Mail-Adresse"),
        60,
        31,
    );
    let password = field(
        &card,
        tr("Password", "Passwort"),
        tr("Domain password", "Domänenpasswort"),
        106,
        128,
    );
    password.set_password_mode(true);
    let peer = label("", 32, 250, 592, 14);
    let digest = label("", 32, 274, 592, 12);
    let trust = ui::Checkbox::new(tr(
        "Trust this server certificate",
        "Diesem Serverzertifikat vertrauen",
    ));
    trust.set_position(32, 301);
    trust.set_size(590, 26);
    let status = label("", 30, 334, 598, 13);
    win.add(&peer);
    win.add(&digest);
    win.add(&trust);
    win.add(&status);
    let advanced = button(tr("Advanced…", "Erweitert…"), 28, 376, 146);
    let other = button("", 304, 376, 148);
    let next = button("", 468, 376, 160);
    win.add(&advanced);
    win.add(&other);
    win.add(&next);
    let mut wizard = Wizard {
        endpoint: None,
        thread: None,
        title,
        info,
        status,
        peer,
        digest,
        trust,
        domain,
        user,
        password,
        next,
        other,
        advanced,
    };
    match domain::endpoint() {
        Ok(e) => wizard.show(e),
        Err(e) => {
            wizard.show(None);
            next.set_enabled(false);
            status.set_text(e)
        }
    }
    let state = Rc::new(RefCell::new(wizard));
    advanced.on_click(|_| {
        process::launch_app(
            "/Applications/Settings.app",
            "settings --directory-advanced",
        );
    });
    let s = state.clone();
    other.on_click(move |_| {
        let mut w = s.borrow_mut();
        if matches!(domain::identity(), Ok(Some(_))) {
            w.start(Action::Sync)
        } else {
            password.set_text("");
            w.show(None)
        }
    });
    let s = state.clone();
    next.on_click(move |_| {
        let mut w = s.borrow_mut();
        if let Some(e) = w.endpoint.clone() {
            if !e.trusted && trust.get_state() == 0 {
                status.set_text(tr(
                    "Verify the server certificate first.",
                    "Zuerst das Serverzertifikat prüfen.",
                ));
                return;
            }
            w.start(Action::Join(e, read(user), read(password)));
        } else {
            w.start(Action::Find(read(domain)))
        }
    });
    let s = state.clone();
    ui::set_timer(150, move || s.borrow_mut().poll());
    win.on_close_request(move |_| {
        if state.borrow().thread.is_none() {
            password.set_text("");
            ui::quit()
        }
    });
    if first {
        anyos_std::fs::unlink("/System/users/directory-setup");
    }
    ui::run();
}
