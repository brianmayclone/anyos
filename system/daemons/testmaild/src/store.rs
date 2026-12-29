// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! In-memory mailbox store of the test account.

use anyos_std::{format, String, Vec};

pub const ACCOUNT_USER: &str = "test@anyos";
pub const ACCOUNT_PASS: &str = "test";

pub const F_SEEN: u32 = 1;
pub const F_ANSWERED: u32 = 2;
pub const F_FLAGGED: u32 = 4;
pub const F_DELETED: u32 = 8;
pub const F_DRAFT: u32 = 16;

pub struct Msg {
    pub uid: u32,
    pub flags: u32,
    /// Complete RFC 5322 message with CRLF line endings.
    pub data: Vec<u8>,
}

pub struct Folder {
    pub name: String,
    pub special: &'static str,
    pub uidnext: u32,
    pub msgs: Vec<Msg>,
}

pub struct Store {
    pub folders: Vec<Folder>,
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Base64 with 76-character lines (CRLF).
pub(crate) fn b64_wrapped(data: &[u8]) -> String {
    let mut out = String::new();
    let mut col = 0;
    for ch in data.chunks(3) {
        let n = (ch[0] as u32) << 16 | (*ch.get(1).unwrap_or(&0) as u32) << 8 | *ch.get(2).unwrap_or(&0) as u32;
        let q = [(n >> 18) & 63, (n >> 12) & 63, (n >> 6) & 63, n & 63];
        for (i, v) in q.iter().enumerate() {
            out.push(if i > ch.len() { '=' } else { B64[*v as usize] as char });
        }
        col += 4;
        if col >= 76 {
            out.push_str("\r\n");
            col = 0;
        }
    }
    if col > 0 {
        out.push_str("\r\n");
    }
    out
}

/// Re-wrap an unwrapped base64 string to 76-character lines.
fn wrap_existing(b64: &str) -> String {
    let mut out = String::new();
    for chunk in b64.as_bytes().chunks(76) {
        out.push_str(core::str::from_utf8(chunk).unwrap_or(""));
        out.push_str("\r\n");
    }
    out
}

struct Sample<'a> {
    from: &'a str,
    subject: &'a str,
    date: &'a str,
    msgid: &'a str,
    text: &'a str,
    html: &'a str,
    /// (content id, file name, base64 PNG)
    images: &'a [(&'a str, &'a str, &'a str)],
    attach_name: &'a str,
    attach_text: &'a str,
    /// If set, the attachment is this base64 PNG instead of `attach_text`.
    attach_png: Option<&'a str>,
}

/// multipart/mixed( multipart/related( multipart/alternative(text, html),
/// inline images ), attachment ).
fn build_sample(m: &Sample) -> Vec<u8> {
    let mut s = String::new();
    s.push_str(&format!(
        "From: {}\r\nTo: Test User <test@anyos>\r\nSubject: {}\r\nDate: {}\r\nMessage-ID: {}\r\nMIME-Version: 1.0\r\n",
        m.from, m.subject, m.date, m.msgid
    ));
    s.push_str("Content-Type: multipart/mixed; boundary=\"mix-anyos\"\r\n\r\n");
    let related = !m.images.is_empty();
    if related {
        s.push_str("--mix-anyos\r\nContent-Type: multipart/related; boundary=\"rel-anyos\"\r\n\r\n--rel-anyos\r\n");
    } else {
        s.push_str("--mix-anyos\r\n");
    }
    s.push_str("Content-Type: multipart/alternative; boundary=\"alt-anyos\"\r\n\r\n");
    s.push_str("--alt-anyos\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: 8bit\r\n\r\n");
    s.push_str(m.text);
    s.push_str("\r\n--alt-anyos\r\nContent-Type: text/html; charset=utf-8\r\nContent-Transfer-Encoding: 8bit\r\n\r\n");
    s.push_str(m.html);
    s.push_str("\r\n--alt-anyos--\r\n");
    for (cid, name, b64) in m.images.iter() {
        s.push_str(&format!(
            "--rel-anyos\r\nContent-Type: image/png; name=\"{n}\"\r\nContent-Transfer-Encoding: base64\r\nContent-ID: <{c}>\r\nContent-Disposition: inline; filename=\"{n}\"\r\n\r\n",
            n = name, c = cid
        ));
        s.push_str(&wrap_existing(b64));
    }
    if related {
        s.push_str("--rel-anyos--\r\n");
    }
    match m.attach_png {
        Some(b64) => {
            s.push_str(&format!(
                "--mix-anyos\r\nContent-Type: image/png; name=\"{n}\"\r\nContent-Transfer-Encoding: base64\r\nContent-Disposition: attachment; filename=\"{n}\"\r\n\r\n",
                n = m.attach_name
            ));
            s.push_str(&wrap_existing(b64));
        }
        None => {
            s.push_str(&format!(
                "--mix-anyos\r\nContent-Type: text/plain; charset=utf-8; name=\"{n}\"\r\nContent-Transfer-Encoding: base64\r\nContent-Disposition: attachment; filename=\"{n}\"\r\n\r\n",
                n = m.attach_name
            ));
            s.push_str(&b64_wrapped(m.attach_text.as_bytes()));
        }
    }
    s.push_str("--mix-anyos--\r\n");
    s.into_bytes()
}

