//! Trusted system prompt. It has no client window, IPC input, accessibility
//! text, clipboard or command line. Credential bytes stay in the compositor.
mod page;
mod purpose;
mod question;
mod visible_text;
mod wording;

use super::{
    theme::{is_light, scale_factor, FONT_ID},
    Desktop,
};
use crate::compositor::alpha_blend;
use crate::keys::{encode_scancode, KEY_BACKSPACE, KEY_ENTER, KEY_DOWN, KEY_ESCAPE, KEY_PAGE_DOWN, KEY_PAGE_UP, KEY_SPACE, KEY_TAB, KEY_UP};
use alloc::{string::String, vec, vec::Vec};
use anyos_std::{
    authorization::{Action, Prompt},
    ui::window::font_measure,
};

use page::*;

mod commands;

const W: u32 = 480;
/// At least this much stays free above and below.
const EDGE: i32 = 10;
/// Space at the sides, and the width between them
const SIDE: i32 = 28;
const INNER: i32 = W as i32 - 2 * SIDE;
/// Beside the picture
const TEXT: i32 = 114;
/// The details with their caption
const DETAILS: i32 = 122;
/// An account field with its caption
const FIELD: i32 = 66;
/// Between the two buttons
const HALF: i32 = (INNER - 12) / 2;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Focus {
    Name,
    Password,
    /// The switch for the details. No key agrees to anything there.
    Details,
}

