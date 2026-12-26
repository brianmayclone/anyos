//! The commands in the window's title bar. What to run is chosen in the status bar.
use crate::logic::{commands, debugging};
use alloc::vec::Vec;
use anyos_std::i18n::t;
use core::cell::RefCell;
use libanyui_client as ui;
use ui::TitleAction;

/// What the window can do right now.
#[derive(Default)]
pub struct State {
    pub workspace: bool,
    /// The folder holds something to build or run.
    pub project: bool,
    pub can_build: bool,
    pub can_run: bool,
    pub can_debug: bool,
    pub running: bool,
    /// Whether the running program serves a page.
    pub page: bool,
    /// Whether the debugged program stands still.
    pub debugging: Option<bool>,
}

/// Symbol, name, what it does, and its number in the command palette.
type Command = (&'static str, &'static str, fn(), u32);

const NEW: Command = ("file-plus", "New...", commands::new_file, 100);
const OPEN: Command = ("folder-open", "Open Folder", commands::open_folder, 101);
const BUILD: Command = ("hammer", "Build", commands::build, 110);
const RUN: Command = ("player-play", "Run", commands::run, 111);
const DEBUG: Command = ("bug", "Start Debugging", debug, 144);
const CONTINUE: Command = ("player-play", "Continue", debugging::resume, 144);
const PAUSE: Command = ("player-pause", "Pause", debugging::pause, 147);
const STEP_OVER: Command = ("arrow-bounce", "Step Over", debugging::step_over, 148);
const STEP_INTO: Command = ("step-into", "Step Into", debugging::step_into, 180);
const STEP_OUT: Command = ("step-out", "Step Out", debugging::step_out, 181);
const RESTART: Command = ("rotate-clockwise", "Restart", debugging::restart, 186);
const STOP: Command = ("player-stop", "Stop", commands::stop, 115);
const OUTPUT: Command = ("layout-bottombar", "Output", output, 127);
const PAGE: Command = ("world", "Open in Browser", commands::open_served_page, 0);
const PROPERTIES: Command = ("layout-sidebar-right", "Properties", commands::toggle_inspector, 0);
const PALETTE: Command = ("command", "Command Palette", palette, 293);
const SETTINGS: Command = ("settings", "Settings", commands::open_settings, 160);

/// The place in this list plus one is the number of the command.
const ALL: [Command; 17] = [
    NEW, OPEN, BUILD, RUN, DEBUG, CONTINUE, PAUSE, STEP_OVER, STEP_INTO, STEP_OUT, RESTART, STOP, OUTPUT,
    PROPERTIES, PALETTE, SETTINGS, PAGE,
];

#[derive(Default)]
pub struct TitleBar {
    shown: RefCell<Vec<TitleAction>>,
}

impl TitleBar {
    pub fn wire(&self, window: &ui::Window) {
        window.on_title_action(|id| {
            if let Some(command) = ALL.get((id as usize).wrapping_sub(1)) {
                command.2();
            }
        });
    }

    /// While debugging the steps take the place of building and of the views.
    pub fn show(&self, window: &ui::Window, s: &State) {
        let mut list: Vec<(Command, bool)> = Vec::new();
        if let Some(stopped) = s.debugging {
            list.push((if stopped { CONTINUE } else { PAUSE }, true));
            list.extend([STEP_OVER, STEP_INTO, STEP_OUT].map(|c| (c, stopped)));
            list.extend([RESTART, STOP].map(|c| (c, true)));
        } else {
            if !s.workspace {
                list.extend([NEW, OPEN].map(|c| (c, true)));
            }
            // Every button keeps its place, so that a second click never starts something.
            if s.project {
                // There is room for eight, and nothing is built meanwhile.
                list.extend([if s.page { (PAGE, true) } else { (BUILD, s.can_build) }, (RUN, s.can_run)]);
                if s.can_debug {
                    list.push((DEBUG, !s.running));
                }
            }
            if s.project || s.running {
                list.push((STOP, s.running));
            }
            if s.workspace {
                list.extend([OUTPUT, PROPERTIES].map(|c| (c, true)));
            }
        }
        let palette = if s.page && s.debugging.is_some() { PAGE } else { PALETTE };
        list.extend([palette, SETTINGS].map(|c| (c, true)));
        let actions: Vec<TitleAction> = list
            .iter()
            .filter_map(|(command, enabled)| {
                let id = ALL.iter().position(|c| c.1 == command.1)? as u32 + 1;
                let keys = crate::app().command_palette.keys_of(command.3);
                let name = if keys.is_empty() { t(command.1).into() } else { alloc::format!("{} ({})", t(command.1), keys) };
                Some(TitleAction::new(id, command.0, &name).enabled(*enabled))
            })
            .collect();
        // A new list ends a click that has just begun.
        if *self.shown.borrow() != actions && window.set_title_actions(&actions) {
            *self.shown.borrow_mut() = actions;
        }
    }
}

fn debug() {
    debugging::start(debugging::Begin::Debug);
}

fn palette() {
    crate::app().command_palette.show_commands();
}

fn output() {
    crate::app().output.toggle();
    crate::app().fit_workspace();
}