fn welcome_anyos() -> Vec<u8> {
    build_sample(&Sample {
        from: "anyOS Team <willkommen@anyos>",
        subject: "Willkommen bei anyOS",
        date: "Thu, 01 Jan 2026 09:00:00 +0000",
        msgid: "<welcome-anyos@anyos>",
        text: "Willkommen bei anyOS!\r\n\r\nanyOS ist ein eigenes Betriebssystem, komplett von Grund auf entwickelt.\r\n\r\nDie Vorzüge:\r\n- Kernel in Rust: eigener 64-Bit-Kernel für x86-64 mit ARM64-Port, Multitasking und Mehrkernbetrieb (SMP)\r\n- Moderner Desktop: Fenster, Dock, Themes und ein eigenes GUI-Toolkit (anyui) mit über 40 Bedienelementen\r\n- Viele Programme: über 100 Kommandozeilen-Tools und rund 30 Apps: Editor, Browser, Mail, Paint, Taschenrechner, Video-Player …\r\n- Vollständiges Netzwerk: TCP/IP mit IPv6, TLS, DNS, DHCP sowie FTP-, HTTP-, SSH- und VNC-Server\r\n- Viele Dateisysteme: FAT, exFAT, NTFS, ISO 9660 und SMB-Freigaben\r\n- Eigener Browser: Surf mit eigener HTML-, CSS- und JavaScript-Engine\r\n- Virtualisierung: CoreVM startet andere Betriebssysteme in virtuellen Maschinen\r\n- Entwicklung an Bord: C-Compiler, Rust-Compiler (anyrc), Make, Git und Paketmanager\r\n- Sicherheit: Apps deklarieren ihre Rechte (Capabilities), Speicher-Randomisierung (ASLR), Passwort-Schlüsselbund\r\n\r\nIm Anhang findest du eine kurze Anleitung (anyos-kurzanleitung.txt).\r\n\r\nViel Spaß beim Entdecken!\r\nDein anyOS-Team\r\n",
        html: "<html><body style=\"font-family:sans-serif;color:#222\">\r\n<img src=\"cid:anyos-banner\" width=\"480\" height=\"110\" alt=\"anyOS\"><br>\r\n<h2><img src=\"cid:anyos-icon\" width=\"32\" height=\"32\" alt=\"\"> Willkommen bei anyOS!</h2>\r\n<p>anyOS ist ein <b>eigenes Betriebssystem</b>, komplett von Grund auf entwickelt.</p>\r\n<h3>Die Vorzüge</h3>\r\n<ul><li><b>Kernel in Rust</b> – eigener 64-Bit-Kernel für x86-64 mit ARM64-Port, Multitasking und Mehrkernbetrieb (SMP)</li><li><b>Moderner Desktop</b> – Fenster, Dock, Themes und ein eigenes GUI-Toolkit (anyui) mit über 40 Bedienelementen</li><li><b>Viele Programme</b> – über 100 Kommandozeilen-Tools und rund 30 Apps: Editor, Browser, Mail, Paint, Taschenrechner, Video-Player …</li><li><b>Vollständiges Netzwerk</b> – TCP/IP mit IPv6, TLS, DNS, DHCP sowie FTP-, HTTP-, SSH- und VNC-Server</li><li><b>Viele Dateisysteme</b> – FAT, exFAT, NTFS, ISO 9660 und SMB-Freigaben</li><li><b>Eigener Browser</b> – Surf mit eigener HTML-, CSS- und JavaScript-Engine</li><li><b>Virtualisierung</b> – CoreVM startet andere Betriebssysteme in virtuellen Maschinen</li><li><b>Entwicklung an Bord</b> – C-Compiler, Rust-Compiler (anyrc), Make, Git und Paketmanager</li><li><b>Sicherheit</b> – Apps deklarieren ihre Rechte (Capabilities), Speicher-Randomisierung (ASLR), Passwort-Schlüsselbund</li></ul>\r\n<p>Im Anhang findest du eine kurze Anleitung: <i>anyos-kurzanleitung.txt</i></p>\r\n<p>Viel Spaß beim Entdecken!<br>Dein anyOS-Team</p>\r\n</body></html>\r\n",
        images: &[
            ("anyos-banner", "anyos-banner.png", crate::assets::ANYOS_BANNER),
            ("anyos-icon", "anyos-icon.png", crate::assets::ANYOS_ICON),
        ],
        attach_name: "anyos-kurzanleitung.txt",
        attach_text: "anyOS Kurzanleitung\r\n===================\r\n\r\n1. Programme starten: ueber das Dock oder das Launcher-Menue.\r\n2. Terminal: Befehle wie ls, cat, ping, wget stehen zur Verfuegung.\r\n3. Dateien: der Finder zeigt /Users, /System und eingebundene Laufwerke.\r\n4. Netzwerk: ifconfig, ping und dns pruefen die Verbindung.\r\n\r\nUmlaute: \u{e4}\u{f6}\u{fc} \u{c4}\u{d6}\u{dc} \u{df}\r\n",
        attach_png: None,
    })
}

