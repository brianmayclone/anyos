// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! What a tab without a page shows: a search field and the sites that are
//! opened most, as tiles. The view belongs to Surf, no page can reach it.

use alloc::string::String;
use anyos_std::{fs, i18n::t};
use libanyui_client as ui;
use ui::{TilePicture, Widget};

mod dialog;
mod previews;
pub(crate) mod sites;
use sites::Sites;

/// What a new installation opens instead of an empty start page.
pub(crate) const WELCOME: &str = "https://get-anyos.com/";

const FIELD_HEIGHT: u32 = 34;
const FIELD_WIDTH: u32 = 520;

struct Page {
    view: ui::ScrollView,
    field: ui::TextField,
    tiles: ui::TileGrid,
    addresses: alloc::vec::Vec<String>,
    pinned_menu: ui::ContextMenu,
    light: bool,
    size: (u32, u32),
}

static mut PAGE: Option<Page> = None;
static mut SITES: Option<Sites> = None;

fn page() -> &'static mut Option<Page> {
    // SAFETY: only the thread of the window comes here.
    unsafe { &mut *core::ptr::addr_of_mut!(PAGE) }
}

fn file() -> String {
    alloc::format!("{}/sites", previews::folder())
}

/// Whether no site was ever remembered. The list stays as a file when the user
/// removes all tiles or forgets the visits, so this does not become true again.
pub(crate) fn unused() -> bool {
    fs::stat(&file(), &mut [0u32; 7]) != 0
}

fn sites() -> &'static mut Sites {
    // SAFETY: as above.
    let sites = unsafe { &mut *core::ptr::addr_of_mut!(SITES) };
    sites.get_or_insert_with(|| Sites::read(&fs::read_to_string(&file()).unwrap_or_default(), previews::delete))
}

fn now() -> u64 {
    crate::net_worker::current_unix_secs() as u64
}

/// Write the list if it has changed. Never leave half a file behind.
fn save() {
    if !sites().take_changed() {
        return;
    }
    previews::make_folder();
    let (path, new) = (file(), alloc::format!("{}.new", file()));
    if fs::write_bytes(&new, sites().to_text().as_bytes()).is_ok() && fs::rename(&new, &path) != 0 {
        fs::unlink(&path);
        fs::rename(&new, &path);
    }
}

fn changed() {
    save();
    previews::keep_only(&sites().tiles(now()).iter().map(|site| site.url.as_str()).collect::<alloc::vec::Vec<_>>());
    if page().is_some() {
        fill();
    }
}

/// Bring the view in line with the active tab. Call it after `not_opened`.
pub(crate) fn update() {
    let st = crate::state();
    let tab = &st.tabs[st.active_tab];
    let wanted = tab.current_url.is_none() && tab.not_opened.is_none() && tab.media.is_none();
    let light = ui::theme::is_light();
    if let Some(old) = page().take_if(|old| !wanted || old.light != light) {
        crate::suggestions::close();
        old.view.remove();
        if !wanted && tab.not_opened.is_none() && tab.media.is_none() {
            tab.webview.scroll_view().set_visible(true);
        }
    }
    if !wanted {
        return;
    }
    tab.webview.scroll_view().set_visible(false);
    if page().is_none() {
        *page() = Some(build(light));
        fill();
        resize();
    }
}

fn build(light: bool) -> Page {
    let tc = ui::theme::colors();
    let view = ui::ScrollView::new();
    view.set_dock(ui::DOCK_FILL);
    view.set_color(tc.window_bg);

    // Unlike a SearchField it takes all letters and reports its caret.
    let field = ui::TextField::new();
    field.set_placeholder(t("Search or enter address"));
    crate::suggestions::attach(&field);
    field.on_submit(|e| {
        if !crate::suggestions::submit() {
            crate::tab::open_typed(&crate::ui::text_of(&ui::Control::from_id(e.id)));
        }
    });
    view.add(&field);

    let tiles = ui::TileGrid::new();
    let menu = |pin: &str| {
        ui::ContextMenu::new(&alloc::format!("{}|{}|-|{pin}|{}|-|{}", t("Open"), t("Open in New Tab"), t("Rename"), t("Remove")))
    };
    let (other_menu, pinned_menu) = (menu(t("Pin")), menu(t("Unpin")));
    for (menu, pin) in [(&other_menu, true), (&pinned_menu, false)] {
        menu.on_item_click(move |e| chosen(e.index, pin));
        view.add(menu);
    }
    tiles.set_context_menu(&other_menu);
    tiles.on_open(|e| match address(e.index as usize) {
        Some(url) => crate::tab::navigate(&url),
        None => dialog::add(),
    });
    tiles.on_remove(|e| remove(e.index as usize));
    tiles.on_move(|from, to| {
        if let Some(url) = address(from) {
            sites().place(&url, to, now());
            changed();
        }
    });
    view.add(&tiles);
    crate::state().content_view.add(&view);
    Page { view, field, tiles, addresses: alloc::vec::Vec::new(), pinned_menu, light, size: (0, 0) }
}

