//! Shows how far pages have come: a bar behind the address and a ring in the
//! tab. A timer looks while something loads and rests otherwise.

use core::sync::atomic::Ordering;

use crate::load_progress::{Bar, Stage};
use crate::tab::{PageLoadPhase, TabState};

const LOOK_MS: u32 = 100;

fn stage(tab: &TabState) -> Stage {
    let load = &tab.load_state;
    match load.phase {
        PageLoadPhase::Idle => Stage::Rest,
        PageLoadPhase::FetchingDocument if tab.is_loading => Stage::Document(load.step.load(Ordering::Relaxed)),
        PageLoadPhase::FetchingDocument => Stage::Rest,
        PageLoadPhase::ParsingDocument => Stage::Parsing,
        PageLoadPhase::LoadingSubresources =>
            Stage::Parts(load.pending_stylesheet_count + load.pending_script_count),
        PageLoadPhase::Interactive if tab.is_loading => Stage::Parsing,
        PageLoadPhase::Interactive => Stage::Usable,
        PageLoadPhase::Failed => Stage::Failed,
    }
}

/// Bring bar and rings up to date, and keep looking while something loads.
pub(crate) fn update() {
    let st = crate::state();
    let now = anyos_std::sys::uptime_ms();
    let mut loading = false;
    let mut loaded = alloc::vec::Vec::new();
    for (index, tab) in st.tabs.iter_mut().enumerate() {
        let stage = stage(tab);
        let news = tab.progress.follow(now, tab.load_state.generation, stage);
        // The progress bar can time out before the page is usable.
        if stage == Stage::Usable && tab.pending_site.is_some() {
            if tab.js_worker_busy {
                loading = true;
            } else {
                loaded.push(index);
            }
        }
        loading |= tab.progress.loading();
        st.tab_bar_view.set_tab_busy(index as u32, tab.progress.loading());
        if index == st.active_tab {
            match news {
                Some(Bar::Restart(value)) => {
                    // A glide only moves forward within the same navigation.
                    st.url_field.switch_progress(None);
                    st.url_field.set_progress(Some(value));
                }
                Some(Bar::At(value)) => st.url_field.set_progress(Some(value)),
                Some(Bar::Full) => st.url_field.set_progress(Some(1000)),
                Some(Bar::Gone) => st.url_field.set_progress(None),
                None => {}
            }
        }
    }
    loaded.into_iter().for_each(crate::start_page::loaded);
    if loading && st.load_timer == 0 {
        st.load_timer = libanyui_client::set_timer(LOOK_MS, update);
    } else if !loading && st.load_timer != 0 {
        crate::defer_kill_timer(core::mem::take(&mut st.load_timer));
    }
}

/// The address field now belongs to another tab.
pub(crate) fn switched() {
    let st = crate::state();
    st.url_field.switch_progress(st.tabs[st.active_tab].progress.value());
}
