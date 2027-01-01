// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Tables that anyCal edits. The document holds the workbook and a picture of its cells,
//! anyCal gets them as files and hands them back, see docs/anycal.md.

use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::{t, tf};
use anyos_std::process::{self, PendingLaunch};
use anyos_std::{debug, fs, sys};
use libdocument::layout::Address;
use libdocument::length::{part, Length, INCH};
use libdocument::{Block, Embedded, Object, Picture};
use libpages::Reaction;

use crate::{app, dialogs, HOST};

const PROGRAM: &str = "/Applications/anyCal.app";
/// Bytes of a workbook and of its picture.
const LARGEST: u32 = 64 << 20;
/// Milliseconds between two looks for a table that was saved.
const PAUSE: u32 = 300;
const ENDINGS: [&str; 5] = ["xlsx", "view", "png", "part", "part.new"];

enum Program {
    Starts(PendingLaunch),
    Runs(u32),
}

/// A table that is open in anyCal.
struct Open {
    program: Program,
    /// Its files without their ending.
    stem: String,
    /// The workbooks that the document had, the newest one last, since Undo brings back older
    /// ones. None for a table that is not in it yet.
    data: Vec<Rc<Vec<u8>>>,
    /// The document does not have what was saved last.
    lost: bool,
    /// Where it stood last.
    place: Option<(Address, usize)>,
}

#[derive(Default)]
pub struct Tables {
    open: Vec<Open>,
    made: u32,
    looked: u32,
}

impl Tables {
    pub fn is_open(&self) -> bool {
        !self.open.is_empty()
    }

    /// Takes over what was saved, and forgets what was closed.
    pub fn tick(&mut self) {
        let now = sys::uptime_ms();
        if self.open.is_empty() || now.wrapping_sub(self.looked) < PAUSE {
            return;
        }
        self.looked = now;
        // Messages wait until the list is complete again.
        let mut failed = None;
        self.open.retain_mut(|open| {
            if let Program::Starts(launch) = &open.program {
                match launch.poll() {
                    None => return true,
                    Some(0 | u32::MAX) => {
                        failed = Some(String::from(t("anyCal could not be started.")));
                        open.clean();
                        return false;
                    }
                    Some(tid) => open.program = Program::Runs(tid),
                }
            }
            // It may save and end between the two looks.
            let runs = matches!(open.program, Program::Runs(tid) if runs(tid));
            if let Some(whole) = open.take_over() {
                open.lost = !whole;
                if !whole {
                    failed = Some(t("The table could not be taken over from anyCal.").into());
                }
            }
            if !runs && open.lost {
                failed = Some(tf("The table could not be taken over from anyCal. It is in {}.", &[&open.keep()]));
            } else if !runs {
                open.clean();
            }
            runs
        });
        if let Some(text) = failed {
            dialogs::complain(&text);
        }
    }
}

fn runs(tid: u32) -> bool {
    let mut info = debug::ThreadInfoEx::default();
    // 3: it has ended.
    debug::thread_info_ex(tid, &mut info) && info.state != 3
}

/// Opens the chosen table, or a new one.
pub fn edit(new: bool) {
    let a = app();
    let chosen = a.text.chosen.clone().filter(|_| !new);
    let table = chosen.as_ref().and_then(|(address, at)| embedded(a.text.editor.paragraph(address)?.object_at(*at)?).cloned());
    if !new && table.is_none() {
        return;
    }
    if table.as_ref().is_some_and(|t| a.tables.open.iter().any(|o| o.data.iter().any(|d| Rc::ptr_eq(d, &t.data)))) {
        return dialogs::complain(t("This table is already open in anyCal."));
    }
    let Some(folder) = anyos_std::user_dirs::private_temp() else {
        return dialogs::complain(t("anyCal could not be started."));
    };
    a.tables.made += 1;
    let stem = format!("{folder}/anypage-{}-{}", process::getpid(), a.tables.made);
    let mut open = Open { program: Program::Runs(0), stem, data: table.iter().map(|t| t.data.clone()).collect(), lost: false, place: chosen };
    // Of an earlier program with the same number.
    open.clean();
    let written = table.as_ref().map_or(Ok(()), |table| {
        fs::write_bytes(&open.file("xlsx"), &table.data)?;
        if table.part.is_empty() { Ok(()) } else { fs::write_bytes(&open.file("view"), table.part.as_bytes()) }
    });
    if let Err(error) = written {
        open.clean();
        return dialogs::complain(t(error.save_message()));
    }
    let Some(launch) = process::launch_app_async(PROGRAM, &format!("anyCal --embedded {}", open.file("xlsx"))) else {
        open.clean();
        return dialogs::complain(t("anyCal could not be started."));
    };
    open.program = Program::Starts(launch);
    a.tables.open.push(open);
}

pub fn embedded(object: &Object) -> Option<&Rc<Embedded>> {
    match object {
        Object::Embedded(table) if table.kind == "xlsx" && !table.data.is_empty() => Some(table),
        _ => None,
    }
}

/// The name of the cells, width and height.
fn about(text: &str) -> Option<(String, Length, Length)> {
    let mut lines = text.lines();
    let part = lines.next().filter(|l| !l.is_empty() && l.len() < 1024)?;
    let mut sizes = lines.next()?.split(' ').map(|n| n.parse::<Length>().ok().filter(|n| (1..=100 * INCH).contains(n)));
    Some((part.into(), sizes.next()??, sizes.next()??))
}

impl Open {
    fn file(&self, ending: &str) -> String {
        format!("{}.{ending}", self.stem)
    }

