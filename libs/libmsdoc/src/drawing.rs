// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Pictures: those in the line stand in the data stream, those with text around them
//! in the drawings of the file (MS-ODRAW).

use crate::bytes::{from_units, i16_at, u16_at, u32_at, u8_at};
use crate::file::{part, File};
use crate::letters::colour;
use alloc::{collections::BTreeMap, string::String, vec::Vec};
use libdocument::length::{bounded, part as share, twips, LARGEST, TWIP};
use libdocument::{Colour, Float, From, Length, Picture, Spot, Wrap};

const MOST_DEPTH: usize = 16;

struct Record<'a> {
    kind: u16,
    /// A number whose meaning depends on the kind
    instance: u16,
    body: &'a [u8],
}

fn records(mut bytes: &[u8]) -> impl Iterator<Item = Record<'_>> {
    core::iter::from_fn(move || {
        let (head, kind, size) = (u16_at(bytes, 0)?, u16_at(bytes, 2)?, u32_at(bytes, 4)? as usize);
        let rest = &bytes[8..];
        let body = &rest[..size.min(rest.len())];
        bytes = &rest[body.len()..];
        Some(Record { kind, instance: head >> 4, body })
    })
}

/// What is known of a shape
#[derive(Clone, Debug, Default)]
pub struct Shape {
    /// Number of its picture, from 1
    picture: Option<u32>,
    crop: [i32; 4],
    about: String,
    gaps: [Option<Length>; 4],
    /// Kind of place and what it counts from, across and down
    places: [(u32, Option<u32>); 2],
    /// It stands for the ground of the pages
    is_ground: bool,
    fill: Option<Colour>,
}

impl Shape {
    fn properties(&mut self, record: &Record) {
        let count = usize::from(record.instance);
        let mut more = record.body.get(6 * count..).unwrap_or(&[]);
        for entry in record.body.chunks_exact(6).take(count) {
            let (Some(id), Some(value)) = (u16_at(entry, 0), u32_at(entry, 2)) else { return };
            let extra = if id & 0x8000 != 0 { more.split_at_checked(value as usize) } else { None };
            more = extra.map_or(more, |(_, rest)| rest);
            let part = (i64::from(value as i32) * 1000 / 65536).clamp(-1000, 1000) as i32;
            match id & 0x3FFF {
                0x100 => self.crop[1] = part,
                0x101 => self.crop[3] = part,
                0x102 => self.crop[0] = part,
                0x103 => self.crop[2] = part,
                0x104 => self.picture = Some(value),
                0x381 => {
                    let text = extra.map_or(&[][..], |(text, _)| text);
                    self.about = from_units(&text.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect::<Vec<_>>());
                }
                // Of the other kinds, such as patterns, only the first colour is here.
                0x181 if value >> 24 == 0 => self.fill = Some(colour(value)),
                0x384..=0x387 => self.gaps[usize::from((id & 0x3FFF) - 0x384)] = Some(i64::from(value).min(LARGEST)),
                0x38F => self.places[0].0 = value,
                0x390 => self.places[0].1 = Some(value),
                0x391 => self.places[1].0 = value,
                0x392 => self.places[1].1 = Some(value),
                _ => {}
            }
        }
    }

    fn read(bytes: &[u8]) -> (Option<u32>, Shape) {
        let (mut id, mut shape) = (None, Shape::default());
        for record in records(bytes) {
            match record.kind {
                0xF00A => {
                    id = u32_at(record.body, 0);
                    shape.is_ground = u32_at(record.body, 4).unwrap_or(0) & 0x400 != 0;
                }
                0xF00B | 0xF122 => shape.properties(&record),
                _ => {}
            }
        }
        (id, shape)
    }
}

/// The drawings of the file: shapes by their number
#[derive(Default)]
pub struct Drawings<'a> {
    pictures: Vec<&'a [u8]>,
    shapes: BTreeMap<u32, Shape>,
    /// Colour of the pages
    pub ground: Colour,
}

pub struct Found<'a> {
    pub picture: Picture,
    pub media: Packed<'a>,
}

