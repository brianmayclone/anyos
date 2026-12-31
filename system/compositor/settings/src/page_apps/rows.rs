//! The rows of programs that can be removed. One uninstaller may take several
//! with it, such as the entries of one program for special modes.
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::{fs, permissions};
use core::cell::RefCell;
use libanyui_client as ui;

struct Row {
    bundle: String,
    rights: String,
    /// The entry of a Windows program, which another uninstaller can remove.
    windows: bool,
    card: ui::Card,
}

#[derive(Clone, Default)]
pub(super) struct Rows(Rc<RefCell<Vec<Row>>>);

impl Rows {
    pub(super) fn add(&self, bundle: &str, rights: &str, windows: bool, card: ui::Card) {
        self.0.borrow_mut().push(Row { bundle: String::from(bundle), rights: String::from(rights), windows, card });
    }

    /// Takes away the row of `removed`, and those of Windows programs that are
    /// gone too. Other programs only leave with their own row: an update may
    /// replace their folder at this moment.
    pub(super) fn update(&self, removed: Option<&str>) {
        self.0.borrow_mut().retain(|row| {
            let gone = row.windows && fs::lstat(&row.bundle, &mut [0; 7]) != 0;
            let stays = removed != Some(row.bundle.as_str()) && !gone;
            if !stays {
                permissions::perm_delete(&row.rights);
                row.card.remove();
            }
            stays
        });
    }
}
