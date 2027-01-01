//! How far a page has come, for the bar behind its address. Follows what has
//! really arrived and never goes back.

/// Connecting, waiting for an answer, receiving the document.
pub const STEPS: [u32; 3] = [60, 160, 320];
const PARSING: u32 = 420;
/// Style sheets and scripts fill the bar from there to the end.
const PARTS: (u32, u32) = (450, 950);
/// A page that keeps loading without getting anywhere has no bar any more.
const PATIENCE_MS: u32 = 12_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    /// Nothing is on its way.
    Rest,
    /// The document is on its way, at one of STEPS.
    Document(u32),
    Parsing,
    /// So many style sheets and scripts are missing.
    Parts(usize),
    Usable,
    Failed,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bar {
    /// In thousandths.
    At(u32),
    /// A previous navigation may still be visible or filling to the end.
    Restart(u32),
    Full,
    Gone,
}

#[derive(Default)]
pub struct LoadProgress {
    /// The navigation this belongs to, 0 is none.
    navigation: u32,
    value: u32,
    most: usize,
    changed_ms: u32,
    running: bool,
    gave_up: bool,
}

impl LoadProgress {
    /// The bar shows this navigation.
    pub fn value(&self) -> Option<u32> {
        (self.running && !self.gave_up).then_some(self.value)
    }

    /// The page still loads, also one that is slow to answer.
    pub fn loading(&self) -> bool {
        self.running
    }

    /// Follow the page. Returns news for the bar.
    pub fn follow(&mut self, now: u32, navigation: u32, stage: Stage) -> Option<Bar> {
        let ends = matches!(stage, Stage::Rest | Stage::Usable | Stage::Failed);
        // The field can still be gliding to Full across an instant page.
        let restart = self.navigation != navigation;
        if restart {
            let shown = self.value().is_some();
            *self = Self { navigation, running: !ends, changed_ms: now, ..Self::default() };
            if ends {
                return shown.then_some(Bar::Gone);
            }
        }
        if !self.running {
            return None;
        }
        if ends {
            self.running = false;
            let bar = if stage == Stage::Usable { Bar::Full } else { Bar::Gone };
            return (!self.gave_up).then_some(bar);
        }
        let value = match stage {
            Stage::Document(step) => STEPS[(step as usize).min(STEPS.len() - 1)],
            Stage::Parts(missing) => {
                self.most = self.most.max(missing);
                let done = self.most - missing;
                PARTS.0 + (PARTS.1 - PARTS.0) * done as u32 / self.most.max(1) as u32
            }
            _ => PARSING,
        };
        if value > self.value {
            self.value = value;
            self.changed_ms = now;
            return (!self.gave_up).then_some(if restart { Bar::Restart(value) } else { Bar::At(value) });
        }
        if now.wrapping_sub(self.changed_ms) < PATIENCE_MS {
            return None;
        }
        // The ring in the tab goes on for a server that has not answered yet.
        self.running = matches!(stage, Stage::Document(_));
        if self.gave_up {
            return None;
        }
        self.gave_up = true;
        Some(Bar::Gone)
    }
}
