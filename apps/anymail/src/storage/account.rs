// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Account configuration backed by confd with JSON import/export compatibility.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::json::Value;
use libconf_schema::{ConfClient, RegistryScope};

use crate::storage::schema::schema;

/// Protocol type for incoming mail.
#[derive(Clone, Copy, PartialEq)]
pub enum IncomingProtocol {
    Imap,
    Pop3,
    /// Exchange Web Services (SOAP).
    Ews,
    /// Microsoft Graph (REST).
    Graph,
    /// Storage only: never connects anywhere.
    Local,
}

/// Security/encryption mode.
#[derive(Clone, Copy, PartialEq)]
pub enum Security {
    None,
    Tls,
    StartTls,
}

/// An email account configuration.
#[derive(Clone)]
pub struct Account {
    /// Set only on entries discovered via the Internet Accounts broker.
    pub system_id: Option<String>,
    // A locked keyring is not a request to erase an existing credential.
    unavailable: [bool; 3],
    pub id: String,
    pub display_name: String,
    pub email: String,
    // Incoming server
    pub incoming_protocol: IncomingProtocol,
    pub incoming_host: String,
    pub incoming_port: u16,
    pub incoming_security: Security,
    pub incoming_user: String,
    pub incoming_pass: String,
    // Outgoing server (SMTP)
    pub smtp_host: String,
    pub smtp_port: u16,
    pub smtp_security: Security,
    pub smtp_user: String,
    pub smtp_pass: String,
    /// "google" / "microsoft" when the account signs in with OAuth2.
    pub oauth_provider: String,
    /// OAuth2 refresh token (kept in the keyring, never exported).
    pub oauth_refresh: String,
    // Settings
    pub check_interval_secs: u32,
    pub signature: String,
    pub leave_on_server: bool, // POP3: don't delete after download
    // Folder assignment (server folder names; empty = standard name or
    // the folder the server marks with SPECIAL-USE).
    pub folder_sent: String,
    pub folder_drafts: String,
    pub folder_trash: String,
    pub folder_archive: String,
    pub folder_junk: String,
    /// Reply-To address added to every message sent from this account.
    pub reply_to: String,
    /// Address that is pre-filled as Bcc in new messages.
    pub auto_bcc: String,
    /// Extra sender identities / aliases, one `Name <address>` per line.
    pub identities: String,
    /// Replies start below the quoted text instead of above it.
    pub reply_below: bool,
    /// Desktop notification for new mail of this account.
    pub notify: bool,
    /// Offline: download only message headers; bodies are fetched on demand.
    pub headers_only: bool,
    /// Offline: keep at most this many MB of message bodies (0 = unlimited).
    pub max_local_mb: u32,
    /// Offline: drop bodies older than this many days (0 = keep all).
    pub keep_days: u32,
    /// Background sync of everything: all folders, headers first, then bodies.
    pub full_sync: bool,
}

impl Account {
    pub fn credentials_unavailable(&self) -> bool {
        self.unavailable.iter().any(|missing| *missing)
    }

    pub fn new() -> Self {
        Self {
            system_id: None,
            unavailable: [false; 3],
            id: String::new(),
            display_name: String::new(),
            email: String::new(),
            incoming_protocol: IncomingProtocol::Imap,
            incoming_host: String::new(),
            incoming_port: 993,
            incoming_security: Security::Tls,
            incoming_user: String::new(),
            incoming_pass: String::new(),
            smtp_host: String::new(),
            smtp_port: 587,
            smtp_security: Security::StartTls,
            smtp_user: String::new(),
            smtp_pass: String::new(),
            oauth_provider: String::new(),
            oauth_refresh: String::new(),
            check_interval_secs: 0,
            signature: String::new(),
            leave_on_server: true,
            folder_sent: String::new(),
            folder_drafts: String::new(),
            folder_trash: String::new(),
            folder_archive: String::new(),
            folder_junk: String::new(),
            reply_to: String::new(),
            auto_bcc: String::new(),
            identities: String::new(),
            reply_below: false,
            notify: true,
            headers_only: false,
            max_local_mb: 0,
            keep_days: 0,
            full_sync: false,
        }
    }

    /// Server folder for a standard folder (`Sent`, `Drafts`, `Trash`,
    /// `Archive`, `Spam`). Locally the standard names are always used.
    pub fn remote_folder(&self, canonical: &str) -> String {
        let slot = if canonical.eq_ignore_ascii_case("sent") {
            &self.folder_sent
        } else if canonical.eq_ignore_ascii_case("drafts") {
            &self.folder_drafts
        } else if canonical.eq_ignore_ascii_case("trash") {
            &self.folder_trash
        } else if canonical.eq_ignore_ascii_case("archive") {
            &self.folder_archive
        } else if canonical.eq_ignore_ascii_case("spam") {
            &self.folder_junk
        } else {
            return String::from(canonical);
        };
        if slot.is_empty() { String::from(canonical) } else { slot.clone() }
    }

