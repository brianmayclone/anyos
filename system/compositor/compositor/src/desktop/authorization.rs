//! Trusted system prompt. It has no client window, IPC input, accessibility
//! text, clipboard or command line. Credential bytes stay in the compositor.
use super::{
    theme::{is_light, scale_factor, FONT_ID, FONT_ID_BOLD},
    Desktop,
};
use crate::compositor::alpha_blend;
use crate::keys::{encode_scancode, KEY_BACKSPACE, KEY_ENTER, KEY_ESCAPE, KEY_TAB};
use alloc::{string::String, vec, vec::Vec};
use anyos_std::{
    authorization::{Action, Prompt},
    ui::window::{font_measure, font_render_buf},
};

#[path = "../../../shared/src/marks.rs"]
#[allow(dead_code)]
mod marks;

const W: u32 = 456;
const H: u32 = 326;
const ICON: u32 = 68;
const MANAGER: &[u8] = include_bytes!("../../../../../apps/lxemanager/Icon.ico");
const STORE: &[u8] = include_bytes!("../../../../../apps/store/Icon.ico");
const PACKAGES: &[u8] = include_bytes!("../../../../../sysroot/System/media/icons/apps/anypkg.ico");
const TERMINAL: &[u8] = include_bytes!("../../../../utilities/terminal/Icon.ico");
const SETTINGS: &[u8] = include_bytes!("../../../settings/Icon.ico");
const STUDIO: &[u8] = include_bytes!("../../../../../apps/anycode/Icon.ico");
pub(super) struct Dialog {
    prompt: Prompt,
    /// Percent, as the display had it when the question came up
    scale: u32,
    layer: u32,
    shades: Vec<u32>,
    icon: Vec<u32>,
    x: i32,
    y: i32,
    fields: [u8; 160],
    password: bool,
    failed: bool,
    done: bool,
}

impl Drop for Dialog {
    fn drop(&mut self) {
        for byte in &mut self.fields {
            unsafe { core::ptr::write_volatile(byte, 0) };
        }
    }
}

impl Desktop {
    pub(crate) fn poll_authorization(&mut self, pending: Option<Prompt>) -> bool {
        if self.approval.as_ref().map(|d| d.prompt) == pending {
            return false;
        }
        if let Some(old) = self.approval.take() {
            self.compositor.remove_layer(old.layer);
            for &id in &old.shades {
                self.compositor.remove_layer(id);
            }
            self.compositor.damage_all();
        }
        if let Some(prompt) = pending {
            let output = self.compositor.output_at(self.mouse_x, self.mouse_y);
            // All of it has to be on the screen.
            let scale = scale_factor()
                .min(output.fb_width * 100 / W)
                .min(output.fb_height * 100 / H);
            let (w, h) = (px(W as i32, scale) as u32, px(H as i32, scale) as u32);
            let x = output.virtual_x + (output.fb_width as i32 - w as i32) / 2;
            let y = output.virtual_y + (output.fb_height as i32 - h as i32) / 2;
            let mut shades = Vec::new();
            for index in 0..self.compositor.outputs.len() {
                let output = &self.compositor.outputs[index];
                let pos = (
                    output.virtual_x,
                    output.virtual_y,
                    output.fb_width,
                    output.fb_height,
                );
                let shade = self.compositor.add_layer(pos.0, pos.1, pos.2, pos.3, false);
                if let Some(p) = self.compositor.layer_pixels(shade) {
                    p.fill(0x94080c16);
                }
                shades.push(shade);
            }
            let layer = self.compositor.add_layer(x, y, w, h, false);
            if let Some(surface) = self.compositor.get_layer_mut(layer) {
                surface.has_shadow = true;
            }
            let icon = icon(prompt.system_image, scale);
            let mut fields = [0; 160];
            fields[..4].copy_from_slice(b"root");
            // An administrator knows the own password, maybe not that of root.
            let uid = anyos_std::process::getuid();
            if uid != 0 && anyos_std::process::getgid() == 0 {
                let mut name = [0; 32];
                let n = anyos_std::process::getusername(uid, &mut name) as usize;
                if (1..32).contains(&n) {
                    name[n..].fill(0);
                    fields[..32].copy_from_slice(&name);
                }
            }
            self.approval = Some(Dialog {
                prompt,
                scale,
                layer,
                shades,
                icon,
                x,
                y,
                fields,
                password: true,
                failed: false,
                done: false,
            });
            self.paint_authorization();
        }
        true
    }

