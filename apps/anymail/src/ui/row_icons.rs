// SPDX-License-Identifier: MIT
//! Reserve the same leading space for every sender. DataGrid cells carry
//! a single icon, so stack the system symbols in the order of the text lines.
use crate::{tc, MessageSummary};
use anyos_std::{vec, Vec};
use libanyui_client as ui;

pub(super) struct Icons {
    size: u32,
    height: u32,
    columns: [Vec<u32>; 8],
}

impl Icons {
    pub fn new() -> Self {
        let scale = ui::theme::get_scale_factor();
        let size = ui::dpi::scale_size(14, scale);
        let step = ui::dpi::scale_size(20, scale);
        let height = 2 * step + size;
        let symbols = [
            ui::Icon::system(
                "circle",
                ui::IconType::Filled,
                0xff168cff,
                ui::dpi::scale_size(10, scale),
            ),
            ui::Icon::system(
                "paperclip",
                ui::IconType::Outline,
                tc().text_secondary,
                size,
            ),
            ui::Icon::system("flag", ui::IconType::Filled, tc().warning, size),
        ];
        let columns = core::array::from_fn(|bits| {
            if bits == 0 {
                return Vec::new();
            }
            let mut pixels = vec![0; (size * height) as usize];
            for (i, symbol) in symbols.iter().enumerate() {
                if bits & (1 << i) == 0 {
                    continue;
                }
                let Some(icon) = symbol else { continue };
                let x = (size - icon.width) / 2;
                let top = step * i as u32 + (size - icon.height) / 2;
                for (y, line) in icon.pixels.chunks_exact(icon.width as usize).enumerate() {
                    let start = ((top + y as u32) * size + x) as usize;
                    pixels[start..start + line.len()].copy_from_slice(line);
                }
            }
            pixels
        });
        Self {
            size,
            height,
            columns,
        }
    }
    pub fn set(&self, grid: &ui::DataGrid, row: u32, m: &MessageSummary) -> u16 {
        let bits = (!m.is_seen()) as usize
            | ((m.has_attachment() as usize) << 1)
            | ((m.is_flagged() as usize) << 2);
        if bits == 0 {
            grid.set_cell_icon(row, 0, &[], 0, 0);
            22
        } else {
            grid.set_cell_icon(row, 0, &self.columns[bits], self.size, self.height);
            0
        }
    }
}
