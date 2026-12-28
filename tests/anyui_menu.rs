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