fn address(tile: usize) -> Option<String> {
    // A background tab may have changed the ranking since fill().
    page().as_ref()?.addresses.get(tile).cloned()
}

fn chosen(item: u32, pin: bool) {
    let Some(tile) = page().as_ref().and_then(|page| page.tiles.pressed()) else { return };
    let Some(url) = address(tile) else { return };
    match item {
        0 => crate::tab::navigate(&url),
        1 => crate::ui::add_tab_with_url(&url),
        3 => {
            sites().pin(&url, pin.then_some(tile));
            changed();
        }
        4 => dialog::rename(url),
        6 => remove(tile),
        _ => {}
    }
}

fn remove(tile: usize) {
    if let Some(url) = address(tile) {
        sites().remove(&url);
        previews::delete(&url);
        changed();
    }
}

/// Show the tiles as they are now.
fn fill() {
    let Some(page) = page() else { return };
    save(); // Also persist any cleanup of old automatic tiles on first display.
    let shown = sites().tiles(now());
    page.addresses = shown.iter().map(|site| site.url.clone()).collect();
    page.tiles.set_tiles(shown.iter().map(|site| (site.name(), site.pinned())), &page.pinned_menu, shown.len() < sites::TILES);
    for (tile, site) in shown.iter().enumerate() {
        if let Some((picture, kind)) = previews::load(&site.url) {
            page.tiles.set_picture(tile, &picture.pixels, picture.w, picture.h, kind);
        }
    }
    page.size = (0, 0);
    resize();
}

/// The next empty tab begins without what was typed in this one.
pub(crate) fn clear() {
    if let Some(page) = page() {
        page.field.set_text("");
    }
}

/// The window or the number of tiles has changed.
pub(crate) fn resize() {
    let Some(page) = page() else { return };
    let (w, h) = crate::state().content_view.get_size();
    if (w, h) == page.size || w == 0 || h == 0 {
        return;
    }
    page.size = (w, h);
    let field = FIELD_WIDTH.min(w.saturating_sub(48));
    let top = (h / 10).clamp(16, 72);
    page.field.set_position((w - field) as i32 / 2, top as i32);
    page.field.set_size(field, FIELD_HEIGHT);
    let below = top + FIELD_HEIGHT + (h / 16).clamp(14, 40);
    // Room for the scroll bar, so that it never covers a tile.
    let width = w.saturating_sub(16);
    page.tiles.set_position(8, below as i32);
    page.tiles.set_size(width, page.tiles.full_height(width));
}

/// Wait for the page scripts before changing the tile or its ranking.
pub(crate) struct Visit {
    generation: u32,
    url: String,
    title: String,
    picture: bool,
}

/// A document has arrived. `asked` is the address before redirects.
pub(crate) fn arrived(index: usize, asked: &str, url: &str, title: &str, status: u16, headers: &str) {
    let tab = &mut crate::state().tabs[index];
    tab.preview_of = None;
    tab.pending_site = None;
    let mitigation = crate::http::find_header_value(headers, "cf-mitigated");
    if !sites::eligible(status, title, mitigation) || tab.posted || [asked, url].into_iter().any(libwebview::url_privacy::sign_in) {
        return;
    }
    let Some(front) = sites::front(asked) else { return };
    // Deeper pages can show what is only meant for the visitor.
    let is_front = [asked, url].into_iter().all(sites::is_front);
    let stored = crate::http::find_header_value(headers, "cache-control")
        .is_none_or(|value| !value.to_ascii_lowercase().contains("no-store"));
    tab.pending_site = Some(Visit {
        generation: tab.load_state.generation,
        url: front,
        title: if is_front { title.into() } else { String::new() },
        picture: is_front && stored,
    });
}

/// The page of this tab is complete.
pub(crate) fn loaded(index: usize) {
    let tab = &mut crate::state().tabs[index];
    let Some(visit) = tab.pending_site.take() else { return };
    if visit.generation != tab.load_state.generation || sites::waiting(&tab.page_title)
        || tab.webview.dom().and_then(|dom| dom.find_title()).as_deref().is_some_and(sites::waiting) {
        return;
    }
    sites().visit(&visit.url, &visit.title, now());
    save();
    if visit.picture {
        tab.preview_of = Some(visit.url);
        previews::take_soon(index);
    }
}

/// Visited sites, those opened most first.
pub(crate) fn known(mut each: impl FnMut(&str, &str)) {
    sites().visited(now()).into_iter().for_each(|site| each(site.name(), &site.url));
}

/// Together with the data of websites.
pub(crate) fn forget_visits() {
    for tab in &mut crate::state().tabs {
        tab.pending_site = None;
        tab.preview_of = None;
    }
    sites().forget_visits();
    previews::delete_all();
    changed();
}
