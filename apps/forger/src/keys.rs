//! What every key and button does, for the page in the menu. The keys
//! themselves are read in `main.rs`.

/// Opens and closes the page.
pub const F1: u32 = 0x140;

pub struct Line {
    pub keys: &'static [&'static str],
    pub does: &'static str,
}

pub struct Group {
    pub name: &'static str,
    pub lines: &'static [Line],
}

const fn line(keys: &'static [&'static str], does: &'static str) -> Line {
    Line { keys, does }
}

/// The left and the right column of the page.
pub const COLUMNS: [&[Group]; 2] = [
    &[
        Group {
            name: "Moving",
            lines: &[
                line(&["W", "A", "S", "D"], "Walk and swim"),
                line(&["W", "W"], "Tap twice and hold to run"),
                line(&["Mouse"], "Look around, also with the arrow keys"),
                line(&["Space"], "Jump, climb, swim up"),
                line(&["C"], "Walk quietly, dive down"),
                line(&["G"], "Fly in a creative world"),
                line(&["F", "C"], "Up and down while flying"),
            ],
        },
        Group {
            name: "Hands",
            lines: &[
                line(&["Left button"], "Hold to dig, click to strike"),
                line(&["Right button"], "Put down, use, speak"),
                line(&["Right button"], "Hold for the bow and the fishing line"),
                line(&["1–9", "Mouse wheel"], "Choose what you hold"),
                line(&["Q"], "Throw one of what you hold"),
                line(&["E"], "Supplies and crafting"),
            ],
        },
    ],
    &[
        Group {
            name: "On ships and trains",
            lines: &[
                line(&["Right button"], "Get on"),
                line(&["W", "A", "S", "D"], "Drive and steer"),
                line(&["V"], "Look from outside"),
                line(&["H"], "Whistle of the engine"),
                line(&["X"], "Uncouple the cars"),
                line(&["Space"], "Get off"),
            ],
        },
        Group {
            name: "At any time",
            lines: &[
                line(&["M"], "Map"),
                line(&["J"], "Diary of a campaign"),
                line(&["H"], "Call a helper, give orders"),
                line(&["T"], "Write to other players"),
                line(&["/"], "Commands"),
                line(&["F1"], "This page"),
                line(&["Esc"], "Pause"),
                // The window of these versions takes the keys itself.
                #[cfg(feature = "native")]
                line(&["F11"], "Fill the screen, also with Alt and Enter"),
            ],
        },
    ],
];
