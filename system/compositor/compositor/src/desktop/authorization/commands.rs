//! The question whether a program of Linux, Windows or macOS may start commands
//! of anyOS with `aos`. It needs no password: the commands get no rights that
//! only an administrator has. The kernel says which program it is.
use super::*;

pub(super) const H: u32 = 256;
const TOP: i32 = 198;
/// A click or a key that was meant for something else answers nothing.
const SETTLE_MS: u32 = 600;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Answer {
    No,
    Once,
    Always,
}

impl Dialog {
    /// The buttons from left to right, with their places
    fn answers(&self) -> Vec<(Answer, i32, u32)> {
        if self.prompt.may_last() {
            vec![(Answer::No, 28, 126), (Answer::Once, 165, 126), (Answer::Always, 302, 126)]
        } else {
            vec![(Answer::No, 28, 194), (Answer::Once, 234, 194)]
        }
    }

    pub(super) fn answer_commands(&mut self, key: Option<(u32, u32)>, (x, y): (i32, i32)) {
        if anyos_std::sys::uptime_ms().wrapping_sub(self.since) < SETTLE_MS {
            return;
        }
        let answers = self.answers();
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
                match hit.filter(|_| (TOP..TOP + 38).contains(&y)) {
                    Some(answer) => answer.0,
                    None => return,
                }
            }
        };
        match given {
            Answer::No => self.prompt.cancel(),
            Answer::Once => self.prompt.permit(false),
            Answer::Always => self.prompt.permit(true),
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
        pixels.fill(0);
        let p = &mut Page { pixels, w: W, h: H, scale };
        panel(p, 0, 0, W, H, 21, rim);
        panel(p, 1, 1, W - 2, H - 2, 20, bg);
        let side = px(ICON as i32, scale) as usize;
        for (i, &pixel) in self.icon.iter().enumerate() {
            let (x, y) = (px(28, scale) as usize, px(21, scale) as usize);
            let at = (y + i / side) * px(W as i32, scale) as usize + x + i % side;
            p.pixels[at] = alpha_blend(pixel, p.pixels[at]);
        }
        text(p, 116, 27, 21, fg, &shortened(name, 21, 310, scale));
        text(p, 116, 57, 15, fg, tr("wants to run anyOS commands", "möchte anyOS-Befehle in deinem"));
        text(p, 116, 77, 15, fg, tr("in your name.", "Namen ausführen."));
        panel(p, 28, 108, 400, 1, 0, border);
        let mut y = 122;
        if !place.is_empty() {
            let line = alloc::format!("{} {place}", tr("Location:", "Ort:"));
            text(p, 28, y, 13, secondary, &shortened(&line, 13, 400, scale));
            y += 22;
        }
        for line in [
            tr("The commands can use your files and show information about", "Die Befehle können deine Dateien nutzen und Auskunft über"),
            tr("this computer. They get no administrator rights.", "den Computer geben. Verwaltungsrechte bekommen sie nicht."),
        ] {
            text(p, 28, y, 13, secondary, line);
            y += 18;
        }
        for (answer, x, width) in self.answers() {
            let chosen = answer == self.answer;
            if chosen {
                panel(p, x - 2, TOP - 2, width + 4, 42, 12, focus);
                panel(p, x - 1, TOP - 1, width + 2, 40, 11, bg);
            }
            panel(p, x, TOP, width, 38, 10, button);
            let label = match answer {
                Answer::No => tr("No", "Nein"),
                Answer::Once => tr("Once", "Einmal"),
                Answer::Always => tr("Always", "Immer"),
            };
            let (w, h) = font_measure(FONT_ID, px(15, scale) as u16, label);
            let half = |length: u32| length as i32 * 50 / scale as i32;
            text(p, x + width as i32 / 2 - half(w), TOP + 19 - half(h), 15, fg, label);
        }
    }
}

/// The beginning of a text that is too wide: with a place, that part says who
/// can write there.
fn shortened(whole: &str, size: i32, most: i32, scale: u32) -> String {
    let (mut shown, mut line) = (whole, String::from(whole));
    while width(size, &line, scale) > px(most, scale) {
        let Some((at, _)) = shown.char_indices().next_back() else { break };
        shown = &shown[..at];
        line = alloc::format!("{shown}…");
    }
    line
}
