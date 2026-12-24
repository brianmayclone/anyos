//! Remote access to the active desktop. Credentials stay with the local account.
use alloc::{format, string::String, vec::Vec};
use anyos_std::{i18n::t, ipc, process};
use libanyui_client as ui;
use libconf_schema::{ConfClient, ConfValue, RegistryScope};
use ui::Widget;

use crate::{layout, rdp_config as config};

pub fn build(parent: &ui::ScrollView, watch: &mut Option<FingerprintWatch>) -> u32 {
    let policy = config::load();
    let editable = process::getuid() == 0;
    let panel = ui::View::new();
    panel.set_dock(ui::DOCK_TOP);
    panel.set_auto_size(true);
    panel.set_color(layout::bg());
    layout::build_page_header(
        &panel,
        t("Remote Desktop (RDP)"),
        t("Only the signed-in user can share their active desktop."),
    );

    let card = layout::build_auto_card(&panel);
    let access = t("Allow remote access");
    let row = layout::build_setting_row(&card, access, true);
    let enabled = layout::add_toggle_to_row(&row, policy.enabled);
    enabled.set_tooltip(access);
    enabled.set_enabled(editable);

    layout::build_separator(&card);
    let row = layout::build_setting_row(&card, t("Port"), false);
    let port = ui::TextField::new();
    port.set_dock(ui::DOCK_RIGHT);
    port.set_size(110, 30);
    port.set_margin(8, 7, 0, 7);
    port.set_text(&format!("{}", policy.port));
    port.set_tooltip(t("RDP port (1–65535)"));
    port.set_enabled(editable);
    row.add(&port);

    layout::build_separator(&card);
    let avc_label = t("Allow software H.264 (experimental)");
    let row = layout::build_setting_row(&card, avc_label, false);
    let software_avc = layout::add_toggle_to_row(&row, policy.software_avc);
    software_avc.set_enabled(editable);
    software_avc.set_tooltip(t(
        "Can increase bandwidth and CPU use. Requires an AVC420 client.",
    ));

    layout::section_title(&panel, t("Allowed local users"));
    note(
        &panel,
        t("Connections require TLS and a non-empty local password."),
    );
    let users = config::local_users();
    let mut choices = Vec::new();
    if users.is_empty() {
        note(&panel, t("No local users available."));
    } else {
        let card = layout::build_auto_card(&panel);
        for account in users {
            if !choices.is_empty() {
                layout::build_separator(&card);
            }
            let check = ui::Checkbox::new(&format!("{}  (UID {})", account.1, account.0));
            check.set_dock(ui::DOCK_TOP);
            check.set_size(460, 28);
            check.set_margin(20, 7, 20, 7);
            check.set_text_color(layout::text());
            check.set_state(u32::from(policy.users.contains(&account)));
            check.set_enabled(editable);
            card.add(&check);
            choices.push((account, check));
        }
    }

    if editable {
        let actions = ui::View::new();
        actions.set_dock(ui::DOCK_TOP);
        actions.set_size(500, 32);
        actions.set_margin(24, 8, 24, 4);
        let apply = ui::Button::new(t("Apply"));
        apply.set_dock(ui::DOCK_RIGHT);
        apply.set_size(124, 32);
        actions.add(&apply);
        panel.add(&actions);
        let status = note(&panel, "");
        apply.on_click(move |_| {
            let mut buf = [0u8; 16];
            let n = port.get_text(&mut buf) as usize;
            let number = buf
                .get(..n)
                .and_then(|b| core::str::from_utf8(b).ok())
                .and_then(config::parse_port);
            let Some(port) = number else {
                report(&status, t("Enter a port from 1 to 65535."), false);
                return;
            };
            let policy = config::Policy {
                enabled: enabled.get_state() != 0,
                software_avc: software_avc.get_state() != 0,
                port,
                users: choices
                    .iter()
                    .filter(|(_, check)| check.get_state() != 0)
                    .map(|(account, _)| account.clone())
                    .collect(),
            };
            if policy.enabled && policy.users.is_empty() {
                report(&status, t("Select at least one local user."), false);
            } else if !config::save(&policy) {
                report(&status, t("Could not save remote access settings."), false);
            } else if !reload() {
                report(
                    &status,
                    t("Saved. The RDP service could not be notified."),
                    false,
                );
            } else {
                report(&status, t("Saved. RDP reload requested."), true);
            }
        });
    } else {
        note(&panel, t("Only root can change remote access settings."));
    }

    layout::section_title(&panel, t("TLS certificate fingerprint (SHA-256)"));
    let lines = [note(&panel, "").id(), note(&panel, "").id()];
    *watch = FingerprintWatch::start(lines);
    show_fingerprint(lines);
    parent.add(&panel);
    panel.id()
}

