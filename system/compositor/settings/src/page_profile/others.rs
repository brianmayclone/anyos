//! The rescue account gives the other accounts of this computer a new password.
//! The kernel lets only root do that, so nobody else sees the card.
use super::*;

#[derive(Clone)]
pub struct Account {
    uid: u16,
    pub name: String,
    /// Starts with the user name: two people can have the same full name.
    pub shown: String,
}

/// Accounts with a password of this computer. The password of a domain account
/// belongs to its server.
fn local() -> Vec<Account> {
    let mut buf = vec![0u8; 16384];
    let len = (users::listusers(&mut buf) as usize).min(buf.len());
    let line = |line: &str| {
        let mut parts = line.splitn(3, ':');
        let uid = parts.next()?.parse::<u16>().ok()?;
        let (name, full) = (parts.next()?, parts.next().unwrap_or(""));
        let domain = process::is_directory_user(uid) || users::directory_domain(uid, &mut [0; 16]).is_some();
        (uid != 0 && !name.is_empty() && !domain).then(|| Account {
            uid,
            name: name.into(),
            shown: if full.is_empty() || full == name { name.into() } else { format!("{name} ({full})") },
        })
    };
    core::str::from_utf8(&buf[..len]).unwrap_or("").lines().filter_map(line).collect()
}

pub fn build(panel: &ui::View, uid: u16) {
    let accounts = if uid == 0 { local() } else { Vec::new() };
    if accounts.is_empty() {
        return;
    }
    layout::section_title(panel, i18n::t("Other accounts"));
    let card = layout::build_auto_card(panel);
    for (i, account) in accounts.into_iter().enumerate() {
        if i > 0 {
            layout::build_separator(&card);
        }
        let row = layout::build_setting_row(&card, &account.shown, i == 0);
        let button = ui::Button::new(i18n::t("New Password…"));
        button.set_dock(ui::DOCK_RIGHT);
        button.set_margin(8, 8, 0, 8);
        button.set_size(160, 28);
        button.on_click(move |_| open_password_dialog(Some(account.clone())));
        row.add(&button);
    }
}

/// The name still belongs to the account that the window was opened for.
pub fn same(account: &Account) -> bool {
    local().iter().any(|now| now.uid == account.uid && now.name == account.name)
}

/// It belonged to the old password.
pub fn forget_hint(account: &Account) {
    if let Ok(mut client) = libconf::ConfClient::connect("settings") {
        let _ = client.set_for_user(account.uid, "profiles/password_hint", libconf::ConfValue::String("".into()));
    }
}