    /// Standard folder name for a server folder (inverse of `remote_folder`).
    pub fn local_folder(&self, remote: &str) -> String {
        for std_name in ["Sent", "Drafts", "Trash", "Archive", "Spam"] {
            let r = self.remote_folder(std_name);
            if r == remote && r != std_name {
                return String::from(std_name);
            }
        }
        String::from(remote)
    }

    /// Fill empty folder assignments from the folders the server announced
    /// (RFC 6154 flags, then well-known names). Returns true if changed.
    pub fn detect_special_folders(
        &mut self,
        folders: &[crate::protocol::imap::ImapFolder],
    ) -> bool {
        use crate::protocol::imap::SpecialUse;
        let mut changed = false;
        let kinds = [
            ("Sent", SpecialUse::Sent),
            ("Drafts", SpecialUse::Drafts),
            ("Trash", SpecialUse::Trash),
            ("Archive", SpecialUse::Archive),
            ("Spam", SpecialUse::Spam),
        ];
        for (std_name, kind) in kinds {
            if !self.remote_folder(std_name).eq_ignore_ascii_case(std_name) {
                continue; // already assigned
            }
            if folders.iter().any(|f| f.name.eq_ignore_ascii_case(std_name)) {
                continue; // the standard name exists on the server
            }
            if let Some(f) = folders.iter().find(|f| f.special_use == kind) {
                let slot = match std_name {
                    "Sent" => &mut self.folder_sent,
                    "Drafts" => &mut self.folder_drafts,
                    "Trash" => &mut self.folder_trash,
                    "Archive" => &mut self.folder_archive,
                    _ => &mut self.folder_junk,
                };
                *slot = f.name.clone();
                changed = true;
            }
        }
        changed
    }

    /// Sender identities: the account itself first, then the aliases.
    /// Returns `(name, address)` pairs.
    pub fn sender_identities(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        out.push((self.display_name.clone(), self.email.clone()));
        for line in self.identities.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let (name, addr) = match (line.rfind('<'), line.rfind('>')) {
                (Some(l), Some(r)) if l < r => (line[..l].trim().trim_matches('"'), line[l + 1..r].trim()),
                _ => ("", line),
            };
            if !addr.contains('@') || out.iter().any(|(_, a)| a.eq_ignore_ascii_case(addr)) {
                continue;
            }
            let name = if name.is_empty() { self.display_name.as_str() } else { name };
            out.push((String::from(name), String::from(addr)));
        }
        out
    }

    /// Generate an account ID from the email address.
    pub fn generate_id(email: &str) -> String {
        // Simple hash from email
        let hash = anyos_std::crypto::md5_hex(email.as_bytes());
        let hex = core::str::from_utf8(&hash).unwrap_or("default");
        String::from(&hex[..8.min(hex.len())])
    }

    pub fn is_imap(&self) -> bool {
        self.incoming_protocol == IncomingProtocol::Imap
    }

    pub fn is_oauth(&self) -> bool {
        !self.oauth_provider.is_empty()
    }

    pub fn is_local(&self) -> bool {
        self.incoming_protocol == IncomingProtocol::Local
    }

    /// Name shown to the user.
    pub fn label(&self) -> &str {
        if self.display_name.is_empty() { &self.email } else { &self.display_name }
    }

    pub fn is_ews(&self) -> bool {
        self.incoming_protocol == IncomingProtocol::Ews
    }

    pub fn is_graph(&self) -> bool {
        self.incoming_protocol == IncomingProtocol::Graph
    }

    /// Exchange account (EWS or Graph): mail lives on the server and is
    /// accessed over HTTPS instead of IMAP/SMTP.
    pub fn is_exchange(&self) -> bool {
        self.is_ews() || self.is_graph()
    }

    /// Identifier stored in the configuration.
    pub fn protocol_id(&self) -> &'static str {
        match self.incoming_protocol {
            IncomingProtocol::Imap => "imap",
            IncomingProtocol::Pop3 => "pop3",
            IncomingProtocol::Ews => "ews",
            IncomingProtocol::Graph => "graph",
            IncomingProtocol::Local => "local",
        }
    }

    pub fn is_pop3(&self) -> bool {
        self.incoming_protocol == IncomingProtocol::Pop3
    }

    pub fn incoming_use_tls(&self) -> bool {
        self.incoming_security == Security::Tls
    }

    pub fn smtp_use_tls(&self) -> bool {
        self.smtp_security == Security::Tls
    }

    pub fn smtp_use_starttls(&self) -> bool {
        self.smtp_security == Security::StartTls
    }
}

