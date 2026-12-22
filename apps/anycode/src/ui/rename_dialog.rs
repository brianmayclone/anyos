//! Asks for the new name of a symbol.
use alloc::string::String;
use anyos_std::i18n::{t, tf};

use super::input_dialog::{self, Text};

pub fn show(current: &str, accept: impl Fn(&str) + 'static) {
    let old = String::from(current);
    input_dialog::show(
        Text {
            title: t("Rename"),
            label: &tf("New name for {}", &[&current]),
            value: current,
            accept: t("Rename"),
        },
        move |name| {
            if !name.is_empty() && name != old {
                accept(name);
            }
        },
    );
}
