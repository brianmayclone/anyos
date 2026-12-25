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

type Command = (&'static str, &'static str, fn());

const NEW: Command = ("file-plus", "New...", commands::new_file);
const OPEN: Command = ("folder-open", "Open Folder", commands::open_folder);
const BUILD: Command = ("hammer", "Build", commands::build);
const RUN: Command = ("player-play", "Run", commands::run);
const DEBUG: Command = ("bug", "Start Debugging (F5)", debug);
const CONTINUE: Command = ("player-play", "Continue (F5)", debugging::resume);
const PAUSE: Command = ("player-pause", "Pause", debugging::pause);
const STEP_OVER: Command = ("arrow-bounce", "Step Over (F10)", debugging::step_over);
const STEP_INTO: Command = ("step-into", "Step Into (F11)", debugging::step_into);
const STEP_OUT: Command = ("step-out", "Step Out (Shift+F11)", debugging::step_out);
const RESTART: Command = ("rotate-clockwise", "Restart", debugging::restart);
const STOP: Command = ("player-stop", "Stop (Shift+F5)", commands::stop);
const OUTPUT: Command = ("layout-bottombar", "Output", output);
const PAGE: Command = ("world", "Open in Browser", commands::open_served_page);
const PROPERTIES: Command = ("layout-sidebar-right", "Properties", commands::toggle_inspector);
const PALETTE: Command = ("command", "Command Palette", palette);
const SETTINGS: Command = ("settings", "Settings", commands::open_settings);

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
                Some(TitleAction::new(id, command.0, t(command.1)).enabled(*enabled))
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
