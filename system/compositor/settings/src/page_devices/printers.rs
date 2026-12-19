// SPDX-License-Identifier: MIT
//! Default output for the central print queue. No driver downloads required.
use crate::layout;
use alloc::{format, string::String, vec::Vec};
use anyos_std::{i18n::t, printing, process};
use libanyui_client as ui;
use ui::Widget;

pub(super) fn build(panel: &ui::View) {
    layout::section_title(panel, t("Printers"));
    let card = layout::build_auto_card(panel);
    let address = anyos_std::fs::read_to_string("/System/etc/printer.conf").unwrap_or_default();
    let address = address.trim();
    let editable = process::getuid() == 0;
    let mut items = format!(
        "{}|IPP · PDF|IPP · PostScript|JetDirect · PostScript",
        t("None")
    );
    let mut usb = Vec::new();
    for id in printing::usb_printers() {
        let suffix = format!("{:04x}:{:04x}", id >> 16, id & 65535);
        items.push_str(&format!("|USB {} · PostScript", suffix));
        usb.push(format!("usb://{}", suffix))
    }
    let mut index = 0;
    let mut host = "";
    for (i, prefix) in ["ipp://", "ps+ipp://", "socket://"].iter().enumerate() {
        if let Some(rest) = address.strip_prefix(prefix) {
            index = i + 1;
            host = rest;
        }
    }
    if address.starts_with("usb://") {
        if let Some(pos) = usb.iter().position(|u| u == address) {
            index = pos + 4;
        } else {
            items.push_str(&format!("|USB · {}", t("Disconnected")));
            index = usb.len() + 4;
            usb.push(String::from(address))
        }
    }
    let row = layout::build_setting_row(&card, t("Default printer"), true);
    let dd = ui::DropDown::new(&items);
    dd.set_dock(ui::DOCK_FILL);
    dd.set_size(220, 28);
    dd.set_margin(196, 8, 0, 8);
    dd.set_selected_index(index as u32);
    dd.set_enabled(editable);
    row.add(&dd);
    layout::build_separator(&card);
    let row = layout::build_setting_row(&card, t("Network address"), false);
    let field = ui::TextField::new();
    field.set_dock(ui::DOCK_FILL);
    field.set_margin(196, 7, 0, 7);
    field.set_size(260, 30);
    field.set_text(host);
    row.add(&field);
    let actions = ui::View::new();
    actions.set_dock(ui::DOCK_TOP);
    actions.set_margin(20, 4, 20, 12);
    actions.set_size(500, 34);
    card.add(&actions);
    let save = ui::Button::new(t("Apply"));
    save.set_dock(ui::DOCK_RIGHT);
    save.set_size(106, 32);
    save.set_enabled(editable);
    actions.add(&save);
    let status = ui::Label::new("");
    status.set_dock(ui::DOCK_FILL);
    status.set_margin(0, 8, 8, 0);
    status.set_font_size(12);
    status.set_text_color(layout::text_dim());
    actions.add(&status);
    let update = move |idx| {
        field.set_enabled(editable && matches!(idx, 1..=3));
        field.set_placeholder(match idx {
            1 | 2 => "192.0.2.10/ipp/print",
            3 => "192.0.2.10:9100",
            _ => "",
        });
        status.set_text(t(if !editable {
            "Administrator account required"
        } else {
            match idx {
                0 => "Select a printer to enable delivery",
                1 => "PDF documents · unencrypted network",
                2 | 3 => "Text documents · unencrypted network",
                _ => "Text documents · USB PostScript printer",
            }
        }));
    };
    update(index as u32);
    dd.on_selection_changed(move |e| update(e.index));
    if !editable {
        return;
    }
    save.on_click(move |_| {
        let mut buf = [0; 256];
        let n = field.get_text(&mut buf) as usize;
        let value = buf
            .get(..n)
            .and_then(|b| core::str::from_utf8(b).ok())
            .unwrap_or("")
            .trim();
        let endpoint = match dd.selected_index() {
            0 => String::new(),
            1 | 2 => format!(
                "{}ipp://{}{}",
                if dd.selected_index() == 2 { "ps+" } else { "" },
                value,
                if value.contains('/') {
                    ""
                } else {
                    "/ipp/print"
                }
            ),
            3 => format!("socket://{}", value),
            idx => match usb.get(idx as usize - 4) {
                Some(s) => s.clone(),
                None => return,
            },
        };
        let msg = match printing::configure(&endpoint) {
            Ok(()) => "Printer settings saved",
            Err(msg) => msg,
        };
        status.set_text(t(msg));
        status.set_tooltip(t(msg));
    });
}
