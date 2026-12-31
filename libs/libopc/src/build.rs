// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Writing a package.

use crate::{names, package, xml, Error, Limits, Package, Relationship};
use alloc::{collections::BTreeMap, format, string::String, vec, vec::Vec};
use libzip::zip::{ZipReader, ZipWriter};

const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006/relationships/metadata/";
const RELATIONSHIPS: &str = "application/vnd.openxmlformats-package.relationships+xml";

enum Content {
    New(Vec<u8>),
    /// An archive with one packed entry
    Kept(ZipReader),
}

struct Part {
    kind: String,
    content: Content,
}

/// Collects parts and writes them as one file. The order of calls does not matter.
pub struct Builder {
    /// Set for OpenDocument
    mimetype: Option<String>,
    version: String,
    parts: BTreeMap<String, Part>,
    /// Names of parts in small letters, for which Office Open XML makes no difference
    small: BTreeMap<String, String>,
    folders: BTreeMap<String, String>,
    links: BTreeMap<String, Vec<Relationship>>,
    /// The last number of an id for each part with new links
    numbers: BTreeMap<String, u64>,
}

impl Builder {
    /// An Office Open XML package.
    pub fn opc() -> Builder {
        Builder { mimetype: None, version: String::new(), parts: BTreeMap::new(), small: BTreeMap::new(), folders: BTreeMap::new(), links: BTreeMap::new(), numbers: BTreeMap::new() }
    }

    /// An OpenDocument package. It has no relationships. `version` must be the
    /// `office:version` of its parts, or LibreOffice calls the file damaged.
    pub fn odf(mimetype: &str, version: &str) -> Builder {
        Builder { mimetype: Some(mimetype.into()), version: version.into(), ..Builder::opc() }
    }

    pub fn has(&self, name: &str) -> bool {
        self.known(name).is_some()
    }

    /// The name under which a part is there.
    fn known(&self, name: &str) -> Option<&str> {
        let same = self.parts.get_key_value(name).map(|(name, _)| name);
        let small = || self.small.get(&name.to_ascii_lowercase()).filter(|_| self.mimetype.is_none());
        same.or_else(small).map(String::as_str)
    }

    fn put(&mut self, name: &str, part: Part) {
        self.small.insert(name.to_ascii_lowercase(), name.into());
        self.parts.insert(name.into(), part);
    }

    /// Adds a part. It takes the place of one of the same name, also of a kept one
    /// and its relationships.
    pub fn add(&mut self, name: &str, content_type: &str, bytes: Vec<u8>) {
        if let Some(known) = self.known(name).map(String::from) {
            if let Some(Part { content: Content::Kept(_), .. }) = self.parts.remove(&known) {
                self.links.remove(&known);
                self.numbers.remove(&known);
            }
        }
        self.put(name, Part { kind: content_type.into(), content: Content::New(bytes) });
    }

    /// Changes the content of a kept part. Its type and its relationships stay.
    /// Returns false if there is no such part.
    pub fn replace(&mut self, name: &str, bytes: Vec<u8>) -> bool {
        self.parts.get_mut(name).map(|part| part.content = Content::New(bytes)).is_some()
    }

    /// Links `part` ("" for the package) to another part and returns the new id.
    /// `kind` is the last word of the type, such as "styles", or a full address.
    pub fn relate(&mut self, part: &str, kind: &str, target: &str) -> String {
        self.link(part, kind, target, false)
    }

    /// Links `part` to an address outside the file.
    pub fn relate_external(&mut self, part: &str, kind: &str, address: &str) -> String {
        self.link(part, kind, address, true)
    }

    fn link(&mut self, part: &str, kind: &str, target: &str, external: bool) -> String {
        debug_assert!(self.mimetype.is_none(), "OpenDocument has no relationships");
        let uri = match kind {
            _ if kind.contains(':') => kind.into(),
            "core-properties" | "thumbnail" => format!("{PACKAGE}{kind}"),
            _ => format!("{OFFICE}{kind}"),
        };
        let links = self.links.entry(part.into()).or_default();
        // Above all numbers of a kept part. Going through them for each link would take
        // very long with thousands.
        let last = self.numbers.entry(part.into()).or_insert_with(|| {
            let numbers = links.iter().filter_map(|link| link.id.strip_prefix("rId")?.parse().ok());
            numbers.filter(|number| *number < 1 << 32).max().unwrap_or(0)
        });
        *last += 1;
        let id = format!("rId{last}");
        links.push(Relationship { id: id.clone(), kind: String::new(), uri, target: target.into(), external });
        id
    }

    /// Takes over a part of another package as it is, with its type, its
    /// relationships and the parts these lead to. Parts that are already here stay.
    /// The caller links to it with [`Builder::relate`].
    pub fn keep(&mut self, from: &Package, name: &str) -> Result<(), Error> {
        let mut open = vec![String::from(name)];
        while let Some(name) = open.pop() {
            if self.has(&name) {
                continue;
            }
            self.keep_one(from, &name)?;
            let links = if self.mimetype.is_none() { from.relationships(&name)? } else { Vec::new() };
            open.extend(links.iter().filter(|l| !l.external && from.has(&l.target)).map(|l| l.target.clone()));
            if !links.is_empty() {
                self.numbers.remove(&name);
                self.links.insert(name, links);
            }
        }
        Ok(())
    }

    /// Takes over a folder of an OpenDocument package, such as "Object 1/".
    pub fn keep_folder(&mut self, from: &Package, folder: &str) -> Result<(), Error> {
        for name in from.names().filter(|n| n.starts_with(folder)) {
            if !self.has(name) {
                self.keep_one(from, name)?;
            }
        }
        if let Some(kind) = from.content_type(folder) {
            self.folders.insert(folder.into(), kind.into());
        }
        Ok(())
    }

