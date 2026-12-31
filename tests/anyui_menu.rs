//! rustc +stable --edition 2021 --test tests/anyui_menu.rs -o build/anyui-menu && build/anyui-menu
//! The menu a program builds arrives whole at the menu bar.
#![allow(dead_code)]
extern crate alloc;
extern crate self as libimage_client;

pub fn trim_and_scale(_: &[u32], _: u32, _: u32, _: &mut [u32], _: u32, _: u32) -> bool {
    unreachable!()
}

#[path = "../system/compositor/compositor/src/menu/types.rs"]
mod types;
#[path = "../system/compositor/compositor/src/menu/layout.rs"]
mod layout;
mod desktop {
    pub mod window {
        pub fn menubar_height() -> u32 { 24 }
    }
    pub mod theme {
        pub fn scale(value: u32) -> u32 { value }
        pub fn is_light() -> bool { true }
        pub fn color_menubar_bg() -> u32 { 0xFFFFFFFF }
        pub fn color_menubar_text() -> u32 { 0xFF000000 }
    }
}
#[path = "../libs/libanyui_client/src/controls"]
mod controls {
    pub mod menubar;
    pub mod about {
        pub const APP_MENU_ABOUT: u32 = 1;
        pub fn show_about() {}
    }
}
mod events {
    pub type Thunk = extern "C" fn(u32, u32, u64);
    pub fn register(_: impl FnMut(u32, u32) + 'static) -> (Thunk, u64) {
        unreachable!()
    }
}
struct Lib {
    set_menu_fn: fn(u32, *const u8, u32),
    on_menu_item_fn: fn(u32, events::Thunk, u64),
    update_menu_item_fn: fn(u32, u32, u32),
}
fn lib() -> &'static Lib {
    unreachable!()
}

use controls::menubar::MenuBarBuilder;
use types::MenuBarDef;

#[test]
fn large_menus_arrive_whole() {
    let mut all = MenuBarBuilder::new();
    for menu in 0..8 {
        let mut one = all.menu(&format!("Menü {menu}"));
        for item in 0..60 {
            one = one.item_with_keys(menu * 100 + item, "Größe der Schrift ändern", "Strg+Umschalt+Bild ab", 0);
        }
        all = one.end_menu();
    }
    let data = all.build();
    assert!(data.len() > 4096 && data.len() <= types::MENU_BYTES);
    let def = MenuBarDef::parse(data).unwrap();
    let last = def.menus.iter().rev().find(|m| m.title == "Menü 7").unwrap();
    assert_eq!(last.items.len(), 60);
    assert_eq!(last.items[59].label, "Größe der Schrift ändern\tStrg+Umschalt+Bild ab");
}

#[test]
fn only_marked_menus_open_by_their_letter() {
    let mut menu = MenuBarBuilder::new()
        .menu("Tab").item(1, "a", 0).end_menu()
        .menu_by_letter("Tools").item(2, "b", 0).end_menu()
        .menu_by_letter("Öffnen").item(3, "c", 0).end_menu()
        .menu_by_letter("").item(4, "d", 0).end_menu();
    let def = MenuBarDef::parse(menu.build()).unwrap();
    let titles: Vec<_> = def.menus.iter().map(|m| m.title.as_str()).collect();
    assert_eq!(titles, ["Tab", "Tools", "Öffnen", ""]);
    let found = |c| def.menu_of_letter(c);
    assert_eq!((found('t'), found('T')), (Some(1), Some(1)));
    assert_eq!((found('ö'), found('Ö')), (Some(2), Some(2)));
    assert_eq!((found('x'), found('\0'), found('\t')), (None, None, None));
}

#[test]
fn long_texts_end_at_a_whole_character() {
    for shift in 0..4 {
        let text = "x".repeat(shift) + &"ü€".repeat(100);
        let mut menu = MenuBarBuilder::new().menu(&text).item(1, &text, 0).end_menu();
        let def = MenuBarDef::parse(menu.build()).unwrap();
        assert!(def.menus.iter().any(|m| m.title.len() > 100 && text.starts_with(&m.title)));
    }
}

extern crate self as libdesktop;
#[path = "../libs/libdesktop/src/menu_icons.rs"]
pub mod menu_icons;

#[test]
fn old_and_named_menu_items_keep_their_commands() {
    let long = "ü".repeat(80);
    let mut bar = MenuBarBuilder::new().menu("Datei")
        .item_with_keys(42, "Copy", "Ctrl+C", 4)
        .item_with_icon(43, "Kopie erstellen\tStrg+D", 1, "copy")
        .item_with_icon(44, "Copy", 0, "no-such-icon")
        .item_with_icon(45, &long, 0, "search")
        .item_with_icon(46, "Öffnen", 0, "../file")
        .end_menu();
    let data = bar.build();
    let def = MenuBarDef::parse(data).unwrap();
    let items = &def.menus[0].items;
    assert_eq!(items[0].item_id, 42);
    assert!(items[0].is_checked());
    assert_eq!(items[0].keys(), Some("Ctrl+C"));
    assert_eq!(items[1].item_id, 43);
    assert!(items[1].is_disabled());
    assert_eq!(items[1].text(), "Kopie erstellen");
    assert_eq!(items[1].keys(), Some("Strg+D"));
    assert_eq!(items[2].text(), "Copy");
    assert_eq!(items[3].label, long);
    assert_eq!(items[4].label, "Öffnen");
    let mut reads = 0;
    let masks = menu_icons::masks(items.iter().map(|i| i.caption()), |s| s, |name| {
        reads += 1;
        (name == "copy").then(|| vec![1])
    });
    assert_eq!(reads, 2);
    assert!(masks[0].is_some() && masks[1].is_some() && masks[2].is_none());
    assert!(MenuBarDef::parse(&data[..data.len()-4]).is_none());
}

