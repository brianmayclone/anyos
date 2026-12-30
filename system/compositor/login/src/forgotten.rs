//! "Forgot password?" below the password field. It gives no access by itself: it
//! shows the hint and leads to the rescue account, which sets a new password.
use super::*;

const HEIGHT: u32 = 28;
const GAP: i32 = 8;

/// What the two lines below the field say while there is no error
#[derive(Clone, Copy, PartialEq)]
pub enum Help {
    None,
    /// The hint and where a new password comes from
    Forgotten,
    /// In front of the rescue account: what to do after signing in
    Rescue,
}

/// White text without a box
pub fn button(win: &ui::Window) -> ui::IconButton {
    let button = ui::IconButton::new(i18n::t("Forgot password?"));
    button.set_flat_style(true);
    button.set_font_size(13);
    button.set_text_color(0xFFFFFFFF);
    win.add(&button);
    button
}

impl Screen {
    /// With one account there is nobody else, except behind the rescue account.
    pub fn others(&self) -> bool {
        (self.count > 1 || self.selected == Some(self.count)) && !lock()
    }

    /// Root is hidden behind the accounts and can be reached from here.
    fn has_rescue(&self) -> bool {
        self.count < self.accounts.len() && !lock()
    }

    /// Whether there is anything to say to somebody who forgot the password.
    /// The password of a domain account comes from its server.
    pub fn can_help(&self) -> bool {
        let Some(i) = self.selected.filter(|&i| i < self.count) else { return false };
        let uid = user_list()[i].0;
        !process::is_directory_user(uid as u16) && (self.has_rescue() || self.aid.is_some())
    }

    /// Places the one or two buttons in the middle, side by side: a screen of
    /// 384 points has no room for another row.
    pub fn below_field(&self) {
        let text = i18n::t(if self.help == Help::Forgotten && self.has_rescue() {
            "Use rescue account"
        } else {
            "Forgot password?"
        });
        self.forgot.set_text(text);
        let forgot = ui::measure_text(text, 0, 13).0 + 24;
        self.forgot.set_size(forgot, HEIGHT);
        let (_, field) = self.field.get_position();
        let y = field + PASS_H as i32 + 12;
        let (back, both) = (self.back_width as i32, self.others() && self.can_help());
        let width = if both { back + GAP + forgot as i32 } else { back };
        let left = self.layout.center - width / 2;
        self.back.set_position(left, y);
        let x = if both { left + back + GAP } else { self.layout.center - forgot as i32 / 2 };
        self.forgot.set_position(x, y);
    }

    pub fn forgotten(&mut self) {
        // A double click must not skip the hint.
        let soon = sys::uptime_ms().wrapping_sub(self.helped) < 600;
        if self.pending.is_some() || !self.can_help() || soon {
            return;
        }
        self.helped = sys::uptime_ms();
        if self.help == Help::Forgotten && self.has_rescue() {
            self.rescue();
            self.help = Help::Rescue;
        } else {
            self.help = Help::Forgotten;
            self.field.set_text("");
        }
        set_login_error("");
        self.below_field();
        self.field.focus();
    }

    /// The upper line is the more important one, so it is never the empty one.
    pub fn show_help(&self) {
        let mut lines = [String::new(), String::new()];
        match self.help {
            Help::None => {}
            Help::Forgotten => {
                if self.has_rescue() {
                    lines[0] = i18n::t("Use the rescue account and its password from the installation.").into();
                }
                if let Some(hint) = &self.aid {
                    lines[usize::from(self.has_rescue())] = format!("{} {hint}", i18n::t("Hint:"));
                }
            }
            Help::Rescue => {
                lines[0] = i18n::t("Then: Settings > Profile > Other accounts").into();
            }
        }
        let width = ui::screen_size().0.saturating_sub(24);
        self.error.set_mark(ui::Mark::None);
        self.error.set_text(&fitted(&lines[0], width, 1, 14));
        self.hint.set_text(&fitted(&lines[1], width, 0, 13));
    }
}
