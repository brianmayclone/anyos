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
    card: ui::Card,
}

#[derive(Clone, Default)]
pub(super) struct Rows(Rc<RefCell<Vec<Row>>>);

impl Rows {
    pub(super) fn add(&self, bundle: &str, rights: &str, card: ui::Card) {
        self.0.borrow_mut().push(Row { bundle: String::from(bundle), rights: String::from(rights), card });
    }

    /// Takes away the row of `removed`, and those whose program is gone too.
    pub(super) fn update(&self, removed: Option<&str>) {
        self.0.borrow_mut().retain(|row| {
            let stays = removed != Some(row.bundle.as_str()) && fs::lstat(&row.bundle, &mut [0; 7]) == 0;
            if !stays {
                permissions::perm_delete(&row.rights);
                row.card.remove();
            }
            stays
        });
    }
}