    /// Names the kind of a folder such as "Object 1/", which is a document of its own in OpenDocument.
    pub fn folder(&mut self, folder: &str, kind: &str) {
        self.folders.insert(folder.into(), kind.into());
    }

    fn keep_one(&mut self, from: &Package, name: &str) -> Result<(), Error> {
        let index = from.index(name).ok_or(Error::Missing)?;
        let mut one = ZipWriter::new();
        if !one.add_packed(&from.zip, index) {
            return Err(Error::Damaged);
        }
        let content = Content::Kept(ZipReader::parse(one.finish()).ok_or(Error::Damaged)?);
        let kind = from.content_type(name).unwrap_or("application/octet-stream").into();
        self.put(name, Part { kind, content });
        Ok(())
    }

    pub fn finish(self) -> Result<Vec<u8>, Error> {
        let mut own = Vec::new();
        if self.mimetype.is_some() {
            own.push((String::from(package::MANIFEST), self.manifest()));
        } else {
            own.push((String::from(package::TYPES), self.types()));
            own.extend(self.links.iter().map(|(part, links)| (names::relationships(part), relationships(part, links))));
        }
        self.check_size(&own)?;

        let mut zip = ZipWriter::new();
        if let Some(mimetype) = &self.mimetype {
            // First and not packed, so that the type is at a fixed place in the file.
            zip.add("mimetype", mimetype.as_bytes(), false);
        }
        for (name, bytes) in &own {
            zip.add(name, bytes, true);
        }
        for (name, part) in &self.parts {
            match &part.content {
                Content::New(bytes) => zip.add(name, bytes, !is_packed(name)),
                Content::Kept(one) => {
                    zip.add_packed(one, 0);
                }
            }
        }
        Ok(zip.finish())
    }

    /// ZIP without its 64-bit extension has room for 4 GiB and 65534 parts.
    fn check_size(&self, own: &[(String, Vec<u8>)]) -> Result<(), Error> {
        let parts = self.parts.iter().map(|(name, part)| match &part.content {
            Content::New(bytes) => (name, bytes.len()),
            Content::Kept(one) => (name, one.data.len()),
        });
        // A file that nobody can open again would be lost work.
        let (limits, mut unpacked) = (Limits::default(), 0u64);
        for part in self.parts.values() {
            let bytes = match &part.content {
                Content::New(bytes) => bytes.len(),
                Content::Kept(one) => one.entries.iter().map(|entry| entry.uncompressed_size as usize).sum(),
            };
            unpacked += bytes as u64;
            if bytes > limits.part || unpacked > limits.total {
                return Err(Error::TooLarge);
            }
        }
        let (mut size, mut count) = (1000u64, 1usize);
        for (name, bytes) in parts.chain(own.iter().map(|(name, bytes)| (name, bytes.len()))) {
            size += (bytes + 2 * name.len() + 128) as u64;
            count += 1;
            if name.len() > 0xFFFF {
                return Err(Error::TooLarge);
            }
        }
        if size > u64::from(u32::MAX) || count > 0xFFFE { Err(Error::TooLarge) } else { Ok(()) }
    }

    fn types(&self) -> Vec<u8> {
        let mut out = xml::Writer::new();
        out.start("Types");
        out.attr("xmlns", "http://schemas.openxmlformats.org/package/2006/content-types");
        for (end, kind) in [("rels", RELATIONSHIPS), ("xml", "application/xml")] {
            out.start("Default");
            out.attr("Extension", end);
            out.attr("ContentType", kind);
            out.end();
        }
        for (name, part) in &self.parts {
            out.start("Override");
            out.attr("PartName", &format!("/{name}"));
            out.attr("ContentType", &part.kind);
            out.end();
        }
        out.finish()
    }

    fn manifest(&self) -> Vec<u8> {
        let mut out = xml::Writer::new();
        out.start("manifest:manifest");
        out.attr("xmlns:manifest", "urn:oasis:names:tc:opendocument:xmlns:manifest:1.0");
        out.attr("manifest:version", &self.version);
        let parts = self.parts.iter().map(|(name, part)| (name.as_str(), part.kind.as_str()));
        let folders = self.folders.iter().map(|(name, kind)| (name.as_str(), kind.as_str()));
        for (name, kind) in self.mimetype.as_deref().map(|kind| ("/", kind)).into_iter().chain(folders).chain(parts) {
            out.start("manifest:file-entry");
            out.attr("manifest:full-path", name);
            if name == "/" {
                out.attr("manifest:version", &self.version);
            }
            out.attr("manifest:media-type", kind);
            out.end();
        }
        out.finish()
    }
}

/// Pictures that packing again would not make smaller.
fn is_packed(name: &str) -> bool {
    let end = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    matches!(end.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "xlsx" | "docx" | "mp4")
}

fn relationships(part: &str, links: &[Relationship]) -> Vec<u8> {
    let mut out = xml::Writer::new();
    out.start("Relationships");
    out.attr("xmlns", "http://schemas.openxmlformats.org/package/2006/relationships");
    for link in links {
        out.start("Relationship");
        out.attr("Id", &link.id);
        out.attr("Type", &link.uri);
        if link.external || link.target.starts_with('#') {
            out.attr("Target", &link.target);
        } else {
            out.attr("Target", &names::relative(part, &link.target));
        }
        if link.external {
            out.attr("TargetMode", "External");
        }
        out.end();
    }
    out.finish()
}
