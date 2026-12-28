//! A modal dialog belongs to the page that opened it, even after a tab switch.
use super::*;
use libwebview::js::PrintJob;

pub(super) const MENU_PRINT: u32 = 4;

pub(super) fn available(tab: &tab::TabState) -> bool {
    tab.load_state.generation != 0
        && matches!(tab.load_state.phase, PageLoadPhase::ParsingDocument
            | PageLoadPhase::LoadingSubresources | PageLoadPhase::Interactive)
        && tab.not_opened.is_none()
        && !tab.media.as_ref().is_some_and(|player| player.full_tab())
        && !tab.context.close_requested()
}

fn page(number: u32) -> Option<usize> {
    state().tabs.iter().position(|tab| {
        tab.load_state.generation_matches(number)
            && !tab.js_worker_busy && available(tab)
    })
}

pub(super) fn current() {
    let index = state().active_tab;
    let Some(tab) = state().tabs.get_mut(index) else { return };
    if available(tab) {
        tab.load_state.print_requested = true;
        schedule(index);
    }
}

pub(super) fn schedule(index: usize) {
    let Some(tab) = state().tabs.get_mut(index) else { return };
    if tab.js_worker_busy || !available(tab) {
        return;
    }
    if core::mem::take(&mut tab.load_state.print_requested) {
        tab.webview.request_print();
    }
    let number = tab.load_state.generation;
    if tab.webview.schedule_print() {
        // Finish the click, including any navigation, before entering a dialog.
        ui_lib::marshal_dispatch(open, u64::from(number));
    }
}

extern "C" fn open(number: u64) {
    let number = number as u32;
    let Some(index) = page(number) else { return };
    let Some(job) = state().tabs[index].webview.begin_print() else { return };
    apply_js_host_mutations(index);
    drain_js_navigation_for_tab(index);
    let Some(index) = page(number) else { return };
    if !state().tabs[index].webview.owns_print(job) {
        return;
    }
    let win = state().win;
    // The title of a remote document must never supply a local file path.
    libprint::print_with_completion(Some(&win), i18n::t("Website"), move |options| {
        // FileDialog can run a nested event loop before asking for the PDF.
        let index = page(number)?;
        let tab = &mut state().tabs[index];
        if !tab.webview.owns_print(job) {
            return None;
        }
        let paper = libprint::pages::Paper::new(options);
        tab.webview.print_pdf(&tab.page_title, &paper)
    }, move || finish(number, job));
}

fn finish(number: u32, job: PrintJob) {
    let Some(index) = page(number) else { return };
    if !state().tabs[index].webview.finish_print(job) {
        return;
    }
    apply_js_host_mutations(index);
    drain_js_navigation_for_tab(index);
    schedule_script_pump();
    schedule_js_runtime_timer();
    ensure_anim_timer();
}
