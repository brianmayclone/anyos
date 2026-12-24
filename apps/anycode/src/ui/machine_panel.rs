//! Instructions, registers and memory of the stopped program.
use alloc::{format, string::String, vec::Vec};
use anyos_std::i18n::t;
use libanyui_client as ui;
use ui::{ColumnDef, Widget};

use crate::logic::gdb::Gdb;

pub struct MachinePanel {
    code: ui::DataGrid,
    registers: ui::DataGrid,
    memory: ui::DataGrid,
    pub address: ui::TextField,
    hint: ui::Label,
    split: ui::SplitView,
}

impl MachinePanel {
    /// Second, the view to show in the tab.
    pub fn new() -> (Self, ui::View) {
        let tc = ui::theme::colors();
        let panel = ui::View::new();
        panel.set_dock(ui::DOCK_FILL);
        panel.set_color(tc.editor_bg);

        let hint = ui::Label::new(t("Pause a program in the debugger to see its instructions."));
        hint.set_dock(ui::DOCK_TOP);
        hint.set_size(400, 22);
        hint.set_margin(14, 14, 14, 0);
        hint.set_text_color(tc.text_secondary);
        panel.add(&hint);

        let split = ui::SplitView::new();
        split.set_dock(ui::DOCK_FILL);
        split.set_split_ratio(50);
        split.set_visible(false);
        panel.add(&split);

        let grid = |columns: &[ColumnDef]| {
            let grid = ui::DataGrid::new(300, 200);
            grid.set_dock(ui::DOCK_FILL);
            grid.set_font(4);
            grid.set_row_height(20);
            grid.set_columns(columns);
            grid
        };
        let code = grid(&[
            ColumnDef::new(t("Address")).width(112),
            ColumnDef::new(t("Instruction")).width(300),
            ColumnDef::new(t("Bytes")).width(200),
        ]);
        split.add(&code);

        let right = ui::SplitView::new();
        right.set_split_ratio(38);
        split.add(&right);
        let registers = grid(&[
            ColumnDef::new(t("Register")).width(74),
            ColumnDef::new(t("Value")).width(160),
        ]);
        right.add(&registers);

        let side = ui::View::new();
        side.set_color(tc.editor_bg);
        right.add(&side);
        let address = ui::TextField::new();
        address.set_dock(ui::DOCK_TOP);
        address.set_size(200, 28);
        address.set_margin(6, 4, 6, 4);
        address.set_font(4);
        address.set_text("$sp");
        address.set_placeholder(t("Address or expression"));
        address.set_tooltip(t("Address or expression"));
        side.add(&address);
        let memory = grid(&[
            ColumnDef::new(t("Address")).width(136),
            ColumnDef::new(t("Memory")).width(196),
            ColumnDef::new(t("Text")).width(80),
        ]);
        side.add(&memory);
        (Self { code, registers, memory, address, hint, split }, panel)
    }

    pub fn update(&self, gdb: Option<&Gdb>) {
        let shown = gdb.filter(|g| g.is_stopped() && !g.code.is_empty());
        self.hint.set_visible(shown.is_none());
        self.split.set_visible(shown.is_some());
        let Some(gdb) = shown else { return };
        let tc = ui::theme::colors();

        let code = gdb.code.iter().map(|line| [short(&line.address), line.text.clone(), line.bytes.clone()]);
        fill(&self.code, code.collect());
        let colors: Vec<u32> = gdb
            .code
            .iter()
            .flat_map(|_| [tc.text_secondary, tc.text, tc.text_secondary])
            .collect();
        self.code.set_cell_colors(&colors);
        let current = gdb.code.iter().flat_map(|line| [if line.current { tc.editor_selection } else { 0 }; 3]);
        self.code.set_cell_bg_colors(&current.collect::<Vec<u32>>());

        let registers = gdb.registers.iter().map(|(name, value)| [name.clone(), value.clone()]);
        fill(&self.registers, registers.collect());

        let mut rows = Vec::new();
        if let Some((start, bytes)) = &gdb.memory {
            for (i, line) in bytes.chunks(8).enumerate() {
                let hex: Vec<String> = line.iter().map(|b| format!("{b:02x}")).collect();
                let text = line.iter().map(|&b| if (32..127).contains(&b) { b as char } else { '.' });
                rows.push([format!("{:x}", start + i as u64 * 8), hex.join(" "), text.collect()]);
            }
        } else {
            rows.push([String::new(), String::from(t("This address cannot be read")), String::new()]);
        }
        fill(&self.memory, rows);
    }
}

/// Without the prefix and the leading zeros.
fn short(address: &str) -> String {
    let digits = address.trim_start_matches("0x").trim_start_matches('0');
    String::from(if digits.is_empty() { "0" } else { digits })
}

fn fill<const N: usize>(grid: &ui::DataGrid, rows: Vec<[String; N]>) {
    let mut data = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        if i > 0 {
            data.push(0x1e);
        }
        data.extend_from_slice(row.join("\u{1f}").as_bytes());
    }
    grid.set_row_count(rows.len() as u32);
    grid.set_data_raw(&data);
}
