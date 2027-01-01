// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Paper, margins, columns, headers and footers of the section with the caret.

use libanyui_client as ui;
use libdocument::length::{Length, CENTIMETRE, INCH};
use libdocument::PageSetup;

use libinspector::*;
use crate::{app, changed, commands};

/// Width and height in tenths of a millimetre.
const PAPERS: [(&str, Length, Length); 5] = [("A4", 2100, 2970), ("A5", 1480, 2100), ("A3", 2970, 4200), ("Letter", 2159, 2794), ("Legal", 2159, 3556)];
const TENTH: Length = CENTIMETRE / 100;

pub struct Panel {
    paper: Choice,
    turned: Choice,
    margins: [Number; 4],
    columns: Choice,
    header: Switch,
    footer: Switch,
    numbers: Switch,
    first: Switch,
}

fn change(change: impl FnOnce(&mut libdocument::Section)) {
    app().text.editor.change_section(commands::section(), change);
    changed();
}

fn close(a: Length, b: Length) -> bool {
    (a - b).abs() < 10 * TENTH
}

/// Margins never leave less than two centimetres for the text.
fn sound(page: &mut PageSetup) {
    let least = 2 * CENTIMETRE;
    for (a, b, all) in [(&mut page.left, &mut page.right, page.width), (&mut page.top, &mut page.bottom, page.height)] {
        let most = (all - least).max(0);
        *a = (*a).clamp(0, most);
        *b = (*b).clamp(0, most - *a);
    }
}

impl Panel {
    pub fn new(body: &ui::View) -> Self {
        let page = group(body, "Page");
        let line = row(&page);
        caption(&line, "Paper size");
        let paper = choice(&line, &PAPERS.map(|p| p.0), CONTROL, CONTROL_W, |n| change(|s| {
            let (_, w, h) = PAPERS[n.min(PAPERS.len() - 1)];
            let turned = s.page.width > s.page.height;
            (s.page.width, s.page.height) = if turned { (h * TENTH, w * TENTH) } else { (w * TENTH, h * TENTH) };
            sound(&mut s.page);
        }));
        let line = row(&page);
        caption(&line, "Orientation");
        let turned = choice(&line, &["Portrait", "Landscape"], CONTROL, CONTROL_W, |n| change(|s| {
            if (s.page.width > s.page.height) != (n == 1) {
                (s.page.width, s.page.height) = (s.page.height, s.page.width);
                sound(&mut s.page);
            }
        }));
        let line = row(&page);
        caption(&line, "Columns");
        let columns = choice(&line, &["1", "2", "3", "4"], CONTROL, CONTROL_W, |n| change(|s| {
            s.columns.count = n as u8 + 1;
            s.columns.gap = s.columns.gap.clamp(0, INCH);
        }));
        let edges = group(body, "Margins");
        let margins = [("Top", 0), ("Bottom", 1), ("Left", 2), ("Right", 3)].map(|(name, side)| {
            let line = row(&edges);
            caption(&line, name);
            number(&line, CONTROL, CONTROL_W, move |v| change(|s| {
                let value = (v.clamp(0., 30.) * CENTIMETRE as f64) as Length;
                let page = &mut s.page;
                *[&mut page.top, &mut page.bottom, &mut page.left, &mut page.right][side] = value;
                sound(page);
            }))
        });
        let margin = |footer: bool| move |on: bool| {
            let section = commands::section();
            if on {
                commands::run(if footer { commands::FOOTER } else { commands::HEADER });
            } else {
                app().text.editor.remove_margin(section, footer);
                changed();
            }
        };
        let texts = group(body, "Header and footer");
        let header = switch(&texts, "Page header", margin(false));
        let footer = switch(&texts, "Page footer", margin(true));
        let numbers = switch(&texts, "Page numbers", |on| {
            let section = commands::section();
            if on { app().text.editor.number_pages(section) } else { app().text.editor.unnumber_pages(section) }
            changed();
        });
        let first = switch(&texts, "Different first page", |on| change(|s| s.first_differs = on));
        Self { paper, turned, margins, columns, header, footer, numbers, first }
    }

    pub fn show(&self) {
        let editor = &app().text.editor;
        let number = commands::section();
        let section = editor.document().section_at(number);
        let page = &section.page;
        let (w, h) = (page.width.min(page.height), page.width.max(page.height));
        self.paper.show(PAPERS.iter().position(|p| close(p.1 * TENTH, w) && close(p.2 * TENTH, h)));
        self.turned.show(Some((page.width > page.height) as usize));
        self.columns.show(Some(section.columns.count.max(1) as usize - 1).filter(|n| *n < 4));
        for (field, value) in self.margins.iter().zip([page.top, page.bottom, page.left, page.right]) {
            field.show(Some(value as f64 / CENTIMETRE as f64), "cm");
        }
        self.header.show(editor.margin(number, false).is_some());
        self.footer.show(editor.margin(number, true).is_some());
        self.numbers.show(editor.has_numbers(number));
        self.first.show(section.first_differs);
    }
}