fn welcome_anymail() -> Vec<u8> {
    build_sample(&Sample {
        from: "anyMail Team <anymail@anyos>",
        subject: "Willkommen bei anyMail",
        date: "Fri, 02 Jan 2026 10:30:00 +0000",
        msgid: "<welcome-anymail@anyos>",
        text: "Willkommen bei anyMail!\r\n\r\nanyMail ist der Mail-Client von anyOS.\r\n\r\nDie Vorzüge:\r\n- Alle gängigen Protokolle: IMAP, POP3 und SMTP, dazu Exchange (EWS) und Microsoft 365 (Graph)\r\n- Mehrere Konten: mit Anmeldung per OAuth2 (Google, Microsoft) und automatischer Server-Erkennung\r\n- Offline arbeiten: lokaler Mail-Speicher, optional nur Kopfzeilen laden, Limits nach Größe und Alter\r\n- Filterregeln und Tags: Regeln für Ordner und Absender, Schnellfilter und Kategorien wie Primary, Transactions und Promotions\r\n- Schnelle Suche: durchsucht Betreff, Absender und Inhalt\r\n- Komfortables Schreiben: Formatierungsleiste, Signaturen, Aliase, Reply-To, Bcc, Priorität und Lesebestätigung\r\n- Adressbuch: mit Autovervollständigung in An, Cc und Bcc\r\n- HTML-Mails: mit Bildern und Anhängen; externe Bilder lädst du nur auf Wunsch\r\n- Benachrichtigungen: Hinweis bei neuer Mail, pro Konto einstellbar\r\n- Sicher: Passwörter liegen im Schlüsselbund, Konten lassen sich ohne Passwörter exportieren und importieren\r\n\r\nSchreib eine Mail an test@anyos: Der Testserver antwortet automatisch.\r\nIm Anhang findest du ein paar Tipps (anymail-tipps.txt).\r\n\r\nViel Erfolg beim Testen!\r\nDein anyMail-Team\r\n",
        html: "<html><body style=\"font-family:sans-serif;color:#222\">\r\n<img src=\"cid:anymail-banner\" width=\"480\" height=\"110\" alt=\"anyMail\"><br>\r\n<h2><img src=\"cid:anymail-icon\" width=\"32\" height=\"32\" alt=\"\"> Willkommen bei anyMail!</h2>\r\n<p>anyMail ist der <b>Mail-Client von anyOS</b> – mehr dazu auf <a href=\"https://example.com\">example.com</a>.</p>\r\n<h3>Die Vorzüge</h3>\r\n<ul><li><b>Alle gängigen Protokolle</b> – IMAP, POP3 und SMTP, dazu Exchange (EWS) und Microsoft 365 (Graph)</li><li><b>Mehrere Konten</b> – mit Anmeldung per OAuth2 (Google, Microsoft) und automatischer Server-Erkennung</li><li><b>Offline arbeiten</b> – lokaler Mail-Speicher, optional nur Kopfzeilen laden, Limits nach Größe und Alter</li><li><b>Filterregeln und Tags</b> – Regeln für Ordner und Absender, Schnellfilter und Kategorien wie Primary, Transactions und Promotions</li><li><b>Schnelle Suche</b> – durchsucht Betreff, Absender und Inhalt</li><li><b>Komfortables Schreiben</b> – Formatierungsleiste, Signaturen, Aliase, Reply-To, Bcc, Priorität und Lesebestätigung</li><li><b>Adressbuch</b> – mit Autovervollständigung in An, Cc und Bcc</li><li><b>HTML-Mails</b> – mit Bildern und Anhängen; externe Bilder lädst du nur auf Wunsch</li><li><b>Benachrichtigungen</b> – Hinweis bei neuer Mail, pro Konto einstellbar</li><li><b>Sicher</b> – Passwörter liegen im Schlüsselbund, Konten lassen sich ohne Passwörter exportieren und importieren</li></ul>\r\n<p>Schreib eine Mail an <b>test@anyos</b>: Der Testserver antwortet automatisch.</p>\r\n<p>Viel Erfolg beim Testen!<br>Dein anyMail-Team</p>\r\n</body></html>\r\n",
        images: &[
            ("anymail-banner", "anymail-banner.png", crate::assets::ANYMAIL_BANNER),
            ("anymail-icon", "anymail-icon.png", crate::assets::ANYMAIL_ICON),
        ],
        attach_name: "anymail-tipps.txt",
        attach_text: "anyMail Tipps\r\n=============\r\n\r\n- Neue Mail: Button 'New Message'.\r\n- Antworten, Allen antworten und Weiterleiten ueber die Toolbar.\r\n- Filterregeln legst du in den Einstellungen an.\r\n- Die Testmail-Antwort enthaelt den Body und die Anhaenge deiner Mail.\r\n\r\nUmlaute: \u{e4}\u{f6}\u{fc} \u{c4}\u{d6}\u{dc} \u{df}\r\n",
        attach_png: None,
    })
}