/// Global mail configuration.
pub struct MailConfig {
    pub accounts: Vec<Account>,
    pub active_account: usize,
    pub check_on_startup: bool,
    /// Automatic mail check every N minutes; 0 turns it off.
    pub check_interval_minutes: u32,
    pub theme: String,
    /// Desktop notification when new mail arrives.
    pub notify_new_mail: bool,
    /// Remote images in HTML mail: 0 = ask, 1 = always load, 2 = never.
    pub remote_images: u32,
    /// Senders whose remote images are always loaded, one address per line.
    pub image_senders: String,
    /// Filters that look at the body download missing bodies first.
    pub filter_fetch_bodies: bool,
}

impl MailConfig {
    pub fn new() -> Self {
        Self {
            accounts: Vec::new(),
            active_account: 0,
            check_on_startup: true,
            check_interval_minutes: 5,
            theme: String::from("dark"),
            notify_new_mail: true,
            remote_images: 0,
            image_senders: String::new(),
            filter_fetch_bodies: true,
        }
    }

    /// Load config from confd, falling back to a legacy JSON file on first run.
    pub fn load(legacy_path: &str) -> Self {
        let _ = schema().register();
        if let Some(config) = load_structured_from_confd() {
            return config;
        }
        if let Some(config) = load_legacy_blob_from_confd() {
            config.save();
            return config;
        }
        let config = Self::load_from_path(legacy_path);
        if !config.accounts.is_empty() || config.check_on_startup != Self::new().check_on_startup {
            config.save();
        }
        config
    }

    /// Load accounts from a JSON file for migration or import.
    pub fn load_from_path(path: &str) -> Self {
        let fd = anyos_std::fs::open(path, 0);
        if fd == u32::MAX {
            return Self::new();
        }

        let mut buf = alloc::vec![0u8; 64 * 1024];
        let mut total = 0usize;
        loop {
            let mut chunk = [0u8; 4096];
            let n = anyos_std::fs::read(fd, &mut chunk);
            if n == 0 || n == u32::MAX {
                break;
            }
            let n = n as usize;
            if total + n > buf.len() {
                break;
            }
            buf[total..total + n].copy_from_slice(&chunk[..n]);
            total += n;
        }
        anyos_std::fs::close(fd);

        let trimmed = core::str::from_utf8(&buf[..total]).unwrap_or("").trim();
        Self::from_json_str(trimmed)
    }

    fn local_active_index(&self) -> usize {
        let selected = self.accounts.get(self.active_account);
        if selected.is_none_or(|a| a.system_id.is_some()) { return 0; }
        self.accounts[..self.active_account].iter().filter(|a| a.system_id.is_none()).count()
    }

    /// Save the authoritative config to confd.
    pub fn save(&self) {
        let _ = self.try_save();
    }

    pub fn try_save(&self) -> Option<()> {
        schema().register().ok()?;
        let local: Vec<&Account> = self.accounts.iter().filter(|a| a.system_id.is_none()).collect();
        // Keep the legacy blob authoritative until every credential and
        // every structured account field has been acknowledged.
        save_accounts_to_confd(&local)?;
        schema().write_bool("config/check_on_startup", self.check_on_startup).ok()?;
        schema().write_i64("config/check_interval_minutes", self.check_interval_minutes as i64).ok()?;
        schema().write_string("config/theme", &self.theme).ok()?;
        schema().write_bool("config/notify_new_mail", self.notify_new_mail).ok()?;
        schema().write_i64("config/remote_images", self.remote_images as i64).ok()?;
        schema().write_string("config/image_senders", &self.image_senders).ok()?;
        schema().write_bool("config/filter_fetch_bodies", self.filter_fetch_bodies).ok()?;
        schema().write_i64("config/active_account", self.local_active_index() as i64).ok()?;
        schema().write_i64("config/accounts_count", local.len() as i64).ok()?;
        schema().write_i64("config/accounts_schema_version", 1).ok()?;
        // An unavailable value is still referenced. Only explicitly cleared
        // fields may release their old keyring entry after the marker commit.
        for account in local {
            for (i, (kind, secret)) in credentials(account).into_iter().enumerate() {
                if secret.is_empty() && !account.unavailable[i] {
                    if let Ok(mut keyring) = libkeyring::Keyring::connect() {
                        let _ = keyring.delete(&secret_name(&account.id, kind));
                    }
                }
            }
        }
        delete_legacy_accounts_blob();
        Some(())
    }

    /// Save JSON to a file for export compatibility.
    pub fn save_to_path(&self, path: &str) {
        let json_str = self.to_json_string();
        let _ = anyos_std::fs::write_bytes(path, json_str.as_bytes());
    }