#[test]
fn command_names_require_a_whole_unambiguous_match() {
    let name = |s| menu_icons::resolve(s, |key| match key {
        "Open" => "Öffnen",
        "Paste" | "Copy" => "Gleich",
        _ => key,
    });
    assert_eq!(name("Öffnen…"), Some("folder-open"));
    assert_eq!(name("Öffnen …"), Some("folder-open"));
    assert_eq!(name("Öffnen mit"), None);
    assert_eq!(name("Gleich"), None);
    assert_eq!(name("@copy\x1fÖffnen"), Some("copy"));
    assert_eq!(name("@../../x\x1fOpen"), None);
    assert_eq!(name("1\x1fOpen"), None);
}

#[test]
fn menus_bound_distinct_requests_and_cache_missing_symbols() {
    let labels: Vec<_> = (0..256).map(|i| format!("@test-{i}\x1fOpen")).collect();
    let mut reads = 0;
    let icons = menu_icons::masks(
        labels.iter().flat_map(|label| [label.as_str(); 2]),
        |s| s,
        |_| {
            reads += 1;
            None
        },
    );
    assert_eq!(reads, 128);
    assert_eq!(icons.len(), 512);
    assert!(icons.iter().all(Option::is_none));
}

extern crate self as anyos_std;
mod i18n {
    pub fn lang() -> &'static str { "de" }

    pub fn t(key: &str) -> &str {
        match key {
            "Reply" => "Antworten",
            "Settings" => "Einstellungen",
            _ => key,
        }
    }
}

#[test]
fn translated_actions_keep_their_icon_on_an_english_desktop() {
    let mut bar = MenuBarBuilder::new().menu("Nachricht")
        .item_with_keys(11, "Antworten", "Strg+R", 0)
        .item(12, "Einstellungen…", 1)
        .item_with_icon(13, "Antworten", 0, "send")
        .item(14, "Antworten", 4)
        .end_menu();
    let def = MenuBarDef::parse(bar.build()).unwrap();
    let items = &def.menus[0].items;
    assert_eq!(items[0].keys(), Some("Strg+R"));
    assert_eq!(items[0].text(), "Antworten");
    assert_eq!(menu_icons::resolve(items[0].caption(), |key| key), Some("arrow-back-up"));
    assert_eq!(menu_icons::resolve(items[1].caption(), |key| key), Some("settings"));
    assert_eq!(menu_icons::resolve(items[2].caption(), |key| key), Some("send"));
    assert_eq!(items[3].caption(), "Antworten");
}

#[test]
fn checkmarks_and_submenu_arrows_replace_even_explicit_icons() {
    let mut item = types::MenuItem { item_id: 1, label: "@copy\x1fCopy".into(), flags: 0 };
    assert_eq!(item.icon_caption(), item.caption());
    for flags in [types::MENU_FLAG_CHECKED, types::MENU_FLAG_SUBMENU, types::MENU_FLAG_SEPARATOR] {
        item.flags = flags;
        assert_eq!(item.icon_caption(), "");
        assert_eq!(item.text(), "Copy");
    }
}

#[test]
fn uncommon_commands_are_plain() {
    for label in ["Save As…", "Quit", "View Source", "Close Tab", "Zoom In", "Reply All"] {
        assert_eq!(menu_icons::resolve(label, |key| key), None);
    }
}

#[test]
fn added_names_never_push_menu_commands_past_the_desktop_limit() {
    let mut bar = MenuBarBuilder::new();
    for menu in 0..20 {
        let mut group = bar.menu("Datei");
        for id in 0..90 {
            group = group.item_with_keys(id, "Antworten", "Strg+R", 0);
        }
        bar = group.item(99, "Ende", 0).end_menu();
    }
    let bytes = bar.build();
    assert!(bytes.len() <= types::MENU_BYTES);
    let parsed = MenuBarDef::parse(bytes).unwrap();
    assert_eq!(parsed.menus.len(), 20);
    for group in parsed.menus {
        assert_eq!(group.items[89].label, "Antworten\tStrg+R");
        assert_eq!(group.items[90].item_id, 99);
    }
}

#[test]
fn keyboard_request_selects_only_a_supplied_menu_or_the_program_menu() {
    let mut bar = MenuBarBuilder::new().menu("File").item(1, "New", 0).end_menu();
    let data = bar.build();
    assert_eq!(MenuBarDef::parse_request(data).unwrap().1, None);
    assert!(MenuBarDef::parse_request(b"MKEY").is_none());
    for index in [0u32, u32::MAX, 1, 100] {
        let request = [b"MKEY".as_slice(), &index.to_le_bytes(), data].concat();
        let parsed = MenuBarDef::parse_request(&request);
        if index == 0 || index == u32::MAX {
            let (def, key) = parsed.unwrap();
            assert_eq!(def.menus[0].title, "File");
            assert_eq!(key, Some(index));
        } else {
            assert!(parsed.is_none());
        }
    }
}