/// The file with a picture, which is unpacked only if it is needed
#[derive(Clone, Copy)]
pub enum Packed<'a> {
    /// It is not in here.
    Missing,
    /// A metafile as it is
    Plain(&'a [u8]),
    /// The record at the start
    Record(&'a [u8]),
}

impl Packed<'_> {
    /// Kind and bytes of the file. What it costs is taken from `budget`, also if the
    /// picture turns out to be broken.
    pub fn unpack(self, budget: &mut usize) -> Option<(String, Vec<u8>)> {
        match self {
            Packed::Missing => None,
            Packed::Plain(bytes) => {
                *budget = budget.checked_sub(bytes.len())?;
                Some(("wmf".into(), bytes.to_vec()))
            }
            Packed::Record(bytes) => unpack(bytes, budget),
        }
    }
}

impl<'a> Drawings<'a> {
    pub fn read(file: &'a File) -> Drawings<'a> {
        let mut all = Drawings::default();
        let mut bytes = file.part(part::DRAWINGS);
        let mut first = true;
        // Each drawing has a byte before it that says whether it is for headers.
        while let Some(record) = records(bytes).next() {
            let size = 8 + record.body.len();
            if first {
                let stores = records(record.body).filter(|record| record.kind == 0xF001);
                all.pictures = stores.flat_map(|store| records(store.body)).map(|entry| entry_picture(&entry, &file.main)).collect();
            } else {
                all.container(record.body, 0);
            }
            first = false;
            bytes = bytes.get(size + 1..).unwrap_or(&[]);
        }
        all
    }

    fn container(&mut self, bytes: &[u8], depth: usize) {
        for record in records(bytes).filter(|_| depth < MOST_DEPTH) {
            match record.kind {
                0xF003 => self.container(record.body, depth + 1),
                0xF004 => {
                    if let (Some(id), shape) = Shape::read(record.body) {
                        if shape.is_ground {
                            self.ground = shape.fill.filter(|fill| *fill != Colour::Rgb(0xFFFFFF)).unwrap_or_default();
                        }
                        self.shapes.insert(id, shape);
                    }
                }
                _ => {}
            }
        }
    }

    /// The picture that stands at an anchor (an FSPA). `None` for another shape.
    pub fn at(&self, anchor: &[u8]) -> Option<Found<'a>> {
        let shape = self.shapes.get(&u32_at(anchor, 0)?)?;
        let number = shape.picture? as usize;
        let edge = |n: usize| u32_at(anchor, 4 + 4 * n).map(|at| bounded(i64::from(at as i32), TWIP));
        let [left, top, right, bottom] = [edge(0)?, edge(1)?, edge(2)?, edge(3)?];
        let flags = u16_at(anchor, 20)?;
        let from = |own: Option<u32>, usual: u16| match own.unwrap_or(usual.into()) {
            0 => From::Margin,
            1 => From::Page,
            _ => From::Text,
        };
        let spot = |kind: u32, at: Length| match kind {
            1 | 4 => Spot::Start,
            2 => Spot::Centre,
            3 | 5 => Spot::End,
            _ => Spot::At(at),
        };
        let [across, down] = shape.places;
        let gap = [114_300, 0, 114_300, 0];
        let float = Float {
            across: (from(across.1, flags >> 1 & 3), spot(across.0, left)),
            down: (from(down.1, flags >> 3 & 3), spot(down.0, top)),
            wrap: match flags >> 5 & 15 {
                1 => Wrap::Between,
                3 if flags & 0x4000 != 0 => Wrap::Behind,
                3 => Wrap::InFront,
                _ => Wrap::Around,
            },
            gaps: core::array::from_fn(|n| shape.gaps[n].unwrap_or(gap[n])),
        };
        let picture = Picture {
            width: (right - left).max(0),
            height: (bottom - top).max(0),
            crop: shape.crop,
            float: Some(float),
            about: shape.about.clone(),
            ..Default::default()
        };
        let media = number.checked_sub(1).and_then(|n| self.pictures.get(n)).map_or(Packed::Missing, |bytes| Packed::Record(bytes));
        Some(Found { picture, media })
    }
}

/// The record with the picture itself, from an entry of the store
fn entry_picture<'a>(entry: &Record<'a>, main: &'a [u8]) -> &'a [u8] {
    if entry.kind != 0xF007 {
        return &[];
    }
    let name = u8_at(entry.body, 33).map_or(0, usize::from);
    let inside = entry.body.get(36 + name..).unwrap_or(&[]);
    if inside.len() > 8 {
        return inside;
    }
    // Usually it stands in the main stream.
    let at = u32_at(entry.body, 28).filter(|at| *at != u32::MAX && *at != 0);
    at.and_then(|at| main.get(at as usize..)).unwrap_or(&[])
}