    pub(crate) fn raise_authorization(&mut self) {
        if let Some(d) = &self.approval {
            if self
                .compositor
                .layers
                .last()
                .is_some_and(|layer| layer.id == d.layer)
            {
                return;
            }
            for &id in &d.shades {
                self.compositor.raise_layer(id);
            }
            self.compositor.raise_layer(d.layer);
        }
    }

    pub(super) fn approval_input(&mut self, key: Option<(u32, u32)>) {
        let Some(d) = &mut self.approval else {
            return;
        };
        if d.done {
            return;
        }
        if let Some((scan, ch)) = key {
            match encode_scancode(scan) {
                KEY_ESCAPE => d.cancel(),
                KEY_TAB => d.password = !d.password,
                KEY_ENTER if !d.password => d.password = true,
                KEY_ENTER => d.attempt(),
                KEY_BACKSPACE => d.edit(None),
                _ => {
                    if let Some(c) = char::from_u32(ch).filter(|c| !c.is_control()) {
                        d.edit(Some(c));
                    }
                }
            }
        } else {
            let at = |distance: i32| distance * 100 / d.scale as i32;
            match (at(self.mouse_x - d.x), at(self.mouse_y - d.y)) {
                (28..=427, 135..=173) => d.password = false,
                (28..=427, 201..=239) => d.password = true,
                (28..=221, 264..=301) => d.cancel(),
                (234..=427, 264..=301) => d.attempt(),
                _ => {}
            }
        }
        self.paint_authorization();
    }

    fn paint_authorization(&mut self) {
        let Some(d) = &self.approval else {
            return;
        };
        if let Some(p) = self.compositor.layer_pixels(d.layer) {
            d.draw(p);
        } else {
            d.prompt.cancel();
        }
        self.compositor.mark_layer_dirty(d.layer);
    }
}

impl Dialog {
    fn cancel(&mut self) {
        self.prompt.cancel();
        self.done = true;
    }

    fn attempt(&mut self) {
        self.failed = self.prompt.retry_required(&mut self.fields);
        self.done = !self.failed;
        self.password = true;
    }

    fn edit(&mut self, ch: Option<char>) {
        let bytes = if self.password {
            &mut self.fields[32..]
        } else {
            &mut self.fields[..32]
        };
        let n = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
        if let Some(c) = ch {
            if n + c.len_utf8() < bytes.len() {
                c.encode_utf8(&mut bytes[n..]);
            }
        } else if let Some((i, _)) = core::str::from_utf8(&bytes[..n])
            .ok()
            .and_then(|s| s.char_indices().next_back())
        {
            bytes[i..n].fill(0);
        }
        self.failed = false;
    }

