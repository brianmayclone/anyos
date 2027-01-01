//! The question whether a program of Linux, Windows or macOS may start commands
//! of anyOS with `aos`. It needs no password: the commands get no rights that
//! only an administrator has. The kernel says which program it is.
use super::{visible_text::visible, *};
use anyos_std::authorization::Permit;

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
    /// The buttons from left to right, with their places
    fn answers(&self) -> Vec<(Answer, i32, u32)> {
        if self.prompt.may_last() {
            vec![(Answer::No, 28, 76), (Answer::Once, 112, 88), (Answer::Running, 208, 146), (Answer::Always, 362, 90)]
        } else {
            vec![(Answer::No, 28, 120), (Answer::Once, 156, 120), (Answer::Running, 284, 168)]
        }
    }

    pub(super) fn answer_commands(&mut self, key: Option<u32>, (x, y): (i32, i32)) {
        if anyos_std::sys::uptime_ms().wrapping_sub(self.since) < SETTLE_MS {
            return;
        }
        let (answers, top) = (self.answers(), self.buttons_y());
        let given = match key {
            Some(KEY_ESCAPE) => Answer::No,
            Some(KEY_ENTER) if self.focus != Focus::Details => self.answer,
            Some(KEY_TAB) => {
                // After the last answer comes the switch for the details.
                let next = answers.iter().position(|a| a.0 == self.answer).map_or(0, |at| at + 1);
                if self.focus == Focus::Details {
                    (self.focus, self.answer) = (Focus::Password, Answer::No);
                } else if let Some(answer) = answers.get(next) {
                    self.answer = answer.0;
                } else {
                    self.focus = Focus::Details;
                }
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
        let colors = &Colors::now();
        pixels.fill(0);
        let p = &mut Page { pixels, w: W, h: self.height() as u32, scale: self.scale };
        self.draw_head(p, colors);
        self.draw_details(p, colors);
        let top = self.buttons_y();
        for (answer, x, width) in self.answers() {
            let chosen = answer == self.answer && self.focus != Focus::Details;
            if chosen {
                panel(p, x - 2, top - 2, width + 4, 42, 12, colors.focus);
                panel(p, x - 1, top - 1, width + 2, 40, 11, colors.bg);
            }
            panel(p, x, top, width, 38, 10, colors.button);
            let label = match answer {
                Answer::No => tr("No", "Nein"),
                Answer::Once => tr("Once", "Einmal"),
                Answer::Running => tr("While it runs", "Solange es läuft"),
                Answer::Always => tr("Always", "Immer"),
            };
            centered(p, x + width as i32 / 2, top + 19, colors.fg, label);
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