pub(super) struct Dialog {
    prompt: Prompt,
    question: question::Question,
    /// Percent, as the display had it when the question came up
    scale: u32,
    layer: u32,
    shades: Vec<u32>,
    icon: Vec<u32>,
    x: i32,
    y: i32,
    fields: [u8; 160],
    focus: Focus,
    /// Whether the details are visible. Every question begins without them.
    open: bool,
    failed: bool,
    done: bool,
    /// The answer that Enter gives to `Action::Commands`, and when it came up
    answer: commands::Answer,
    since: u32,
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
            self.let_go();
            let output = self.compositor.output_at(self.mouse_x, self.mouse_y);
            let most = scale_factor().min(output.fb_width * 100 / W);
            let Some(mut question) = question::Question::new(&prompt, most) else {
                // Never a question without what it is about
                prompt.cancel();
                return true;
            };
            // All of it has to be on the screen, also with the details.
            let scale = most.min(output.fb_height * 100 / (question.height(prompt.action, true) + 2 * EDGE) as u32);
            if scale != most {
                let Some(smaller) = question::Question::new(&prompt, scale) else {
                    prompt.cancel();
                    return true;
                };
                question = smaller;
            }
            let height = question.height(prompt.action, false);
            let (w, h) = (px(W as i32, scale) as u32, px(height, scale) as u32);
            let x = output.virtual_x + (output.fb_width as i32 - w as i32) / 2;
            // The details open downwards, so that nothing above them moves.
            let room = output.fb_height as i32 - px(question.height(prompt.action, true) + EDGE, scale);
            let y = output.virtual_y + ((output.fb_height as i32 - h as i32) / 2).min(room).max(0);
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
            let icon = icon(question::Question::picture(&prompt), scale);
            let mut fields = [0; 160];
            fields[..4].copy_from_slice(b"root");
            // An administrator knows the own password, maybe not that of root.
            let uid = anyos_std::process::getuid();
            if let Some(name) = Some(question.account.as_bytes()).filter(|n| (1..32).contains(&n.len())) {
                fields[..32].fill(0);
                fields[..name.len()].copy_from_slice(name);
            } else if uid != 0 && anyos_std::users::is_administrator() {
                let mut name = [0; 32];
                let n = anyos_std::process::getusername(uid, &mut name) as usize;
                if (1..32).contains(&n) {
                    name[n..].fill(0);
                    fields[..32].copy_from_slice(&name);
                }
            } else if let Some(name) = Some(prompt).filter(|_| uid != 0).and_then(|p| p.administrator()) {
                fields[..32].copy_from_slice(&name);
            }
            self.approval = Some(Dialog {
                prompt,
                question,
                scale,
                layer,
                shades,
                icon,
                x,
                y,
                fields,
                focus: Focus::Password,
                open: false,
                failed: false,
                done: false,
                answer: commands::Answer::No,
                since: anyos_std::sys::uptime_ms(),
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
        if let Some((scan, _)) = key.filter(|_| d.open) {
            let page = question::LINES as i32 - 1;
            let step = match encode_scancode(scan) {
                KEY_UP => -1,
                KEY_DOWN => 1,
                KEY_PAGE_UP => -page,
                KEY_PAGE_DOWN => page,
                _ => 0,
            };
            if step != 0 {
                d.question.scroll(step);
                self.paint_authorization();
                return;
            }
        }
        let at = |distance: i32| distance * 100 / d.scale as i32;
        let place = (at(self.mouse_x - d.x), at(self.mouse_y - d.y));
        let pressed = key.map(|(scan, _)| encode_scancode(scan));
        let switch = match pressed {
            Some(key) => d.focus == Focus::Details && matches!(key, KEY_SPACE | KEY_ENTER),
            None => d.on_switch(place),
        };
        if switch {
            d.open = !d.open;
            d.question.first = 0;
            let (w, h) = (px(W as i32, d.scale) as u32, px(d.height(), d.scale) as u32);
            self.compositor.resize_layer(d.layer, w, h);
        } else if d.prompt.action == Action::Commands {
            d.answer_commands(pressed, place);
        } else if let Some((_, ch)) = key {
            d.press(pressed, ch);
        } else {
            d.click(place);
        }
        self.paint_authorization();
    }

    pub(super) fn approval_scroll(&mut self, step: i32) {
        if let Some(d) = self.approval.as_mut().filter(|d| d.open) {
            d.question.scroll(step.signum());
            self.paint_authorization();
        }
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

impl question::Question {
    /// Below the picture and the text beside it
    fn head(&self) -> i32 {
        let loss = if self.loss.is_empty() { 0 } else { self.loss.len() as i32 * 20 + 6 };
        let text = 26 + self.sentence.len() as i32 * 22 + 6 + loss + self.notes.len() as i32 * 18;
        text.max(94) + 14
    }

    /// Top of the field for the name of the account
    fn name_y(&self) -> i32 {
        self.head() + 28
    }

    fn password_y(&self) -> i32 {
        self.name_y() + if self.account.is_empty() { FIELD } else { 0 }
    }

    /// Top of the switch for the details
    fn switch_y(&self, action: Action) -> i32 {
        if action == Action::Commands { self.head() } else { self.password_y() + 68 }
    }

    fn buttons_y(&self, action: Action, open: bool) -> i32 {
        self.switch_y(action) + 34 + if open { DETAILS } else { 0 }
    }

    fn height(&self, action: Action, open: bool) -> i32 {
        self.buttons_y(action, open) + 38 + 24
    }
}

impl Dialog {
    /// Whether the kernel accepts only the account that asks
    fn fixed(&self) -> bool {
        !self.question.account.is_empty()
    }

    fn buttons_y(&self) -> i32 {
        self.question.buttons_y(self.prompt.action, self.open)
    }

    fn height(&self) -> i32 {
        self.question.height(self.prompt.action, self.open)
    }

    fn on_switch(&self, (x, y): (i32, i32)) -> bool {
        let top = self.question.switch_y(self.prompt.action);
        (SIDE - 6..SIDE + 100).contains(&x) && (top - 4..top + 24).contains(&y)
    }

    fn press(&mut self, key: Option<u32>, ch: u32) {
        match key {
            Some(KEY_ESCAPE) => self.cancel(),
            Some(KEY_TAB) => self.focus = match self.focus {
                Focus::Name => Focus::Password,
                Focus::Password => Focus::Details,
                Focus::Details if self.fixed() => Focus::Password,
                Focus::Details => Focus::Name,
            },
            _ if self.focus == Focus::Details => {}
            Some(KEY_ENTER) if self.focus == Focus::Name => self.focus = Focus::Password,
            Some(KEY_ENTER) => self.attempt(),
            Some(KEY_BACKSPACE) => self.edit(None),
            _ => {
                if let Some(c) = char::from_u32(ch).filter(|c| !c.is_control()) {
                    self.edit(Some(c));
                }
            }
        }
    }

    fn click(&mut self, (x, y): (i32, i32)) {
        let (name, password, buttons) = (self.question.name_y(), self.question.password_y(), self.buttons_y());
        let right = SIDE + INNER;
        if (buttons..buttons + 38).contains(&y) {
            if (SIDE..SIDE + HALF).contains(&x) {
                self.cancel();
            } else if (right - HALF..right).contains(&x) {
                self.attempt();
            }
        } else if (SIDE..right).contains(&x) {
            if (password..password + 38).contains(&y) {
                self.focus = Focus::Password;
            } else if !self.fixed() && (name..name + 38).contains(&y) {
                self.focus = Focus::Name;
            }
        }
    }

    /// Everything above the fields and buttons
    fn draw_head(&self, p: &mut Page, colors: &Colors) {
        let (h, scale) = (p.h, self.scale);
        panel(p, 0, 0, W, h, 21, colors.rim);
        panel(p, 1, 1, W - 2, h - 2, 20, colors.bg);
        let side = px(ICON as i32, scale) as usize;
        let (left, top) = (px(SIDE, scale) as usize, px(24, scale) as usize);
        for (i, &pixel) in self.icon.iter().enumerate() {
            let at = (top + i / side) * px(W as i32, scale) as usize + left + i % side;
            p.pixels[at] = alpha_blend(pixel, p.pixels[at]);
        }
        if self.prompt.action != Action::Commands {
            // Local lock badge with a recessed rim. The application cannot
            // supply any part of the approval surface or its labels.
            panel(p, 70, 65, 32, 32, 16, colors.bg);
            panel(p, 72, 67, 28, 28, 14, 0xff086ce5);
            lock(p, 79, 72, 0xffffffff, 0xff086ce5);
        }
        let mut y = 26;
        for line in &self.question.sentence {
            text(p, TEXT, y, 16, colors.fg, line);
            y += 22;
        }
        y += 6;
        if !self.question.loss.is_empty() {
            caution(p, TEXT + 8, y + 9);
            for line in &self.question.loss {
                text(p, TEXT + question::SIGN, y, question::LOSS as u16, colors.fg, line);
                y += 20;
            }
            y += 6;
        }
        for line in &self.question.notes {
            text(p, TEXT, y, 13, colors.secondary, line);
            y += 18;
        }
    }

    /// The switch, and the details if they are open
    fn draw_details(&self, p: &mut Page, colors: &Colors) {
        let top = self.question.switch_y(self.prompt.action);
        if self.focus == Focus::Details {
            panel(p, SIDE - 8, top - 4, 88, 28, 8, colors.focus);
            panel(p, SIDE - 6, top - 2, 84, 24, 7, colors.bg);
        }
        arrow(p, SIDE + 5, top + 10, self.open, colors.secondary);
        text(p, SIDE + 18, top + 2, 13, colors.fg, anyos_std::i18n::either("Details", "Details"));
        if !self.open {
            return;
        }
        let top = top + 32;
        text(p, SIDE, top, 13, colors.secondary, self.question.rights);
        if let Some(place) = self.question.place() {
            let end = width(13, &place, self.scale) * 100 / self.scale as i32;
            text(p, SIDE + INNER - end, top, 13, colors.secondary, &place);
        }
        panel(p, SIDE, top + 20, INNER as u32, 90, 9, colors.border);
        panel(p, SIDE + 1, top + 21, INNER as u32 - 2, 88, 8, colors.field);
        let shown = self.question.details.iter().skip(self.question.first).take(question::LINES);
        for (y, line) in (top + 25..).step_by(16).zip(shown) {
            text(p, SIDE + 14, y, 13, colors.fg, line);
        }
    }

    fn cancel(&mut self) {
        self.prompt.cancel();
        self.done = true;
    }

    fn attempt(&mut self) {
        self.failed = self.prompt.retry_required(&mut self.fields);
        self.done = !self.failed;
        self.focus = Focus::Password;
    }

    fn edit(&mut self, ch: Option<char>) {
        let bytes = if self.focus == Focus::Password {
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
        if self.prompt.action == Action::Commands {
            return self.draw_commands(pixels);
        }
        let tr = anyos_std::i18n::either;
        let colors = &Colors::now();
        let (name_y, password_y, scale) = (self.question.name_y(), self.question.password_y(), self.scale);
        pixels.fill(0);
        let p = &mut Page { pixels, w: W, h: self.height() as u32, scale };
        self.draw_head(p, colors);
        let own = if self.fixed() {
            tr("Password of {}", "Passwort von {}").replace("{}", &self.question.account)
        } else {
            String::from(tr("Password", "Passwort"))
        };
        for (y, label, active) in [
            (name_y, tr("Administrator account", "Administratorkonto"), self.focus == Focus::Name),
            (password_y, own.as_str(), self.focus == Focus::Password),
        ].into_iter().skip(usize::from(self.fixed())) {
            text(p, SIDE, y - 21, 13, colors.secondary, label);
            if active {
                panel(p, SIDE - 2, y - 2, INNER as u32 + 4, 42, 11, alpha_blend(0x414891ff, colors.bg));
            }
            panel(p, SIDE, y, INNER as u32, 38, 9, if active { colors.focus } else { colors.border });
            panel(p, SIDE + 1, y + 1, INNER as u32 - 2, 36, 8, colors.field);
        }
        let name = self.fields[..32].split(|b| *b == 0).next().unwrap_or_default();
        let mut shown = core::str::from_utf8(name).unwrap_or("");
        while width(15, shown, scale) > px(INNER - 40, scale) {
            shown = &shown[shown.chars().next().unwrap().len_utf8()..];
        }
        if !self.fixed() {
            text(p, 42, name_y + 10, 15, colors.fg, shown);
        }
        let n = self.fields[32..].iter().take_while(|&&b| b != 0).count();
        let dots = core::str::from_utf8(&self.fields[32..32 + n]).unwrap_or("").chars().count().min(42);
        for i in 0..dots {
            panel(p, 43 + i as i32 * 9, password_y + 16, 6, 6, 3, colors.fg);
        }
        let caret = match self.focus {
            Focus::Password => Some((43 + dots as i32 * 9, password_y + 10)),
            Focus::Name => Some((43 + width(15, shown, scale) * 100 / scale as i32, name_y + 10)),
            Focus::Details => None,
        };
        if let Some((x, y)) = caret {
            panel(p, x, y, 2, 18, 1, colors.focus);
        }
        if self.failed {
            mark(p, SIDE + 7, password_y + 49);
            let message = if self.fixed() {
                tr("Wrong password. Please try again.", "Falsches Passwort. Bitte noch einmal versuchen.")
            } else {
                tr("Check the administrator name and password.", "Administratorkonto und Passwort prüfen.")
            };
            text(p, SIDE + 20, password_y + 42, 12, colors.fg, message);
        }
        self.draw_details(p, colors);
        let top = self.buttons_y();
        let accent = if self.question.loss.is_empty() { 0xff0879ee } else { 0xffcc3434 };
        for (x, label, color, back) in [
            (SIDE, tr("Cancel", "Abbrechen"), colors.fg, colors.button),
            (SIDE + INNER - HALF, self.question.verb, 0xffffffff, accent),
        ] {
            panel(p, x, top, HALF as u32, 38, 10, back);
            centered(p, x + HALF / 2, top + 19, color, label);
        }
    }
}

struct Colors {
    bg: u32,
    rim: u32,
    fg: u32,
    secondary: u32,
    field: u32,
    border: u32,
    button: u32,
    focus: u32,
}

impl Colors {
    fn now() -> Self {
        let [bg, rim, fg, secondary, field, border, button, focus] = if is_light() {
            [0xfffafafd, 0xffdbdce3, 0xff161821, 0xff525660, 0xffffffff, 0xffc7c9d1, 0xffe6e7ed, 0xff0079ef]
        } else {
            [0xff25262b, 0xff505158, 0xfffcfcfe, 0xffc3c4cc, 0xff191a1f, 0xff4b4d55, 0xff414349, 0xff459dff]
        };
        Self { bg, rim, fg, secondary, field, border, button, focus }
    }
}

/// The label of a button, around its middle
fn centered(p: &mut Page, cx: i32, cy: i32, color: u32, label: &str) {
    let (w, h) = font_measure(FONT_ID, px(15, p.scale) as u16, label);
    let half = |length: u32| length as i32 * 50 / p.scale as i32;
    let (x, y) = (cx - half(w), cy - half(h));
    text(p, x, y, 15, color, label);
}