    fn draw(&self, pixels: &mut [u32]) {
        let tr = anyos_std::i18n::either;
        let (bg, rim, fg, secondary, field, border, button, focus) = if is_light() {
            (
                0xfffafafd, 0xffdbdce3, 0xff161821, 0xff525660, 0xffffffff, 0xffc7c9d1, 0xffe6e7ed,
                0xff0079ef,
            )
        } else {
            (
                0xff25262b, 0xff505158, 0xfffcfcfe, 0xffc3c4cc, 0xff191a1f, 0xff4b4d55, 0xff414349,
                0xff459dff,
            )
        };
        let (message, verb) = match self.prompt.action {
            Action::LinuxRuntime => (
                tr(
                    "Install LXE for all users.",
                    "LXE für alle Benutzer installieren.",
                ),
                tr("Install", "Installieren"),
            ),
            Action::LinuxSetup => (
                tr(
                    "Install LXE and a Linux program.",
                    "LXE und ein Linux-Programm installieren.",
                ),
                tr("Install", "Installieren"),
            ),
            Action::WindowsRuntime => (
                tr(
                    "Install or update the WXE runtime.",
                    "WXE installieren oder aktualisieren.",
                ),
                tr("Authorize", "Erlauben"),
            ),
            Action::LinuxPackages => (
                tr(
                    "Change shared Linux packages.",
                    "Gemeinsame Linux-Pakete ändern.",
                ),
                tr("Authorize", "Erlauben"),
            ),
            Action::LinuxRepair => (
                tr(
                    "Repair the shared LXE installation.",
                    "LXE für alle Benutzer reparieren.",
                ),
                tr("Repair", "Reparieren"),
            ),
            Action::LinuxRemoval => (
                tr(
                    "Remove LXE and its shared data.",
                    "LXE und zugehörige Daten löschen.",
                ),
                tr("Remove", "Entfernen"),
            ),
            Action::WindowsRepair => (
                tr(
                    "Repair the shared WXE installation.",
                    "WXE für alle Benutzer reparieren.",
                ),
                tr("Repair", "Reparieren"),
            ),
            Action::InstallDriver => (
                tr(
                    "It gets full access to this computer.",
                    "Er erhält vollen Zugriff auf den Computer.",
                ),
                tr("Install", "Installieren"),
            ),
            Action::RemoveDriver => (
                tr(
                    "It no longer starts with this computer.",
                    "Er startet nicht mehr mit dem Computer.",
                ),
                tr("Remove", "Entfernen"),
            ),
            Action::DriverVisit => (
                tr(
                    "Show devices to a developer, restart.",
                    "Geräte übermitteln, Rechner neu starten.",
                ),
                tr("Authorize", "Erlauben"),
            ),
            Action::Applications => (
                tr(
                    "Change the applications of all users.",
                    "Programme für alle Benutzer ändern.",
                ),
                tr("Authorize", "Erlauben"),
            ),
        };
        // LXE puts what it does before the names.
        let (deed, packages) = self.prompt.subject().split_once(' ').unwrap_or_default();
        let about = match self.prompt.action {
            Action::InstallDriver if self.prompt.system_image == 30 => tr("Keep after the visit:", "Nach dem Besuch behalten:"),
            Action::InstallDriver => tr("Install the driver", "Treiber installieren:"),
            Action::RemoveDriver => tr("Remove the driver", "Treiber entfernen:"),
            Action::LinuxPackages | Action::LinuxSetup => match deed {
                "install" => tr("Install for Linux:", "Für Linux installieren:"),
                "remove" => tr("Remove from Linux:", "Aus Linux entfernen:"),
                _ => "",
            },
            _ => "",
        };
        let verb = match (self.prompt.action, deed) {
            (Action::LinuxPackages, "install") => tr("Install", "Installieren"),
            (Action::LinuxPackages, "remove") => tr("Remove", "Entfernen"),
            (Action::InstallDriver, _) if self.prompt.system_image == 30 => tr("Keep", "Behalten"),
            _ => verb,
        };
        let app = match self.prompt.system_image {
            1 => "LXE Manager",
            2 => "App Store",
            3 => "Terminal",
            4 => "LXE",
            5 => "WXE",
            13 => tr("Own Drivers", "Eigene Treiber"),
            14 => tr("Settings", "Einstellungen"),
            15 => tr("macOS Apps", "macOS-Programme"),
            16 => "anyOS Studio",
            30 => "Remote Driver Assistance",
            20 => tr("App Installer", "App-Installation"),
            _ => tr("Unknown application", "Unbekanntes Programm"),
        };
        pixels.fill(0);
        let p = &mut Page { pixels, w: W, h: H, scale: self.scale };
        let scale = self.scale;
        panel(p, 0, 0, W, H, 21, rim);
        panel(p, 1, 1, W - 2, H - 2, 20, bg);
        for (i, &pixel) in self.icon.iter().enumerate() {
            let side = px(ICON as i32, scale) as usize;
            let (x, y) = (px(28, scale) as usize, px(21, scale) as usize);
            let at = (y + i / side) * px(W as i32, scale) as usize + x + i % side;
            p.pixels[at] = alpha_blend(pixel, p.pixels[at]);
        }
        // Local lock badge with a recessed rim. The application cannot
        // supply any part of the approval surface or its labels.
        panel(p, 70, 62, 32, 32, 16, bg);
        panel(p, 72, 64, 28, 28, 14, 0xff086ce5);
        lock(p, 79, 69, 0xffffffff, 0xff086ce5);
        text(p, 116, 29, 21, fg, app);
        if about.is_empty() {
            text(p, 116, 60, 15, secondary, message);
        } else {
            // The kernel allows only plain ASCII names here.
            let linux = matches!(self.prompt.action, Action::LinuxPackages | Action::LinuxSetup);
            let name = if linux && !deed.is_empty() { packages } else { self.prompt.subject() };
            let whole = alloc::format!("{about} {name}");
            let small = lines(&whole, scale);
            if small.len() == 1 {
                let size = if width(15, &whole, scale) <= px(310, scale) { 15 } else { 13 };
                text(p, 116, 57, size, fg, &small[0]);
                text(p, 116, 79, 13, secondary, message);
            } else {
                // All names count more than the general sentence.
                for (y, line) in [53, 69, 85].into_iter().zip(small) {
                    text(p, 116, y, 13, fg, &line);
                }
            }
        }
        panel(p, 28, 106, 400, 1, 0, border);
        for (y, label, active) in [
            (
                136,
                tr("Administrator account", "Administratorkonto"),
                !self.password,
            ),
            (202, tr("Password", "Passwort"), self.password),
        ] {
            text(p, 28, y - 21, 13, secondary, label);
            if active {
                panel(p, 26, y - 2, 404, 42, 11, alpha_blend(0x414891ff, bg));
            }
            panel(p, 28, y, 400, 38, 9, if active { focus } else { border });
            panel(p, 29, y + 1, 398, 36, 8, field);
        }
        let name = self.fields[..32]
            .split(|b| *b == 0)
            .next()
            .unwrap_or_default();
        let name = core::str::from_utf8(name).unwrap_or("");
        let mut shown = name;
        while width(15, shown, scale) > px(360, scale) {
            shown = &shown[shown.chars().next().unwrap().len_utf8()..];
        }
        text(p, 42, 146, 15, fg, shown);
        let n = self.fields[32..].iter().take_while(|&&b| b != 0).count();
        let dots = core::str::from_utf8(&self.fields[32..32 + n])
            .unwrap_or("")
            .chars()
            .count()
            .min(39);
        for i in 0..dots {
            panel(p, 43 + i as i32 * 9, 218, 6, 6, 3, fg);
        }
        let caret = if self.password {
            (43 + dots as i32 * 9, 212)
        } else {
            (43 + width(15, shown, scale) * 100 / scale as i32, 146)
        };
        panel(p, caret.0, caret.1, 2, 18, 1, focus);
        if self.failed {
            mark(p, 35, 251);
            text(
                p,
                48,
                244,
                12,
                fg,
                tr(
                    "Check the administrator name and password.",
                    "Administratorkonto und Passwort prüfen.",
                ),
            );
        }
        panel(p, 28, 264, 194, 38, 10, button);
        let accent = if self.prompt.action == Action::LinuxRemoval {
            0xffcc3434
        } else {
            0xff0879ee
        };
        panel(p, 234, 264, 194, 38, 10, accent);
        for (cx, label, color) in [
            (125, tr("Cancel", "Abbrechen"), fg),
            (331, verb, 0xffffffff),
        ] {
            let (w, h) = font_measure(FONT_ID, px(15, scale) as u16, label);
            let half = |length: u32| length as i32 * 50 / scale as i32;
            text(p, cx - half(w), 283 - half(h), 15, color, label);
        }
    }
}

