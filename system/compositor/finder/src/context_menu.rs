//! The menu of a right click on a file, a folder or the free area.
use super::*;

/// Added to the variant when the menu offers to unpack an archive.
const UNPACK: u32 = 8;

pub fn choose(index: u32) {
    // Use the menu variant that was stored at right-click time (by update),
    // NOT the current entry type — the directory or selection may have changed since then.
    let mut variant = app().ctx_menu_variant;
    let mut index = index;
    // Unpack stands in third place, everything else is as without it.
    if variant >= UNPACK {
        if index == 2 {
            let s = app();
            if let [selected] = get_selected_indices()[..] {
                let name = String::from(s.entries[selected].name_str());
                unpacking::start(&s.cwd, &name);
            }
            return;
        }
        variant -= UNPACK;
        index -= (index > 2) as u32;
    }
    if variant == 4 {
        if index == 2 {
            show_share_with();
            return;
        }
        variant = 2;
        index -= (index > 2) as u32;
    }

    // Variant 3 = background menu (no selection)
    if variant == 3 {
        match index {
            0 => empty_space::new_folder(),
            1 => paste_entry(),
            _ => {}
        }
        return;
    }

    // Resolve paste index for the active variant (paste needs no selection)
    // variant 0: Open|Add to Dock|Show Package Contents|-|Cut|Copy|Paste|-|Rename|Delete|-|Copy Path|Properties
    // variant 1: Open|-|Cut|Copy|Paste|-|Rename|Delete|-|Copy Path|Properties
    // variant 2: Open|Open With...|-|Cut|Copy|Paste|-|Rename|Delete|-|Copy Path|Properties
    // variant 4: like 2 with Share With... in third place
    let paste_idx = match variant {
        0 => 6u32,
        1 => 4,
        _ => 5,
    };
    if index == paste_idx {
        paste_entry();
        return;
    }

    // All other actions require a valid selection
    let s = app();
    let sel = s.grid.selected_row();
    if sel == u32::MAX {
        return;
    }
    let idx = sel as usize;
    if idx >= s.entries.len() {
        return;
    }

    if variant == 0 {
        // Open|Add to Dock|Show Package Contents|-|Cut|Copy|Paste|-|Rename|Delete|-|Copy Path|Properties
        match index {
            0 => open_entry(idx),
            1 => add_to_dock(idx),
            2 => show_package_contents(idx),
            4 => cut_selected(),
            5 => copy_selected(),
            8 => start_rename(idx),
            9 => confirm_delete(),
            11 => copy_path(idx),
            12 => show_properties(idx),
            _ => {}
        }
    } else if variant == 1 {
        // Open|-|Cut|Copy|Paste|-|Rename|Delete|-|Copy Path|Properties
        match index {
            0 => open_entry(idx),
            2 => cut_selected(),
            3 => copy_selected(),
            6 => start_rename(idx),
            7 => confirm_delete(),
            9 => copy_path(idx),
            10 => show_properties(idx),
            _ => {}
        }
    } else {
        // Open|Open With...|-|Cut|Copy|Paste|-|Rename|Delete|-|Copy Path|Properties
        match index {
            0 => open_entry(idx),
            1 => show_open_with(idx, ""),
            3 => cut_selected(),
            4 => copy_selected(),
            7 => start_rename(idx),
            8 => confirm_delete(),
            10 => copy_path(idx),
            11 => show_properties(idx),
            _ => {}
        }
    }
}

pub fn update() {
    let s = app();
    let sel = s.grid.selected_row();

    if sel == u32::MAX || sel as usize >= s.entries.len() {
        // No selection: the menu of the folder itself
        s.ctx_menu_variant = 3; // 3 = background (no selection)
        s.ctx_menu.set_text(&i18n::t_items(empty_space::MENU));
        return;
    }

    let idx = sel as usize;
    let is_app = s.entries[idx].is_app_bundle();
    let is_dir = s.entries[idx].entry_type == TYPE_DIR;

    let (menu_text, variant) = if is_app {
        (i18n::t("Open|Add to Dock|Show Package Contents|-|Cut|Copy|Paste|-|Rename|Delete|-|Copy Path|Properties"), 0u32)
    } else if is_dir {
        (
            i18n::t("Open|-|Cut|Copy|Paste|-|Rename|Delete|-|Copy Path|Properties"),
            1u32,
        )
    } else if !sharing_apps(&selected_files()).is_empty() {
        (
            i18n::t("Open|Open With...|Share With...|-|Cut|Copy|Paste|-|Rename|Delete|-|Copy Path|Properties"),
            4u32,
        )
    } else {
        (
            i18n::t("Open|Open With...|-|Cut|Copy|Paste|-|Rename|Delete|-|Copy Path|Properties"),
            2u32,
        )
    };

    if !is_dir && get_selected_indices().len() == 1 && unpacking::is_archive(s.entries[idx].name_str()) {
        let mut entries: Vec<&str> = menu_text.split('|').collect();
        entries.insert(2, i18n::t("Unpack"));
        s.ctx_menu_variant = variant + UNPACK;
        s.ctx_menu.set_text(&entries.join("|"));
        return;
    }
    s.ctx_menu_variant = variant;

    // Update existing context menu text (don't create a new one — it wouldn't have a parent)
    s.ctx_menu.set_text(menu_text);
}
