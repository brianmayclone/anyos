//! Which recording fits the surroundings, independent of the audio device.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Theme {
    Menu,
    Day,
    Night,
    Rain,
    Cave,
    Snow,
    Volcano,
    Village,
}

impl Theme {
    pub fn file(self) -> &'static str {
        match self {
            Self::Menu => "menu",
            Self::Day => "day",
            Self::Night => "night",
            Self::Rain => "rain",
            Self::Cave => "cave",
            Self::Snow => "snow",
            Self::Volcano => "volcano",
            Self::Village => "village",
        }
    }
}

#[derive(Default)]
pub struct Scene {
    pub menu: bool,
    pub danger: bool,
    pub underground: bool,
    pub snow: bool,
    pub rain: bool,
    pub village: bool,
    pub train: bool,
    pub dark: bool,
}

impl Scene {
    pub fn theme(&self) -> Theme {
        if self.menu {
            Theme::Menu
        } else if self.danger {
            Theme::Volcano
        } else if self.underground {
            Theme::Cave
        } else if self.snow {
            Theme::Snow
        } else if self.rain {
            Theme::Rain
        } else if self.train || self.village {
            Theme::Village
        } else if self.dark {
            Theme::Night
        } else {
            Theme::Day
        }
    }
}

/// Times are milliseconds on the wrapping game clock. Let a scene settle
/// before changing. After a long stretch in one place, leave a quiet gap.
#[derive(Default)]
pub struct Plan {
    playing: Option<Theme>,
    candidate: Option<Theme>,
    since: u32,
    seen: u32,
}

impl Plan {
    pub fn select(&mut self, now: u32, theme: Theme) -> Option<Theme> {
        let age = now.wrapping_sub(self.since);
        let first = self.candidate.is_none();
        if self.candidate != Some(theme) {
            self.candidate = Some(theme);
            self.seen = now;
        }
        let change = self.playing != Some(theme) && now.wrapping_sub(self.seen) >= 4000;
        if first
            || (self.playing.is_none() && age >= 24_000)
            || (self.playing.is_some() && age >= 45_000 && change)
        {
            self.playing = Some(theme);
            self.since = now;
        } else if self.playing.is_some() && age >= 112_000 {
            self.playing = None;
            self.since = now;
        }
        self.playing
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_scene_has_a_stable_priority() {
        let mut s = Scene::default();
        assert_eq!(s.theme(), Theme::Day);
        s.dark = true;
        assert_eq!(s.theme(), Theme::Night);
        s.train = true;
        assert_eq!(s.theme(), Theme::Village);
        s.train = false;
        s.village = true;
        assert_eq!(s.theme(), Theme::Village);
        s.rain = true;
        assert_eq!(s.theme(), Theme::Rain);
        s.snow = true;
        assert_eq!(s.theme(), Theme::Snow);
        s.underground = true;
        assert_eq!(s.theme(), Theme::Cave);
        s.danger = true;
        assert_eq!(s.theme(), Theme::Volcano);
        s.menu = true;
        assert_eq!(s.theme(), Theme::Menu);
    }

    #[test]
    fn crossing_the_cave_threshold_and_the_clock_boundary() {
        let mut p = Plan::default();
        let start = u32::MAX - 30_000;
        let mut at = |ms, scene| p.select(start.wrapping_add(ms), scene);
        use Theme::*;
        assert_eq!(at(0, Day), Some(Day));
        assert_eq!(at(10_000, Cave), Some(Day));
        assert_eq!(at(44_999, Cave), Some(Day));
        assert_eq!(at(45_000, Cave), Some(Cave));
        assert_eq!(at(90_000, Day), Some(Cave));
        assert_eq!(at(93_999, Cave), Some(Cave));
        assert_eq!(at(95_000, Rain), Some(Cave));
        assert_eq!(at(99_000, Rain), Some(Rain));
        assert_eq!(at(211_000, Rain), None);
        assert_eq!(at(234_999, Rain), None);
        assert_eq!(at(235_000, Night), Some(Night));
    }
}