/// Breaks between names. A name that is wider than a line ends with an ellipsis.
fn lines(whole: &str, scale: u32) -> Vec<String> {
    let fits = |line: &str| width(13, line, scale) <= px(310, scale);
    let mut lines: Vec<String> = Vec::new();
    for word in whole.split(' ') {
        if let Some(last) = lines.last_mut() {
            let longer = alloc::format!("{last} {word}");
            if fits(&longer) {
                *last = longer;
                continue;
            }
        }
        let (mut shown, mut line) = (word, String::from(word));
        while !fits(&line) && !shown.is_empty() {
            shown = &shown[..shown.len() - 1];
            line = alloc::format!("{shown}…");
        }
        lines.push(line);
    }
    lines
}

/// Pixels of a length on the display
fn px(length: i32, scale: u32) -> i32 {
    (length * scale as i32 + 50) / 100
}

/// Width of a text in pixels of the display
fn width(size: i32, label: &str, scale: u32) -> i32 {
    font_measure(FONT_ID, px(size, scale) as u16, label).0 as i32
}

/// What is drawn on. Places and lengths are those at 100 %.
struct Page<'a> {
    pixels: &'a mut [u32],
    w: u32,
    h: u32,
    scale: u32,
}

fn text(p: &mut Page, x: i32, y: i32, size: u16, color: u32, label: &str) {
    font_render_buf(
        if size > 16 { FONT_ID_BOLD } else { FONT_ID },
        px(size as i32, p.scale) as u16,
        p.pixels,
        px(p.w as i32, p.scale) as u32,
        px(p.h as i32, p.scale) as u32,
        px(x, p.scale),
        px(y, p.scale),
        color,
        label,
    );
}