    fn from_json_str(text: &str) -> Self {
        let mut config = Self::new();
        if text.is_empty() {
            return config;
        }
        let json = match Value::parse(text) {
            Ok(v) => v,
            Err(_) => return config,
        };

        config.active_account = json["active_account"].as_i64().unwrap_or(0).max(0) as usize;
        config.check_on_startup = json["check_on_startup"].as_bool().unwrap_or(true);
        config.theme = String::from(json["theme"].as_str().unwrap_or("dark"));

        if let Some(arr) = json["accounts"].as_array() {
            for item in arr {
                let mut acc = Account::new();
                acc.id = String::from(item["id"].as_str().unwrap_or(""));
                acc.display_name = String::from(item["display_name"].as_str().unwrap_or(""));
                acc.email = String::from(item["email"].as_str().unwrap_or(""));

                let proto = item["incoming_protocol"].as_str().unwrap_or("imap");
                acc.incoming_protocol = match proto {
                    "pop3" => IncomingProtocol::Pop3,
                    "ews" => IncomingProtocol::Ews,
                    "graph" => IncomingProtocol::Graph,
                    "local" => IncomingProtocol::Local,
                    _ => IncomingProtocol::Imap,
                };
                acc.incoming_host = String::from(item["incoming_host"].as_str().unwrap_or(""));
                acc.incoming_port = item["incoming_port"].as_i64().unwrap_or(993) as u16;
                acc.incoming_security =
                    parse_security(item["incoming_security"].as_str().unwrap_or("tls"));
                acc.incoming_user = String::from(item["incoming_user"].as_str().unwrap_or(""));
                let pass_str = item["incoming_pass"].as_str().unwrap_or("");
                acc.incoming_pass = if pass_str.starts_with("$OBF$") {
                    deobfuscate(&pass_str[5..])
                } else {
                    String::from(pass_str)
                };

                acc.smtp_host = String::from(item["smtp_host"].as_str().unwrap_or(""));
                acc.smtp_port = item["smtp_port"].as_i64().unwrap_or(587) as u16;
                acc.smtp_security =
                    parse_security(item["smtp_security"].as_str().unwrap_or("starttls"));
                acc.smtp_user = String::from(item["smtp_user"].as_str().unwrap_or(""));
                let pass_str = item["smtp_pass"].as_str().unwrap_or("");
                acc.smtp_pass = if pass_str.starts_with("$OBF$") {
                    deobfuscate(&pass_str[5..])
                } else {
                    String::from(pass_str)
                };

                acc.oauth_provider = String::from(item["oauth_provider"].as_str().unwrap_or(""));
                acc.check_interval_secs = normalize_interval(item["check_interval"].as_i64().unwrap_or(0));
                acc.signature = String::from(item["signature"].as_str().unwrap_or(""));
                acc.leave_on_server = item["leave_on_server"].as_bool().unwrap_or(true);
                acc.folder_sent = String::from(item["folder_sent"].as_str().unwrap_or(""));
                acc.folder_drafts = String::from(item["folder_drafts"].as_str().unwrap_or(""));
                acc.folder_trash = String::from(item["folder_trash"].as_str().unwrap_or(""));
                acc.folder_archive = String::from(item["folder_archive"].as_str().unwrap_or(""));
                acc.folder_junk = String::from(item["folder_junk"].as_str().unwrap_or(""));
                acc.reply_to = String::from(item["reply_to"].as_str().unwrap_or(""));
                acc.auto_bcc = String::from(item["auto_bcc"].as_str().unwrap_or(""));
                acc.identities = String::from(item["identities"].as_str().unwrap_or(""));
                acc.reply_below = item["reply_below"].as_bool().unwrap_or(false);
                acc.notify = item["notify"].as_bool().unwrap_or(true);
                acc.headers_only = item["headers_only"].as_bool().unwrap_or(false);
                acc.max_local_mb = item["max_local_mb"].as_i64().unwrap_or(0).max(0) as u32;
                acc.keep_days = item["keep_days"].as_i64().unwrap_or(0).max(0) as u32;
                acc.full_sync = item["full_sync"].as_bool().unwrap_or(false);

                if acc.id.is_empty() {
                    acc.id = Account::generate_id(&acc.email);
                }

                if !acc.email.is_empty() {
                    config.accounts.push(acc);
                }
            }
        }

        config
    }

