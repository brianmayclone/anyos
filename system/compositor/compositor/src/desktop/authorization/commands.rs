//! The question whether a program of Linux, Windows or macOS may start commands
//! of anyOS with `aos`. It needs no password: the commands get no rights that
//! only an administrator has. The kernel says which program it is.
use super::{visible_text::visible, *};
use anyos_std::authorization::Permit;

pub(super) const H: u32 = 274;
/// A click or a key that was meant for something else answers nothing.
const SETTLE_MS: u32 = 600;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Answer {
    No,
    Once,
    Running,
    Always,
}

impl Dialog {
    /// Height of the window, and where the buttons begin
    fn places(&self) -> (u32, i32) {
        let more = if self.command.is_some() { COMMAND } else { 0 };
        (H + more as u32, H as i32 - 58 + more)
    }

    /// The buttons from left to right, with their places
    fn answers(&self) -> Vec<(Answer, i32, u32)> {
        if self.prompt.may_last() {
            vec![(Answer::No, 28, 72), (Answer::Once, 108, 84), (Answer::Running, 200, 138), (Answer::Always, 346, 82)]
        } else {
            vec![(Answer::No, 28, 112), (Answer::Once, 148, 112), (Answer::Running, 268, 160)]
        }
    }

    pub(super) fn answer_commands(&mut self, key: Option<(u32, u32)>, (x, y): (i32, i32)) {
        if anyos_std::sys::uptime_ms().wrapping_sub(self.since) < SETTLE_MS {
            return;
        }
        let (answers, (_, top)) = (self.answers(), self.places());
        let given = match key.map(|(scan, _)| encode_scancode(scan)) {
            Some(KEY_ESCAPE) => Answer::No,
            Some(KEY_ENTER) => self.answer,
            Some(KEY_TAB) => {
                let at = answers.iter().position(|a| a.0 == self.answer).unwrap_or(0);
                self.answer = answers[(at + 1) % answers.len()].0;
                return;
            }
            Some(_) => return,
            None => {
                let hit = answers.iter().find(|a| (a.1..a.1 + a.2 as i32).contains(&x));
                match hit.filter(|_| (top..top + 38).contains(&y)) {
                    Some(answer) => answer.0,
                    None => return,
                }
            }
        };
        match given {
            Answer::No => self.prompt.cancel(),
            Answer::Once => self.prompt.permit(Permit::Once),
            Answer::Running => self.prompt.permit(Permit::Running),
            Answer::Always => self.prompt.permit(Permit::Always),
        }
        self.done = true;
    }

    pub(super) fn draw_commands(&self, pixels: &mut [u32]) {
        let tr = anyos_std::i18n::either;
        let (bg, rim, fg, secondary, border, button, focus) = if is_light() {
            (0xfffafafd, 0xffdbdce3, 0xff161821, 0xff525660, 0xffc7c9d1, 0xffe6e7ed, 0xff0079ef)
        } else {
            (0xff25262b, 0xff505158, 0xfffcfcfe, 0xffc3c4cc, 0xff4b4d55, 0xff414349, 0xff459dff)
        };
        let scale = self.scale;
        let (name, place) = self.prompt.subject().split_once('\n').unwrap_or((self.prompt.subject(), ""));
        let (h, top) = self.places();
        pixels.fill(0);
        let p = &mut Page { pixels, w: W, h, scale };
        panel(p, 0, 0, W, h, 21, rim);
        panel(p, 1, 1, W - 2, h - 2, 20, bg);
        let side = px(ICON as i32, scale) as usize;
        for (i, &pixel) in self.icon.iter().enumerate() {
            let (x, y) = (px(28, scale) as usize, px(21, scale) as usize);
            let at = (y + i / side) * px(W as i32, scale) as usize + x + i % side;
            p.pixels[at] = alpha_blend(pixel, p.pixels[at]);
        }
        text(p, 116, 27, 21, fg, &shortened(&visible(name), 21, 310, scale));
        text(p, 116, 57, 15, fg, tr("wants to run anyOS commands", "möchte anyOS-Befehle in deinem"));
        text(p, 116, 77, 15, fg, tr("in your name.", "Namen ausführen."));
        panel(p, 28, 108, 400, 1, 0, border);
        let mut y = 122;
        if !place.is_empty() {
            let line = alloc::format!("{} {}", tr("Location:", "Ort:"), shown_place(place));
            text(p, 28, y, 13, secondary, &shortened(&line, 13, 400, scale));
            y += 22;
        }
        if let Some(command) = &self.command {
            let caption = tr("It was started like this:", "So wurde es gestartet:");
            self.draw_command(p, command, (y, caption), fg, secondary, button, border);
            y += COMMAND;
        }
        for line in [
            tr("The commands can use your files and show information about", "Die Befehle können deine Dateien nutzen und Auskunft über"),
            tr("this computer. They get no administrator rights.", "den Computer geben. Verwaltungsrechte bekommen sie nicht."),
            tr("“Once” is for one command. Otherwise it does not ask again.", "„Einmal“ gilt für einen Befehl. Sonst fragt es nicht erneut."),
        ] {
            text(p, 28, y, 13, secondary, line);
            y += 18;
        }
        for (answer, x, width) in self.answers() {
            let chosen = answer == self.answer;
            if chosen {
                panel(p, x - 2, top - 2, width + 4, 42, 12, focus);
                panel(p, x - 1, top - 1, width + 2, 40, 11, bg);
            }
            panel(p, x, top, width, 38, 10, button);
            let label = match answer {
                Answer::No => tr("No", "Nein"),
                Answer::Once => tr("Once", "Einmal"),
                Answer::Running => tr("While it runs", "Solange es läuft"),
                Answer::Always => tr("Always", "Immer"),
            };
            let (w, high) = font_measure(FONT_ID, px(15, scale) as u16, label);
            let half = |length: u32| length as i32 * 50 / scale as i32;
            text(p, x + width as i32 / 2 - half(w), top + 19 - half(high), 15, fg, label);
        }
    }
}

pub(super) fn shown_place(place: &str) -> String {
    if place == "?" { anyos_std::i18n::either("unknown", "unbekannt").into() } else { visible(place) }
}

/// The picture of the environment that the program comes from
pub(super) fn environment(subject: &str) -> u32 {
    match subject.split_once('\n').map_or("", |(_, place)| place) {
        place if place.starts_with("Linux ") => 1,
        place if place.starts_with("Windows ") => 5,
        _ => 0,
    }
}

/// The beginning of a text that is too wide: with a place, that part says who
/// can write there.
pub(super) fn shortened(whole: &str, size: i32, most: i32, scale: u32) -> String {
    let (mut shown, mut line) = (whole, String::from(whole));
    while width(size, &line, scale) > px(most, scale) {
        let Some((at, _)) = shown.char_indices().next_back() else { break };
        shown = &shown[..at];
        line = alloc::format!("{shown}…");
    }
    line
}