fn klingon_mail() -> Vec<u8> {
    build_sample(&Sample {
        from: "Klingonisches Testkommando <qapla@anyos>",
        subject: "nuqneH! Testmail auf Klingonisch (tlhIngan Hol)",
        date: "Sat, 03 Jan 2026 11:00:00 +0000",
        msgid: "<klingon-3@anyos>",
        text: "nuqneH!\r\n\r\nnuqneH!\r\n  = Sei gegrüßt!\r\nQapla'!\r\n  = Erfolg!\r\njaj QaQ!\r\n  = Guten Tag!\r\ntlhIngan Hol Dajatlh'a'?\r\n  = Sprichst du Klingonisch?\r\nHeghlu'meH QaQ jajvam.\r\n  = Heute ist ein guter Tag zum Sterben.\r\nmajQa'!\r\n  = Gut gemacht!\r\nbatlh Daqawlu'taH.\r\n  = Man wird sich mit Ehre an dich erinnern.\r\n\r\nDiese Testmail prüft Sonderzeichen (Groß- und Kleinschreibung, Apostrophe) und einen Bild-Anhang (tlhIngan-emblem.png).\r\n\r\nQapla'!\r\nDas anyMail-Testteam\r\n",
        html: "<html><body style=\"font-family:sans-serif;color:#222\">\r\n<h2>nuqneH! – tlhIngan Hol</h2>\r\n<p><i>Eine Testmail auf Klingonisch, mit deutscher Übersetzung.</i></p>\r\n<table cellpadding=\"6\" border=\"0\"><tr><td><b>nuqneH!</b></td><td>Sei gegrüßt!</td></tr><tr><td><b>Qapla'!</b></td><td>Erfolg!</td></tr><tr><td><b>jaj QaQ!</b></td><td>Guten Tag!</td></tr><tr><td><b>tlhIngan Hol Dajatlh'a'?</b></td><td>Sprichst du Klingonisch?</td></tr><tr><td><b>Heghlu'meH QaQ jajvam.</b></td><td>Heute ist ein guter Tag zum Sterben.</td></tr><tr><td><b>majQa'!</b></td><td>Gut gemacht!</td></tr><tr><td><b>batlh Daqawlu'taH.</b></td><td>Man wird sich mit Ehre an dich erinnern.</td></tr></table>\r\n<p>Diese Testmail prüft Sonderzeichen (Groß- und Kleinschreibung, Apostrophe) und einen Bild-Anhang: <i>tlhIngan-emblem.png</i>.</p>\r\n<p><b>Qapla'!</b><br>Das anyMail-Testteam</p>\r\n</body></html>\r\n",
        images: &[],
        attach_name: "tlhIngan-emblem.png",
        attach_text: "",
        attach_png: Some(crate::assets::KLINGON_EMBLEM),
    })
}