    fn to_json_string(&self) -> String {
        let mut root = Value::new_object();
        root.set("active_account", (self.local_active_index() as i64).into());
        root.set("check_on_startup", self.check_on_startup.into());
        root.set("theme", self.theme.as_str().into());

        let mut arr = Value::new_array();
        for acc in self.accounts.iter().filter(|a| a.system_id.is_none()) {
            let mut obj = Value::new_object();
            obj.set("id", acc.id.as_str().into());
            obj.set("display_name", acc.display_name.as_str().into());
            obj.set("email", acc.email.as_str().into());
            obj.set(
                "incoming_protocol",
                acc.protocol_id().into(),
            );
            obj.set("incoming_host", acc.incoming_host.as_str().into());
            obj.set("incoming_port", (acc.incoming_port as i64).into());
            obj.set(
                "incoming_security",
                security_str(acc.incoming_security).into(),
            );
            obj.set("incoming_user", acc.incoming_user.as_str().into());
            // Account exports are safe to share by default. Credentials remain
            // local to the account store and must be entered after import.
            obj.set("incoming_pass", "".into());
            obj.set("smtp_host", acc.smtp_host.as_str().into());
            obj.set("smtp_port", (acc.smtp_port as i64).into());
            obj.set("smtp_security", security_str(acc.smtp_security).into());
            obj.set("smtp_user", acc.smtp_user.as_str().into());
            obj.set("smtp_pass", "".into());
            obj.set("oauth_provider", acc.oauth_provider.as_str().into());
            obj.set("check_interval", (acc.check_interval_secs as i64).into());
            obj.set("signature", acc.signature.as_str().into());
            obj.set("leave_on_server", acc.leave_on_server.into());
            obj.set("folder_sent", acc.folder_sent.as_str().into());
            obj.set("folder_drafts", acc.folder_drafts.as_str().into());
            obj.set("folder_trash", acc.folder_trash.as_str().into());
            obj.set("folder_archive", acc.folder_archive.as_str().into());
            obj.set("folder_junk", acc.folder_junk.as_str().into());
            obj.set("reply_to", acc.reply_to.as_str().into());
            obj.set("auto_bcc", acc.auto_bcc.as_str().into());
            obj.set("identities", acc.identities.as_str().into());
            obj.set("reply_below", acc.reply_below.into());
            obj.set("notify", acc.notify.into());
            obj.set("headers_only", acc.headers_only.into());
            obj.set("max_local_mb", (acc.max_local_mb as i64).into());
            obj.set("keep_days", (acc.keep_days as i64).into());
            obj.set("full_sync", acc.full_sync.into());
            arr.push(obj);
        }
        root.set("accounts", arr);

        root.to_json_string_pretty()
    }
}

fn load_structured_from_confd() -> Option<MailConfig> {
    if schema()
        .read_i64("config/accounts_schema_version")
        .unwrap_or(0)
        < 1
    {
        return None;
    }

    let mut config = MailConfig::new();
    config.check_on_startup = schema()
        .read_bool("config/check_on_startup")
        .unwrap_or(config.check_on_startup);
    config.check_interval_minutes = schema()
        .read_i64("config/check_interval_minutes")
        .map(|v| v.clamp(0, 1440) as u32)
        .unwrap_or(config.check_interval_minutes);
    config.theme = schema().read_string("config/theme").unwrap_or(config.theme);
    config.notify_new_mail = schema()
        .read_bool("config/notify_new_mail")
        .unwrap_or(config.notify_new_mail);
    config.remote_images = schema()
        .read_i64("config/remote_images")
        .map(|v| v.clamp(0, 2) as u32)
        .unwrap_or(0);
    config.image_senders = schema().read_string("config/image_senders").unwrap_or_default();
    config.filter_fetch_bodies = schema()
        .read_bool("config/filter_fetch_bodies")
        .unwrap_or(true);

    let count = schema()
        .read_i64("config/accounts_count")
        .unwrap_or(0)
        .max(0) as usize;
    for index in 0..count {
        if let Some(account) = load_structured_account(index) {
            config.accounts.push(account);
        }
    }

    config.active_account = schema()
        .read_i64("config/active_account")
        .unwrap_or(0)
        .max(0) as usize;
    clamp_active_account(&mut config);
    Some(config)
}

fn load_legacy_blob_from_confd() -> Option<MailConfig> {
    let json = schema().read_string("config/accounts_json")?;
    if json.trim().is_empty() {
        return None;
    }
    let mut config = MailConfig::from_json_str(&json);
    config.check_on_startup = schema()
        .read_bool("config/check_on_startup")
        .unwrap_or(config.check_on_startup);
    config.check_interval_minutes = schema()
        .read_i64("config/check_interval_minutes")
        .map(|v| v.clamp(0, 1440) as u32)
        .unwrap_or(config.check_interval_minutes);
    config.theme = schema().read_string("config/theme").unwrap_or(config.theme);
    config.notify_new_mail = schema()
        .read_bool("config/notify_new_mail")
        .unwrap_or(config.notify_new_mail);
    config.remote_images = schema()
        .read_i64("config/remote_images")
        .map(|v| v.clamp(0, 2) as u32)
        .unwrap_or(0);
    config.image_senders = schema().read_string("config/image_senders").unwrap_or_default();
    config.active_account = schema()
        .read_i64("config/active_account")
        .unwrap_or(config.active_account as i64)
        .max(0) as usize;
    clamp_active_account(&mut config);
    Some(config)
}