/// Cross in a circle for a failed attempt, around a point
fn mark(p: &mut Page, cx: i32, cy: i32) {
    let scale = p.scale as i32;
    let (cx, cy, reach) = (px(cx, p.scale), px(cy, p.scale), px(marks::REACH, p.scale));
    let row = px(p.w as i32, p.scale);
    for y in -reach..=reach {
        for x in -reach..=reach {
            let hits = (0..16)
                .filter(|n| {
                    let at = |pixel: i32, part: i32| (pixel * 16 + part * 4 + 2) * 100 / scale;
                    marks::failed(at(x, n % 4), at(y, n / 4))
                })
                .count() as u32;
            let at = ((cy + y) * row + cx + x) as usize;
            p.pixels[at] = alpha_blend(hits * 255 / 16 << 24 | 0xff453a, p.pixels[at]);
        }
    }
}

fn lock(p: &mut Page, x: i32, y: i32, fg: u32, bg: u32) {
    panel(p, x + 2, y, 10, 14, 5, fg);
    panel(p, x + 4, y + 2, 6, 11, 3, bg);
    panel(p, x, y + 7, 14, 11, 3, fg);
    panel(p, x + 6, y + 10, 2, 5, 1, bg);
}

// A 4x4 coverage mask is needed only inside the four small corner squares.
fn panel(p: &mut Page, x: i32, y: i32, w: u32, h: u32, r: u32, color: u32) {
    // Edges at the same place stay at the same place.
    let end = |start: i32, length: u32| px(start + length as i32, p.scale);
    let (w, h) = ((end(x, w) - px(x, p.scale)) as u32, (end(y, h) - px(y, p.scale)) as u32);
    let (x, y, r) = (px(x, p.scale), px(y, p.scale), px(r as i32, p.scale) as u32);
    let r = r.min(w / 2).min(h / 2);
    let line = px(p.w as i32, p.scale) as usize;
    for j in 0..h {
        let dy = j.min(h - 1 - j);
        let offset = (j + y as u32) as usize * line + x as usize;
        let row = &mut p.pixels[offset..offset + w as usize];
        if dy >= r {
            row.fill(color);
            continue;
        }
        row[r as usize..(w - r) as usize].fill(color);
        for dx in 0..r {
            let mut count = 0;
            for a in 0..4 {
                for b in 0..4 {
                    let u = (r - dx) * 8 - 2 * a - 1;
                    let v = (r - dy) * 8 - 2 * b - 1;
                    count += u32::from(u * u + v * v <= r * r * 64);
                }
            }
            let src = (color & 0x00ffffff) | (((count * 255 + 8) / 16) << 24);
            for i in [dx as usize, (w - 1 - dx) as usize] {
                row[i] = if row[i] == 0 {
                    src
                } else {
                    alpha_blend(src, row[i])
                };
            }
        }
    }
}

fn icon(image: u32, scale: u32) -> Vec<u32> {
    let side = px(ICON as i32, scale) as u32;
    let source = match image {
        1 | 4 => MANAGER,
        2 => STORE,
        3 => TERMINAL,
        14 => SETTINGS,
        16 => STUDIO,
        20 => PACKAGES,
        _ => return system_tile(image, scale),
    };
    let Some(info) = libimage_client::probe_ico_size(source, side) else {
        return system_tile(image, scale);
    };
    let mut pixels = vec![0; (info.width * info.height) as usize];
    let mut scratch = vec![0; info.scratch_needed as usize];
    let mut scaled = vec![0; (side * side) as usize];
    if libimage_client::decode_ico_size(source, side, &mut pixels, &mut scratch).is_ok()
        && libimage_client::scale_image(
            &pixels,
            info.width,
            info.height,
            &mut scaled,
            side,
            side,
            libimage_client::MODE_CONTAIN,
        )
    {
        scaled
    } else {
        system_tile(image, scale)
    }
}

fn system_tile(image: u32, scale: u32) -> Vec<u32> {
    let side = px(ICON as i32, scale) as usize;
    let mut pixels = vec![0; side * side];
    let tile = &mut Page { pixels: &mut pixels, w: ICON, h: ICON, scale };
    panel(
        tile,
        2,
        2,
        64,
        64,
        15,
        if image == 5 { 0xff097cdf } else { 0xff626773 },
    );
    if image == 5 {
        for x in [15, 36] {
            for y in [15, 36] {
                panel(tile, x, y, 17, 17, 1, 0xffffffff);
            }
        }
    } else {
        text(tile, 19, 17, 26, 0xffffffff, ".a");
    }
    pixels
}