/// Kind and bytes of the picture in the record at the start of `bytes`
fn unpack(bytes: &[u8], budget: &mut usize) -> Option<(String, Vec<u8>)> {
    let record = records(bytes).next()?;
    *budget = budget.checked_sub(record.body.len())?;
    // An odd number has a second sum of the picture before it.
    let sums = if record.instance & 1 != 0 { 32 } else { 16 };
    let rest = record.body.get(sums..)?;
    let (kind, data) = match record.kind {
        0xF01A..=0xF01C => {
            let packed = rest.get(34..)?;
            let data = if rest[32] == 0 {
                let size = u32_at(rest, 0)? as usize;
                *budget = budget.checked_sub(size)?;
                libzip::zlib::zlib_decompress_with_limit(packed, size)?
            } else {
                packed.to_vec()
            };
            (["emf", "wmf", "pict"][usize::from(record.kind - 0xF01A)], data)
        }
        0xF01D | 0xF02A => ("jpeg", rest.get(1..)?.to_vec()),
        0xF01E => ("png", rest.get(1..)?.to_vec()),
        0xF01F => ("bmp", bitmap(rest.get(1..)?)?),
        0xF029 => ("tiff", rest.get(1..)?.to_vec()),
        _ => return None,
    };
    let kind = match libdocx::office::picture_kind("", &data) {
        found if found.is_empty() => kind.into(),
        found => found,
    };
    Some((kind, data))
}

/// A bitmap without the head of its file gets one.
fn bitmap(data: &[u8]) -> Option<Vec<u8>> {
    if data.starts_with(b"BM") {
        return Some(data.to_vec());
    }
    let head = u32_at(data, 0)?;
    let (depth, packing, used) = if head == 12 { (u16_at(data, 10)?, 0, 0) } else { (u16_at(data, 14)?, u32_at(data, 16)?, u32_at(data, 32)?) };
    let colours = if used == 0 && depth <= 8 { 1 << depth } else { used.min(256) };
    let masks = if packing == 3 && head == 40 { 12 } else { 0 };
    let start = 14u32.checked_add(head)?.checked_add(colours * if head == 12 { 3 } else { 4 } + masks)?;
    let mut all = b"BM".to_vec();
    all.extend((data.len() as u32).checked_add(14)?.to_le_bytes());
    all.extend([0; 4]);
    all.extend(start.to_le_bytes());
    all.extend(data);
    Some(all)
}

/// The picture at a place of the data stream (a PICF). `None` for another shape.
pub fn in_line<'a>(data: &'a [u8], at: u32, budget: &mut usize) -> Option<Found<'a>> {
    let all = data.get(at as usize..)?;
    let all = all.get(..u32_at(all, 0)? as usize)?;
    // Many places may lie in the same records.
    *budget = budget.checked_sub(all.len())?;
    let mut start = usize::from(u16_at(all, 4)?);
    let kind = i16_at(all, 6)?;
    let size = |goal: usize, scale: usize| {
        let goal = twips(i16_at(all, goal)?.into());
        Some(share(goal, u16_at(all, scale)?.into(), 1000).clamp(0, LARGEST))
    };
    let mut picture = Picture { width: size(28, 32)?, height: size(30, 34)?, ..Default::default() };
    if kind != 0x64 && kind != 0x66 {
        let media = all.get(start..).filter(|rest| !rest.is_empty()).map_or(Packed::Missing, Packed::Plain);
        return Some(Found { picture, media });
    }
    if kind == 0x66 {
        start += 1 + usize::from(u8_at(all, start)?);
    }
    let mut inside = all.get(start..)?;
    let shape = records(inside).next().filter(|record| record.kind == 0xF004)?;
    inside = &inside[8 + shape.body.len()..];
    let (_, shape) = Shape::read(shape.body);
    let mut stored = Vec::new();
    while let Some(record) = records(inside).next() {
        stored.push(if record.kind == 0xF007 { entry_picture(&record, &[]) } else { inside });
        inside = &inside[8 + record.body.len()..];
    }
    let number = shape.picture? as usize;
    let bytes = number.checked_sub(1).and_then(|n| stored.get(n)).or(stored.first());
    (picture.crop, picture.about) = (shape.crop, shape.about);
    Some(Found { picture, media: bytes.map_or(Packed::Missing, |bytes| Packed::Record(bytes)) })
}