fn load_structured_account(index: usize) -> Option<Account> {
    let mut acc = Account::new();
    let prefix = account_prefix(index);

    acc.id = schema()
        .read_string(&join_path(&prefix, "id"))
        .unwrap_or_default();
    acc.display_name = schema()
        .read_string(&join_path(&prefix, "display_name"))
        .unwrap_or_default();
    acc.email = schema().read_string(&join_path(&prefix, "email"))?;

    if acc.id.is_empty() {
        acc.id = Account::generate_id(&acc.email);
    }
    let proto = schema()
        .read_string(&join_path(&prefix, "incoming_protocol"))
        .unwrap_or_else(|| String::from("imap"));
    acc.incoming_protocol = match proto.as_str() {
        "pop3" => IncomingProtocol::Pop3,
        "ews" => IncomingProtocol::Ews,
        "graph" => IncomingProtocol::Graph,
        "local" => IncomingProtocol::Local,
        _ => IncomingProtocol::Imap,
    };
    acc.incoming_host = schema()
        .read_string(&join_path(&prefix, "incoming_host"))
        .unwrap_or_default();
    acc.incoming_port = schema()
        .read_i64(&join_path(&prefix, "incoming_port"))
        .unwrap_or(993) as u16;
    acc.incoming_security = parse_security(
        &schema()
            .read_string(&join_path(&prefix, "incoming_security"))
            .unwrap_or_else(|| String::from("tls")),
    );
    acc.incoming_user = schema()
        .read_string(&join_path(&prefix, "incoming_user"))
        .unwrap_or_default();
    let incoming_stored = schema()
        .read_string(&join_path(&prefix, "incoming_pass"))
        .unwrap_or_default();
    acc.incoming_pass = resolve_secret(index, &acc.id, "incoming", &incoming_stored);
    acc.unavailable[0] = incoming_stored == KEYRING_MARKER && acc.incoming_pass.is_empty();
    acc.smtp_host = schema()
        .read_string(&join_path(&prefix, "smtp_host"))
        .unwrap_or_default();
    acc.smtp_port = schema()
        .read_i64(&join_path(&prefix, "smtp_port"))
        .unwrap_or(587) as u16;
    acc.smtp_security = parse_security(
        &schema()
            .read_string(&join_path(&prefix, "smtp_security"))
            .unwrap_or_else(|| String::from("starttls")),
    );
    acc.smtp_user = schema()
        .read_string(&join_path(&prefix, "smtp_user"))
        .unwrap_or_default();
    let smtp_stored = schema()
        .read_string(&join_path(&prefix, "smtp_pass"))
        .unwrap_or_default();
    acc.smtp_pass = resolve_secret(index, &acc.id, "smtp", &smtp_stored);
    acc.unavailable[1] = smtp_stored == KEYRING_MARKER && acc.smtp_pass.is_empty();
    acc.oauth_provider = schema()
        .read_string(&join_path(&prefix, "oauth_provider"))
        .unwrap_or_default();
    let oauth_stored = schema()
        .read_string(&join_path(&prefix, "oauth_pass"))
        .unwrap_or_default();
    acc.oauth_refresh = resolve_secret(index, &acc.id, "oauth", &oauth_stored);
    acc.unavailable[2] = oauth_stored == KEYRING_MARKER && acc.oauth_refresh.is_empty();
    acc.check_interval_secs = normalize_interval(
        schema()
            .read_i64(&join_path(&prefix, "check_interval_secs"))
            .unwrap_or(0),
    );
    let read_s = |field: &str| {
        schema()
            .read_string(&join_path(&prefix, field))
            .unwrap_or_default()
    };
    acc.folder_sent = read_s("folder_sent");
    acc.folder_drafts = read_s("folder_drafts");
    acc.folder_trash = read_s("folder_trash");
    acc.folder_archive = read_s("folder_archive");
    acc.folder_junk = read_s("folder_junk");
    acc.reply_to = read_s("reply_to");
    acc.auto_bcc = read_s("auto_bcc");
    acc.identities = read_s("identities");
    acc.reply_below = schema()
        .read_bool(&join_path(&prefix, "reply_below"))
        .unwrap_or(false);
    acc.notify = schema()
        .read_bool(&join_path(&prefix, "notify"))
        .unwrap_or(true);
    acc.headers_only = schema()
        .read_bool(&join_path(&prefix, "headers_only"))
        .unwrap_or(false);
    acc.max_local_mb = schema()
        .read_i64(&join_path(&prefix, "max_local_mb"))
        .unwrap_or(0)
        .max(0) as u32;
    acc.keep_days = schema()
        .read_i64(&join_path(&prefix, "keep_days"))
        .unwrap_or(0)
        .max(0) as u32;
    acc.full_sync = schema()
        .read_bool(&join_path(&prefix, "full_sync"))
        .unwrap_or(false);
    acc.signature = schema()
        .read_string(&join_path(&prefix, "signature"))
        .unwrap_or_default();
    acc.leave_on_server = schema()
        .read_bool(&join_path(&prefix, "leave_on_server"))
        .unwrap_or(true);

    Some(acc)
}