const FINGERPRINT: &str = "rdpd/fingerprint";

/// Keep the daemon's current certificate visible without repeatedly issuing
/// registry queries while the page is idle.
pub struct FingerprintWatch {
    client: ConfClient,
    watch: u32,
    timer: u32,
    lines: [u32; 2],
}

impl FingerprintWatch {
    fn start(lines: [u32; 2]) -> Option<Self> {
        let mut client = ConfClient::connect("settings").ok()?;
        let watch = client.watch(RegistryScope::System, FINGERPRINT).ok()?;
        let timer = ui::set_timer_raw(500, poll_fingerprint, 0);
        Some(Self {
            client,
            watch,
            timer,
            lines,
        })
    }
}

impl Drop for FingerprintWatch {
    fn drop(&mut self) {
        ui::kill_timer(self.timer);
        let _ = self.client.unwatch(self.watch);
    }
}

extern "C" fn poll_fingerprint(_: u32, _: u32, _: u64) {
    let state = crate::app();
    let Some(watch) = state.rdp_watch.as_mut() else {
        return;
    };
    match watch.client.poll_event(0) {
        Ok(None) => {}
        Ok(Some(_)) => show_fingerprint(watch.lines),
        Err(_) => {
            show_fingerprint(watch.lines);
            state.rdp_watch = None;
        }
    }
}

fn fingerprint() -> Option<String> {
    let mut client = ConfClient::connect("settings").ok()?;
    let item = client.get(RegistryScope::System, FINGERPRINT).ok()?;
    let ConfValue::String(raw) = item.value? else {
        return None;
    };
    config::format_fingerprint(&raw)
}

fn show_fingerprint(ids: [u32; 2]) {
    let lines = ids.map(ui::Control::from_id);
    if let Some(value) = fingerprint() {
        // Two groups of sixteen bytes each, with the whole digest as a tooltip.
        lines[0].set_text(&value[..47]);
        lines[1].set_text(&value[48..]);
        for line in lines {
            line.set_tooltip(&value);
        }
    } else {
        lines[0].set_text(t("No certificate fingerprint available."));
        lines[1].set_text("");
        for line in lines {
            line.set_tooltip("");
        }
    }
}

fn note(panel: &ui::View, text: &str) -> ui::Label {
    let label = ui::Label::new(text);
    label.set_dock(ui::DOCK_TOP);
    label.set_size(500, 20);
    label.set_auto_size(true);
    label.set_margin(26, 4, 24, 6);
    label.set_font_size(12);
    label.set_text_color(layout::text_dim());
    label.set_tooltip(text);
    panel.add(&label);
    label
}

fn report(status: &ui::Label, message: &str, success: bool) {
    let theme = ui::theme::colors();
    status.set_text_color(if success {
        theme.success
    } else {
        theme.destructive
    });
    status.set_text(message);
    status.set_tooltip(message);
}

fn reload() -> bool {
    const REQUEST: &[u8] = b"reload\n";
    // Named pipes belong to the daemon. Closing one here would destroy it.
    let pipe = ipc::pipe_open("rdpd");
    pipe != 0 && pipe != u32::MAX && ipc::pipe_write(pipe, REQUEST) == REQUEST.len() as u32
}