impl Store {
    pub fn new(examples: Option<bool>) -> Self {
        let mut s = Store { folders: Vec::new() };
        for (name, special) in [
            ("INBOX", ""),
            ("Sent", "\\Sent"),
            ("Drafts", "\\Drafts"),
            ("Archive", "\\Archive"),
            ("Trash", "\\Trash"),
            ("Spam", "\\Junk"),
        ] {
            s.folders.push(Folder { name: String::from(name), special, uidnext: 1, msgs: Vec::new() });
        }
        if let Some(german) = examples {
            crate::examples::populate(&mut s.folders[0], german);
            return s;
        }
        // Keep the original IMAP UIDs and contents for existing local profiles.
        s.folders[0].append(&welcome_anyos(), 0);
        s.folders[0].append(&welcome_anymail(), 0);
        s.folders[0].append(&klingon_mail(), 0);
        s
    }

    pub fn find(&self, name: &str) -> Option<usize> {
        self.folders.iter().position(|f| f.name.eq_ignore_ascii_case(name))
    }

    pub fn inbox_deliver(&mut self, data: &[u8]) {
        self.folders[0].append(data, 0);
    }

    pub fn create(&mut self, name: &str) -> bool {
        if name.is_empty() || self.find(name).is_some() {
            return false;
        }
        self.folders.push(Folder { name: String::from(name), special: "", uidnext: 1, msgs: Vec::new() });
        true
    }
}

impl Folder {
    pub fn append(&mut self, data: &[u8], flags: u32) -> u32 {
        let uid = self.uidnext;
        self.uidnext += 1;
        self.msgs.push(Msg { uid, flags, data: data.to_vec() });
        uid
    }
}

pub fn is_account(addr: &str) -> bool {
    let a = addr.trim().trim_start_matches('<').trim_end_matches('>');
    a.eq_ignore_ascii_case(ACCOUNT_USER)
}
