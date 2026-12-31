//! Only a reserved text field Tab can defer keys. Keep the queue on the UI
//! thread so a worker can neither inject keys nor choose their destination.
use super::focus::accepts_input;
use crate::control::{self, ControlId, ControlKind};
use crate::state::{state, AnyuiState};
use crate::{compositor as comp, controls::date_time_picker::DateTimePicker, controls::textfield::TextField, syscall::uptime_ms};
use alloc::collections::VecDeque;

type Event = [u32; 5];
const MAX_KEYS: usize = 32;
const MAX_MS: u32 = 1000;

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Dispatch,
    Waiting,
    ChangingFocus,
    Ready,
}

struct Pending {
    window: ControlId,
    target: ControlId,
    since: u32,
    phase: Phase,
}

#[derive(Default)]
pub(crate) struct Deferred {
    pub(super) callback: Option<ControlId>,
    serial: u32,
    pending: Option<Pending>,
    keys: VecDeque<Event>,
    // Key codes up to 0x1ff cover both scan codes and translated special keys.
    discarded: [u64; 8],
    overflow: Option<u32>,
}

impl Deferred {
    pub(super) fn ready(&self) -> bool {
        self.pending.as_ref().is_some_and(|p| p.phase == Phase::Ready)
    }

    /// Native traversal within a released sequence also changes its destination.
    pub(super) fn keyboard_focus(&mut self, id: ControlId) {
        if let Some(p) = &mut self.pending {
            if p.phase == Phase::Ready {
                p.target = id;
            }
        }
    }

    fn discard(&mut self, ev: Event) {
        if let Some(word) = self.discarded.get_mut((ev[2] / 64) as usize) {
            let bit = 1u64 << (ev[2] % 64);
            if ev[0] == comp::EVT_KEY_DOWN {
                *word |= bit;
            } else {
                *word &= !bit;
            }
        }
    }

    fn orphan(&mut self, ev: &Event) -> bool {
        if !matches!(ev[0], comp::EVT_KEY_UP | comp::EVT_KEY_DOWN) {
            return false;
        }
        let Some(word) = self.discarded.get_mut((ev[2] / 64) as usize) else { return false };
        let bit = 1u64 << (ev[2] % 64);
        let orphan = *word & bit != 0;
        if ev[0] == comp::EVT_KEY_UP {
            *word &= !bit;
        }
        orphan
    }

    fn cancel(&mut self, modifiers: &mut u32) {
        self.pending = None;
        if !self.keys.is_empty() {
            // A discarded key-up must not leave Shift or Control stuck.
            *modifiers = 0;
            while let Some(ev) = self.keys.pop_front() {
                self.discard(ev);
            }
        }
    }
}

fn valid_target(st: &AnyuiState, window: ControlId, target: ControlId) -> bool {
    st.focused == Some(target)
        && st.windows.contains(&window)
        && !crate::modal::blocks(&st.modal_stack, st.owners_only, window)
        && accepts_input(&st.controls, window, target)
}

/// Fields whose owner decides where Tab goes.
pub(super) fn captures_tab(c: &alloc::boxed::Box<dyn control::Control>) -> bool {
    control::cast_ref::<TextField>(c, ControlKind::TextField).is_some_and(|field| field.captures_tab())
        || control::cast_ref::<DateTimePicker>(c, ControlKind::DateTimePicker).is_some_and(|field| field.captures_tab())
}

/// Tab still has a part to go to within this field, its owner need not know.
pub(super) fn tab_stays(c: &alloc::boxed::Box<dyn control::Control>, modifiers: u32) -> bool {
    control::cast_ref::<DateTimePicker>(c, ControlKind::DateTimePicker)
        .is_some_and(|field| field.captures_tab() && !field.tab_leaves(modifiers))
}

fn reserved(st: &AnyuiState, id: ControlId) -> bool {
    control::find_idx(&st.controls, id)
        .is_some_and(|i| captures_tab(&st.controls[i]))
}

fn valid(st: &AnyuiState) -> bool {
    st.deferred.pending.as_ref().is_some_and(|p| {
        // The deadline bounds the focus decision. Once accepted, the finite
        // batch must survive a slow frame between the press and its release.
        valid_target(st, p.window, p.target)
            && (p.phase == Phase::Ready
                || (uptime_ms().wrapping_sub(p.since) < MAX_MS && reserved(st, p.target)))
    })
}

/// Arm before earlier callbacks (including timers) can enter another event loop.
pub(super) fn arm(st: &mut AnyuiState, window: ControlId, id: ControlId) {
    if reserved(st, id) {
        st.deferred.serial = st.deferred.serial.wrapping_add(1).max(1);
        st.deferred.pending = Some(Pending {
            window, target: id, since: uptime_ms(), phase: Phase::Dispatch,
        });
    }
}

