// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Built-in page registration and user identity resolution.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n;

use crate::types::*;

// ── Built-in page definitions ───────────────────────────────────────────────

pub fn builtin_pages() -> Vec<PageEntry> {
    let mut m = Vec::new();
    use BuiltinId::*;
    let entries = [
        (Dashboard, "Dashboard", "home", "", "overview system computer übersicht"),
        (Profile, "Profile", "user", "", "account user password konto benutzer passwort active directory domain domäne ldap sysvol"),
        (General, "General", "settings", "", "language time date hostname sprache zeit datum name"),
        (Update, "Software Update", "refresh", "", "upgrade version software aktualisieren"),
        (Display, "Display", "device-desktop", "Desktop", "resolution screen monitor scale dpi wallpaper color theme dark light schrift hintergrund auflösung skalierung bildschirm"),
        (Dock, "Dock", "layout-bottombar", "Desktop", "position zoom auto hide icons ausblenden symbole"),
        (Rdp, "Remote Desktop (RDP)", "screen-share", "Desktop", "rdp remote desktop remote access screen sharing fernzugriff fernsteuerung bildschirmfreigabe port 3389 tls"),
        (Apps, "Apps", "apps", "Desktop", "applications permissions programmes anwendungen berechtigungen"),
        (FileTypes, "File Types", "file", "Desktop", "default programs open with extension double click dateitypen standardprogramme öffnen endung doppelklick web browser standardbrowser internet"),
        (Devices, "Devices", "devices", "Hardware", "drivers hardware usb pci graphics treiber geräte"),
        (Bluetooth, "Bluetooth", "bluetooth", "Hardware", "bluetooth pairing headset headphones kopplung koppeln maus tastatur kopfhörer"),
        (Network, "Network", "world", "Hardware", "internet ethernet ip dhcp dns netzwerk"),
        (Certificates, "Certificates", "shield-lock", "Hardware", "tls ssl https trust exception zertifikat vertrauen ausnahme server sicherheit"),
        (Sound, "Sound", "volume", "Hardware", "audio volume speaker lautstärke ton"),
        (Mouse, "Mouse", "mouse", "Hardware", "pointer speed cursor scroll maus zeiger"),
        (Keyboard, "Keyboard Shortcuts", "keyboard", "Hardware", "hotkey shortcut tastatur kürzel"),
        (Power, "Power", "bolt", "Hardware", "energy battery sleep standby energie akku"),
    ];
    for (id, name, icon, group, keywords) in entries {
        m.push(PageEntry {
            id, name: String::from(i18n::t(name)), icon, group, keywords, panel_id: 0,
        });
    }
    m
}

// ── User identity ───────────────────────────────────────────────────────────

/// Resolve the current user's identity (uid, username, home directory).
pub fn resolve_user() -> (u16, String, String) {
    let uid = anyos_std::process::getuid();

    let mut name_buf = [0u8; 64];
    let nlen = anyos_std::process::getusername(uid, &mut name_buf);
    let username = if nlen != u32::MAX && nlen > 0 {
        core::str::from_utf8(&name_buf[..nlen as usize])
            .unwrap_or("root")
            .into()
    } else {
        String::from("root")
    };

    let mut home_buf = [0u8; 256];
    let hlen = anyos_std::env::get("HOME", &mut home_buf);
    let home = if hlen != u32::MAX && hlen > 0 {
        core::str::from_utf8(&home_buf[..hlen as usize])
            .unwrap_or("/tmp")
            .into()
    } else {
        format!("/Users/{}", username)
    };

    (uid, username, home)
}