fn save_accounts_to_confd(accounts: &[&Account]) -> Option<()> {
    let mut client = ConfClient::connect("anymail").ok()?;
    // Verify secrets before changing any indexed account metadata. A
    // failed migration must leave the previous account list readable.
    for (index, account) in accounts.iter().enumerate() {
        if account.id.is_empty() || accounts[..index].iter().any(|a| a.id == account.id) {
            return None;
        }
    }
    for account in accounts {
        for (kind, secret) in credentials(account) {
            if !secret.is_empty() {
                let name = secret_name(&account.id, kind);
                let mut keyring = libkeyring::Keyring::connect().ok()?;
                if keyring.load(&name).ok().as_deref() != Some(secret.as_bytes()) {
                    keyring.store(&name, secret.as_bytes()).ok()?;
                    if keyring.load(&name).ok().as_deref() != Some(secret.as_bytes()) {
                        return None;
                    }
                }
            }
        }
    }
    let scope = RegistryScope::User;
    let root = schema().full_path("config/accounts");
    let _ = client.mkdir(scope, &root);

    for (index, account) in accounts.iter().enumerate() {
        let prefix = schema().full_path(&account_prefix(index));
        let _ = client.mkdir(scope, &prefix);
        write_account_field(index, "id", &account.id)?;
        write_account_field(index, "display_name", &account.display_name)?;
        write_account_field(index, "email", &account.email)?;
        write_account_field(
            index,
            "incoming_protocol",
            account.protocol_id(),
        )?;
        write_account_field(index, "incoming_host", &account.incoming_host)?;
        schema().write_i64(
            &join_path(&account_prefix(index), "incoming_port"),
            account.incoming_port as i64,
        ).ok()?;
        write_account_field(
            index,
            "incoming_security",
            security_str(account.incoming_security),
        )?;
        write_account_field(index, "incoming_user", &account.incoming_user)?;
        write_account_field(index, "smtp_host", &account.smtp_host)?;
        schema().write_i64(
            &join_path(&account_prefix(index), "smtp_port"),
            account.smtp_port as i64,
        ).ok()?;
        write_account_field(index, "smtp_security", security_str(account.smtp_security))?;
        write_account_field(index, "smtp_user", &account.smtp_user)?;
        write_account_field(index, "oauth_provider", &account.oauth_provider)?;
        schema().write_i64(
            &join_path(&account_prefix(index), "check_interval_secs"),
            account.check_interval_secs as i64,
        ).ok()?;
        write_account_field(index, "signature", &account.signature)?;
        schema().write_bool(
            &join_path(&account_prefix(index), "leave_on_server"),
            account.leave_on_server,
        ).ok()?;
        write_account_field(index, "folder_sent", &account.folder_sent)?;
        write_account_field(index, "folder_drafts", &account.folder_drafts)?;
        write_account_field(index, "folder_trash", &account.folder_trash)?;
        write_account_field(index, "folder_archive", &account.folder_archive)?;
        write_account_field(index, "folder_junk", &account.folder_junk)?;
        write_account_field(index, "reply_to", &account.reply_to)?;
        write_account_field(index, "auto_bcc", &account.auto_bcc)?;
        write_account_field(index, "identities", &account.identities)?;
        schema().write_bool(
            &join_path(&account_prefix(index), "reply_below"),
            account.reply_below,
        ).ok()?;
        schema().write_bool(
            &join_path(&account_prefix(index), "notify"),
            account.notify,
        ).ok()?;
        schema().write_bool(
            &join_path(&account_prefix(index), "headers_only"),
            account.headers_only,
        ).ok()?;
        schema().write_i64(
            &join_path(&account_prefix(index), "max_local_mb"),
            account.max_local_mb as i64,
        ).ok()?;
        schema().write_i64(
            &join_path(&account_prefix(index), "keep_days"),
            account.keep_days as i64,
        ).ok()?;
        schema().write_bool(
            &join_path(&account_prefix(index), "full_sync"),
            account.full_sync,
        ).ok()?;
        for (i, (kind, secret)) in credentials(account).into_iter().enumerate() {
            let marker = if !secret.is_empty() || account.unavailable[i] { KEYRING_MARKER } else { "" };
            write_account_field(index, &format!("{}_pass", kind), marker)?;
        }
    }

    if let Ok(children) = client.list_children(scope, &root) {
        for child in children {
            let name = leaf_name(&child.path);
            if let Ok(index) = name.parse::<usize>() {
                if index >= accounts.len() {
                    let _ = client.del(scope, &child.path);
                }
            }
        }
    }
    Some(())
}

