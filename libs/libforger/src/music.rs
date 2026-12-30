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
    /// The still lake, on two days of the year in another mood, and the old
    /// castle above it.
    Lake,
    April,
    August,
    Castle,
}

impl Theme {
    /// A piece that belongs to one place comes and goes with it.
    fn place(self) -> bool {
        matches!(self, Self::Lake | Self::April | Self::August | Self::Castle)
    }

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
            Self::Lake => "lake",
            Self::April => "april",
            Self::August => "august",
            Self::Castle => "castle",
        }
    }
}

#[derive(Default)]
pub struct Scene {
    pub menu: bool,
    pub danger: bool,
    /// Somebody is where a piece of its own is played.
    pub place: Option<Theme>,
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
        } else if let Some(theme) = self.place {
            theme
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

/// Milliseconds of a piece of a place before it fades, all are a bit longer.
const PIECE: u32 = 124_000;

/// Times are milliseconds on the wrapping game clock. Let a scene settle
/// before changing. After a long stretch in one place, leave a quiet gap.
#[derive(Default)]
pub struct Plan {
    playing: Option<Theme>,
    /// What was played before the quiet.
    last: Option<Theme>,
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
        // Both pieces of a change need a moment to melt into each other.
        let place = theme.place() || self.playing.is_some_and(Theme::place);
        let (settled, least, gap) = if place { (2000, 10_000, 3000) } else { (4000, 45_000, 24_000) };
        // A piece of a place is heard to its end.
        let most = if self.playing.is_some_and(Theme::place) { PIECE } else { 112_000 };
        let change = self.playing != Some(theme) && now.wrapping_sub(self.seen) >= settled;
        if first
            || (self.playing.is_none() && (age >= 24_000 || age >= gap && change && self.last != Some(theme)))
            || (self.playing.is_some() && age >= least && change)
        {
            (self.playing, self.last) = (Some(theme), Some(theme));
            self.since = now;
        } else if self.playing.is_some() && age >= most {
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
        s.place = Some(Theme::Castle);
        assert_eq!(s.theme(), Theme::Castle);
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

    #[test]
    fn a_place_has_its_piece_as_soon_as_somebody_comes() {
        let mut p = Plan::default();
        use Theme::*;
        let mut at = |ms, scene| p.select(ms, scene);
        assert_eq!(at(1, Day), Some(Day));
        assert_eq!(at(11_000, Lake), Some(Day));
        assert_eq!(at(13_000, Lake), Some(Lake));
        // Not at every step over the border.
        assert_eq!(at(20_000, Castle), Some(Lake));
        assert_eq!(at(21_000, Lake), Some(Lake));
        assert_eq!(at(30_000, Castle), Some(Lake));
        assert_eq!(at(32_000, Castle), Some(Castle));
        // To its end, then quiet for a while.
        assert_eq!(at(155_000, Castle), Some(Castle));
        assert_eq!(at(156_000, Castle), None);
        assert_eq!(at(168_000, Castle), None);
        assert_eq!(at(169_000, Lake), None);
        assert_eq!(at(171_000, Lake), Some(Lake));
        assert_eq!(at(181_000, Rain), Some(Lake));
        assert_eq!(at(183_000, Rain), Some(Rain));
    }
}