/// If the handler chose focus synchronously, release any remaining keys.
pub(super) fn finish(st: &mut AnyuiState) {
    st.deferred.callback = None;
    if let Some(p) = &mut st.deferred.pending {
        if p.phase == Phase::Dispatch {
            if st.deferred.keys.is_empty() {
                st.deferred.pending = None;
            } else {
                p.phase = Phase::Ready;
            }
        }
    }
}

/// The client uses one optional symbol so support is all or nothing.
#[no_mangle]
pub extern "C" fn anyui_deferred_tab(action: u32, id: u32) -> u32 {
    let st = state();
    if action == 0 {
        if st.deferred.callback != Some(id) || st.focused != Some(id) || !valid(st) {
            return 0;
        }
        let Some(p) = &mut st.deferred.pending else { return 0 };
        if p.phase != Phase::Dispatch {
            return 0;
        }
        p.phase = Phase::Waiting;
        st.deferred.callback = None;
        return st.deferred.serial;
    }
    if id == 0 || id != st.deferred.serial {
        return 0;
    }
    let Some(p) = st.deferred.pending.as_ref() else { return 0 };
    match action {
        1 => return u32::from(p.phase == Phase::Waiting && valid(st)),
        2 if p.phase == Phase::Waiting && valid(st) => {
            st.deferred.pending.as_mut().unwrap().phase = Phase::ChangingFocus;
        }
        3 if p.phase == Phase::ChangingFocus && uptime_ms().wrapping_sub(p.since) < MAX_MS
            && st.focused.is_some_and(|target| valid_target(st, p.window, target)) => {
            let p = st.deferred.pending.as_mut().unwrap();
            p.target = st.focused.unwrap();
            p.phase = Phase::Ready;
        }
        _ => {
            st.deferred.cancel(&mut st.tracked_modifiers);
            return 0;
        }
    }
    1
}

/// A second event loop must not deliver keys in the middle of a decision.
pub(super) fn start_frame(st: &mut AnyuiState) {
    st.deferred.callback = None;
    st.deferred.overflow = None;
    if let Some(p) = &st.deferred.pending {
        if p.phase == Phase::ChangingFocus || !valid(st) {
            st.deferred.cancel(&mut st.tracked_modifiers);
        }
    }
}

/// Keep pending text input away from menus, shortcuts and the old field.
pub(super) fn hold(st: &mut AnyuiState, ev: &Event) -> bool {
    let key = matches!(ev[0], comp::EVT_KEY_UP | comp::EVT_KEY_DOWN);
    if key && st.deferred.overflow == Some(ev[1]) {
        st.deferred.discard(*ev);
        return true;
    }
    if let Some(p) = &st.deferred.pending {
        let here = st.windows.iter().position(|&w| w == p.window)
            .is_some_and(|i| st.comp_windows[i].window_id == ev[1]);
        if key && here {
            if !st.deferred.orphan(ev) {
                if st.deferred.keys.len() == MAX_KEYS || !valid(st) {
                    st.deferred.cancel(&mut st.tracked_modifiers);
                    st.deferred.discard(*ev);
                    st.deferred.overflow = Some(ev[1]);
                } else {
                    st.deferred.keys.push_back(*ev);
                }
            }
            return true;
        }
        if key || matches!(ev[0], comp::EVT_MOUSE_DOWN | comp::EVT_FOCUS_LOST | comp::EVT_WINDOW_CLOSE) {
            st.deferred.cancel(&mut st.tracked_modifiers);
        }
    }
    // A foreign release may itself have cancelled its matching press.
    st.deferred.orphan(ev)
}

/// Dispatch one saved event before polling again. A second reserved Tab
/// may start its own decision and take ownership of the remaining keys.
pub(super) fn take(st: &mut AnyuiState) -> Option<Event> {
    if !st.deferred.ready() {
        return None;
    }
    let event = st.deferred.keys.pop_front();
    if st.deferred.keys.is_empty() {
        st.deferred.pending = None;
    }
    event
}

/// Repeated Tab in a released batch can move focus synchronously or start
/// another hold. An unrelated programmatic move invalidates the batch.
pub(crate) fn focus_changed(st: &mut AnyuiState, target: ControlId) {
    let Some(p) = &mut st.deferred.pending else { return };
    if p.phase == Phase::ChangingFocus || target == p.target {
        return;
    }
    if matches!(p.phase, Phase::Ready | Phase::Dispatch) && st.deferred.callback == Some(p.target) {
        p.target = target;
    } else {
        st.deferred.cancel(&mut st.tracked_modifiers);
    }
}