fn credentials(account: &Account) -> [(&'static str, &str); 3] {
    [("incoming", &account.incoming_pass), ("smtp", &account.smtp_pass), ("oauth", &account.oauth_refresh)]
}

fn write_account_field(index: usize, field: &str, value: &str) -> Option<()> {
    schema().write_string(&join_path(&account_prefix(index), field), value).ok()?;
    Some(())
}

const KEYRING_MARKER: &str = "keyring:v1";

/// Store a rotated OAuth refresh token for `account_id` in the keyring.
pub fn store_oauth_refresh(account_id: &str, token: &str) {
    if let Ok(mut keyring) = libkeyring::Keyring::connect() {
        let _ = keyring.store(&secret_name(account_id, "oauth"), token.as_bytes());
    }
}

fn secret_name(account_id: &str, kind: &str) -> String {
    format!("accounts/{}/{}", account_id, kind)
}

fn resolve_secret(index: usize, account_id: &str, kind: &str, stored: &str) -> String {
    let name = secret_name(account_id, kind);
    if stored == KEYRING_MARKER {
        return libkeyring::Keyring::connect()
            .and_then(|mut keyring| keyring.load(&name))
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .unwrap_or_default();
    }
    if stored.is_empty() {
        return String::new();
    }

    // One-time migration: only replace the legacy plaintext after the secret
    // was stored and read back successfully.
    if let Ok(mut keyring) = libkeyring::Keyring::connect() {
        if keyring.store(&name, stored.as_bytes()).is_ok()
            && keyring.load(&name).ok().as_deref() == Some(stored.as_bytes())
        {
            let _ = write_account_field(index, &format!("{}_pass", kind), KEYRING_MARKER);
        }
    }
    String::from(stored)
}

/// Delete every keyring secret that belongs to `account_id`.
pub fn delete_secrets(account_id: &str) {
    if let Ok(mut keyring) = libkeyring::Keyring::connect() {
        for kind in ["incoming", "smtp", "oauth"] {
            let _ = keyring.delete(&secret_name(account_id, kind));
        }
    }
}

/// Per-account interval in seconds; 0 = use the global interval. The old
/// default of 300 s is treated as "not set".
fn normalize_interval(v: i64) -> u32 {
    if v == 300 { 0 } else { v.clamp(0, INTERVAL_NEVER as i64) as u32 }
}

/// `check_interval_secs` value that turns the automatic check off.
pub const INTERVAL_NEVER: u32 = 999_999;

fn account_prefix(index: usize) -> String {
    format!("config/accounts/{}", index)
}

fn join_path(prefix: &str, field: &str) -> String {
    format!("{}/{}", prefix, field)
}

fn leaf_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn clamp_active_account(config: &mut MailConfig) {
    if config.accounts.is_empty() {
        config.active_account = 0;
    } else if config.active_account >= config.accounts.len() {
        config.active_account = config.accounts.len() - 1;
    }
}

fn delete_legacy_accounts_blob() {
    let mut client = match ConfClient::connect("anymail") {
        Ok(client) => client,
        Err(_) => return,
    };
    let _ = client.del(
        RegistryScope::User,
        &schema().full_path("config/accounts_json"),
    );
}

fn parse_security(s: &str) -> Security {
    match s {
        "tls" | "ssl" => Security::Tls,
        "starttls" => Security::StartTls,
        _ => Security::None,
    }
}

fn security_str(s: Security) -> &'static str {
    match s {
        Security::Tls => "tls",
        Security::StartTls => "starttls",
        Security::None => "none",
    }
}

fn deobfuscate(encoded: &str) -> String {
    if encoded.is_empty() {
        return String::new();
    }
    let data = crate::mail::base64::decode_str(encoded);
    if data.is_empty() {
        return String::new();
    } // Fallback if base64 decode fails
    let key = anyos_std::crypto::md5(b"anymail-key-seed");
    let mut out = Vec::new();
    for (i, &b) in data.iter().enumerate() {
        out.push(b ^ key[i % 16]);
    }
    String::from(core::str::from_utf8(&out).unwrap_or(""))
}
