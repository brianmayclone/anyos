// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Pages, columns, and where each section ends.

use crate::bytes::{changes, u16_at, u32_at, Change};
use crate::file::{part, File};
use crate::letters::{border, old_border};
use crate::lists::kind_of_pages;
use alloc::vec::Vec;
use libdocument::length::twips;
use libdocument::{Columns, PageSetup, Section, SectionStart};

/// The sections, each with the number of the letter after its last one
pub fn read(file: &File) -> Vec<(u32, Section)> {
    let places = file.places(part::SECTIONS, 12);
    let section = |(n, data): (usize, &&[u8])| {
        let at = u32_at(data, 2).unwrap_or(u32::MAX) as usize;
        let size = u16_at(&file.main, at).map_or(0, usize::from);
        let list = at.checked_add(2).and_then(|start| file.main.get(start..start.checked_add(size)?)).unwrap_or(&[]);
        (places.at[n + 1], one(list))
    };
    places.data.iter().enumerate().map(section).collect()
}

fn one(list: &[u8]) -> Section {
    // What holds if nothing is said: American paper.
    let mut page = PageSetup {
        width: twips(12240),
        height: twips(15840),
        top: twips(1440),
        bottom: twips(1440),
        left: twips(1800),
        right: twips(1800),
        gutter: 0,
        header: twips(720),
        footer: twips(720),
        ..Default::default()
    };
    let mut section = Section { columns: Columns::default(), ..Default::default() };
    let (mut counts_anew, mut first) = (false, 1);
    for change in changes(list) {
        let length = |change: &Change| twips(change.word().into());
        // Below zero the text may not move the margin.
        let height = |change: &Change| twips(i32::from(change.short()).abs());
        match change.code {
            0x3009 => {
                section.start = match change.byte() {
                    0 => SectionStart::Continuous,
                    1 => SectionStart::NewColumn,
                    3 => SectionStart::EvenPage,
                    4 => SectionStart::OddPage,
                    _ => SectionStart::NewPage,
                }
            }
            0x300A => section.first_differs = change.on(),
            0x500B => section.columns.count = change.word().saturating_add(1).min(45) as u8,
            0x900C => section.columns.gap = length(&change),
            0x3019 => section.columns.line = change.on(),
            0xB01F => page.width = length(&change),
            0xB020 => page.height = length(&change),
            0xB021 => page.left = length(&change),
            0xB022 => page.right = length(&change),
            0x9023 => page.top = height(&change),
            0x9024 => page.bottom = height(&change),
            0xB025 => page.gutter = length(&change),
            0xB017 => page.header = length(&change),
            0xB018 => page.footer = length(&change),
            0x300E => section.number_kind = kind_of_pages(change.byte()),
            0x3011 => counts_anew = change.on(),
            0x501C => first = change.word().into(),
            0x7044 => first = change.long().min(32767) as i32,
            0x702B => page.borders.top = old_border(change.value).unwrap_or_default(),
            0x702C => page.borders.left = old_border(change.value).unwrap_or_default(),
            0x702D => page.borders.bottom = old_border(change.value).unwrap_or_default(),
            0x702E => page.borders.right = old_border(change.value).unwrap_or_default(),
            0xD234 => page.borders.top = border(change.value).unwrap_or_default(),
            0xD235 => page.borders.left = border(change.value).unwrap_or_default(),
            0xD236 => page.borders.bottom = border(change.value).unwrap_or_default(),
            0xD237 => page.borders.right = border(change.value).unwrap_or_default(),
            _ => {}
        }
    }
    section.number = counts_anew.then_some(first);
    Section { page, ..section }
}