    fn clean(&self) {
        ENDINGS.iter().for_each(|ending| drop(fs::unlink(&self.file(ending))));
    }

    /// Puts the workbook where no later table takes its name, and returns its path.
    fn keep(&self) -> String {
        let (from, to) = (self.file("xlsx"), format!("{}-{}.xlsx", self.stem, sys::uptime_ms()));
        if fs::rename(&from, &to) == 0 {
            self.clean();
            return to;
        }
        from
    }

    /// None if nothing was saved, false for files that are not complete.
    fn take_over(&mut self) -> Option<bool> {
        let ready = self.file("part");
        let mut stat = [0u32; 7];
        if fs::stat(&ready, &mut stat) != 0 {
            return None;
        }
        let read = |ending: &str| {
            let (path, mut stat) = (self.file(ending), [0u32; 7]);
            if fs::stat(&path, &mut stat) != 0 || stat[1] > LARGEST {
                return None;
            }
            fs::read_to_vec(&path).ok()
        };
        // It goes before the others are read: if anyCal saves again in the meantime, it comes again.
        let about_it = read("part");
        fs::unlink(&ready);
        let found = (|| {
            let (part, width, height) = about(core::str::from_utf8(&about_it?).ok()?)?;
            let picture = read("png").filter(|p| matches!(libtypeset::decode::kind(p), Some(("png", ..))))?;
            Some((part, width, height, read("xlsx").filter(|d| d.starts_with(b"PK"))?, picture))
        })();
        let Some((name, width, height, data, picture)) = found else {
            return Some(false);
        };

        let a = app();
        let data = Rc::new(data);
        let media = a.text.editor.add_media("png", picture);
        let place = self.find();
        let old = place.as_ref().and_then(|(address, at)| embedded(a.text.editor.paragraph(address)?.object_at(*at)?).cloned());
        // A table that the user made larger or smaller here stays so.
        let usual = old.as_ref().filter(|o| !o.part.is_empty()).and_then(|o| {
            let image = a.text.editor.media(o.picture.media)?;
            let (_, wide, _) = libtypeset::decode::kind(&image.data)?;
            Some((o.picture.width, wide as Length * INCH / 192))
        });
        let (mut w, mut h) = match usual {
            Some((now, usual)) if usual > 0 && now > 0 && (now - usual).abs() > usual / 50 => (part(width, now, usual).max(1), part(height, now, usual).max(1)),
            _ => (width, height),
        };
        let widest = crate::commands::text_width();
        if w > widest {
            (w, h) = (widest, part(h, widest, w).max(1));
        }
        let highest = a.text.layout.pages.get(a.text.page).map_or(INCH * 6, |p| p.text.h * 9 / 10);
        if h > highest {
            (w, h) = (part(w, highest, h).max(1), highest);
        }
        let old_picture = old.as_ref().map_or_else(Picture::default, |o| o.picture.clone());
        let new = Object::Embedded(Rc::new(Embedded {
            kind: "xlsx".into(),
            data: data.clone(),
            source: None,
            part: name,
            picture: Picture { media, width: w, height: h, crop: [0; 4], kept: None, ..old_picture },
        }));
        self.data.push(data);
        match place {
            Some((address, at)) => {
                a.text.editor.change_object(&address, at, |object| *object = new);
                self.place = Some((address, at));
            }
            // A new one, or the user has deleted it in the meantime.
            None => {
                a.text.chosen = None;
                a.text.editor.insert_object(new);
                let caret = &a.text.editor.selection().caret;
                self.place = Some((caret.address.clone(), caret.at.saturating_sub(libdocument::text::OBJECT.len_utf8())));
            }
        }
        a.text.editor.pause();
        // The user looks at anyCal, so the pages stay where they are.
        let done = a.text.changed();
        HOST.react(Reaction { reveal: None, ..done });
        Some(true)
    }

    /// The table in the document, also after text before it has come or gone.
    fn find(&self) -> Option<(Address, usize)> {
        let editor = &app().text.editor;
        let is_it = |object: &Object| embedded(object).is_some_and(|e| self.data.iter().any(|d| Rc::ptr_eq(&e.data, d)));
        let last = self.place.as_ref().filter(|(address, at)| editor.paragraph(address).and_then(|p| p.object_at(*at)).is_some_and(is_it));
        if let Some(last) = last {
            return Some(last.clone());
        }
        let document = editor.document();
        search(&document.body, &|n| Address::body(n), &is_it).or_else(|| {
            document.stories.iter().enumerate().find_map(|(story, own)| {
                search(&own.blocks, &|n| Address { story: story + 1, path: Rc::new([n as u32]) }, &is_it)
            })
        })
    }
}

fn search(blocks: &[Block], name: &dyn Fn(usize) -> Address, is_it: &dyn Fn(&Object) -> bool) -> Option<(Address, usize)> {
    blocks.iter().enumerate().find_map(|(number, block)| match block {
        Block::Paragraph(paragraph) => {
            let objects = paragraph.text().match_indices(libdocument::text::OBJECT).map(|(at, _)| at);
            objects.zip(paragraph.objects()).find(|(_, object)| is_it(object)).map(|(at, _)| (name(number), at))
        }
        Block::Table(table) => table.rows.iter().enumerate().find_map(|(row, own)| {
            own.cells.iter().enumerate().find_map(|(cell, own)| search(&own.blocks, &|n| name(number).inside(row, cell, n), is_it))
        }),
        Block::Kept(_) => None,
    })
}
