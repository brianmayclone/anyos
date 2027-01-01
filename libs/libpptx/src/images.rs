// SPDX-License-Identifier: MIT
//! Package media lazily. Removing the last shape must remove its picture.
use crate::{drawing::number, ink};
use alloc::{
    collections::BTreeMap,
    format,
    string::{String, ToString},
};
use libopc::{
    xml::{Reader, Tag, Writer},
    Builder, Error,
};
use libslides::{Fill, Media};

pub struct Images<'a> {
    source: &'a [Media],
    paths: BTreeMap<usize, String>,
    bytes: u64,
}

impl<'a> Images<'a> {
    pub fn new(source: &'a [Media]) -> Self {
        Self { source, paths: BTreeMap::new(), bytes: 0 }
    }

    pub fn link(&mut self, b: &mut Builder, part: &str, id: usize) -> Result<String, Error> {
        if !self.paths.contains_key(&id) {
            let m = self.source.get(id).ok_or(Error::Missing)?;
            let ext = match m.kind.as_str() {
                "jpeg" | "jpg" => "jpeg",
                "png" => "png",
                "gif" => "gif",
                "bmp" => "bmp",
                "x-emf" | "emf" => "emf",
                "wmf" | "x-wmf" => "wmf",
                _ => return Err(Error::Damaged),
            };
            self.bytes += m.data.len() as u64;
            if m.data.len() > crate::parts::LIMITS.part || self.bytes > crate::parts::LIMITS.total {
                return Err(Error::TooLarge);
            }
            let path = format!("ppt/media/image{}.{ext}", self.paths.len() + 1);
            b.add(&path, &format!("image/{ext}"), (*m.data).clone());
            self.paths.insert(id, path);
        }
        Ok(b.relate(part, "image", &self.paths[&id]))
    }

    pub fn fill_link(&mut self, b: &mut Builder, part: &str, f: &Fill) -> Result<Option<String>, Error> {
        if let Fill::Picture { media, .. } = f {
            self.link(b, part, *media).map(Some)
        } else {
            Ok(None)
        }
    }
}

pub fn write(w: &mut Writer, f: &Fill, id: Option<&str>) {
    if let (Fill::Picture { crop, tile, .. }, Some(id)) = (f, id) {
        w.start("a:blipFill");
        w.empty("a:blip", &[("r:embed", id)]);
        w.start("a:srcRect");
        for (k, v) in ["l", "t", "r", "b"].into_iter().zip(crop) {
            w.attr(k, &v.to_string());
        }
        w.end();
        if *tile {
            w.empty("a:tile", &[]);
        } else {
            w.raw("<a:stretch><a:fillRect/></a:stretch>");
        }
        w.end();
    } else {
        ink::write(w, f);
    }
}

pub fn read(r: &mut Reader, t: &Tag, images: &BTreeMap<String, usize>) -> Result<Option<Fill>, Error> {
    if t.key() != ("a", "blipFill") {
        return ink::read(r, t);
    }
    let mut tile = false;
    let mut media = None;
    let mut crop = [0; 4];
    r.children::<Error>(|_, t| {
        match t.key() {
            ("a", "blip") => media = t.attr("r", "embed").and_then(|id| images.get(id).copied()),
            ("a", "srcRect") => crop = ["l", "t", "r", "b"].map(|k| number(&t, k)),
            ("a", "tile") => tile = true,
            _ => {}
        }
        Ok(())
    })?;
    Ok(media.map(|media| Fill::Picture { media, crop, tile }))
}
