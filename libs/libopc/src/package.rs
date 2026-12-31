// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Reading a package.

use crate::{names, xml, Error, Limits};
use alloc::{collections::BTreeMap, string::String, vec::Vec};
use libzip::zip::ZipReader;

const NAMES: &[(&str, &str)] = &[
    ("t", "http://schemas.openxmlformats.org/package/2006/content-types"),
    ("r", "http://schemas.openxmlformats.org/package/2006/relationships"),
    ("m", "urn:oasis:names:tc:opendocument:xmlns:manifest:1.0"),
];
pub(crate) const TYPES: &str = "[Content_Types].xml";
pub(crate) const MANIFEST: &str = "META-INF/manifest.xml";
const MOST_RELATIONSHIPS: usize = 100_000;

/// A link from one part to another one or to an address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Relationship {
    pub id: String,
    /// Last word of `uri`, such as "styles". The same for both variants of the standard.
    pub kind: String,
    pub uri: String,
    /// Name of a part, or an address when `external`
    pub target: String,
    pub external: bool,
}

pub struct Package {
    pub(crate) zip: ZipReader,
    parts: BTreeMap<String, usize>,
    /// Names in small letters: Office does not tell them apart by case
    small: BTreeMap<String, usize>,
    /// By file extension in small letters
    defaults: BTreeMap<String, String>,
    types: BTreeMap<String, String>,
    version: Option<String>,
    limits: Limits,
}

impl Package {
    pub fn open(bytes: Vec<u8>, limits: &Limits) -> Result<Package, Error> {
        if !bytes.starts_with(b"PK") {
            return Err(Error::NotAPackage);
        }
        let zip = ZipReader::parse(bytes).ok_or(Error::Damaged)?;
        // A part that is missing without a word would be gone after the next saving.
        if !zip.is_whole() {
            return Err(Error::Damaged);
        }
        let (mut parts, mut small) = (BTreeMap::new(), BTreeMap::new());
        let mut total = 0u64;
        if zip.entries.len() > limits.parts {
            return Err(Error::TooLarge);
        }
        for (index, entry) in zip.entries.iter().enumerate() {
            let name = entry.name.trim_start_matches('/');
            if name.is_empty() || name.ends_with('/') {
                continue;
            }
            if zip.is_encrypted(index) {
                return Err(Error::Encrypted);
            }
            total += u64::from(entry.uncompressed_size);
            if entry.uncompressed_size as usize > limits.part || total > limits.total {
                return Err(Error::TooLarge);
            }
            // Two parts of one name: programs would disagree about the content.
            if parts.insert(String::from(name), index).is_some() {
                return Err(Error::Damaged);
            }
            small.entry(name.to_ascii_lowercase()).or_insert(index);
        }
        let mut package =
            Package { zip, parts, small, defaults: BTreeMap::new(), types: BTreeMap::new(), version: None, limits: *limits };
        if package.has(TYPES) {
            package.read_types()?;
        } else if package.has(MANIFEST) {
            package.read_manifest()?;
        }
        Ok(package)
    }

    fn read_types(&mut self) -> Result<(), Error> {
        let bytes = self.read(TYPES)?;
        let text = xml::decode(&bytes)?;
        let mut reader = xml::Reader::new(&text, NAMES);
        loop {
            match reader.next()? {
                xml::Event::Start(tag) => {
                    let Some(kind) = tag.attr("", "ContentType") else { continue };
                    if let (("t", "Default"), Some(end)) = (tag.key(), tag.attr("", "Extension")) {
                        self.defaults.insert(end.to_ascii_lowercase(), kind.into());
                    } else if let (("t", "Override"), Some(name)) = (tag.key(), tag.attr("", "PartName")) {
                        self.types.insert(name.trim_start_matches('/').to_ascii_lowercase(), kind.into());
                    }
                }
                xml::Event::Eof => return Ok(()),
                _ => {}
            }
        }
    }

    fn read_manifest(&mut self) -> Result<(), Error> {
        let bytes = self.read(MANIFEST)?;
        let text = xml::decode(&bytes)?;
        let mut reader = xml::Reader::new(&text, NAMES);
        loop {
            match reader.next()? {
                xml::Event::Start(tag) => match tag.key() {
                    ("m", "manifest") => self.version = tag.attr("m", "version").map(String::from),
                    ("m", "encryption-data") => return Err(Error::Encrypted),
                    ("m", "file-entry") => {
                        if let (Some(name), Some(kind)) = (tag.attr("m", "full-path"), tag.attr("m", "media-type")) {
                            self.types.insert(name.to_ascii_lowercase(), kind.into());
                        }
                    }
                    _ => {}
                },
                xml::Event::Eof => return Ok(()),
                _ => {}
            }
        }
    }

    pub(crate) fn index(&self, name: &str) -> Option<usize> {
        let name = name.trim_start_matches('/');
        self.parts.get(name).or_else(|| self.small.get(&name.to_ascii_lowercase())).copied()
    }

    /// All parts, without folders.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.parts.keys().map(String::as_str)
    }

    pub fn has(&self, name: &str) -> bool {
        self.index(name).is_some()
    }

    /// Unpacked size of a part as the file states it.
    pub fn size(&self, name: &str) -> Option<usize> {
        self.index(name).map(|index| self.zip.entries[index].uncompressed_size as usize)
    }

    pub fn read(&self, name: &str) -> Result<Vec<u8>, Error> {
        let index = self.index(name).ok_or(Error::Missing)?;
        // `open` checked the stated size, so a part may not be larger than that.
        let size = self.zip.entries[index].uncompressed_size as usize;
        let bytes = self.zip.extract_with_limit(index, size.min(self.limits.part)).ok_or(Error::Damaged)?;
        if bytes.len() == size { Ok(bytes) } else { Err(Error::Damaged) }
    }

    /// The type of a part. In OpenDocument also of a folder such as "Object 1/".
    pub fn content_type(&self, name: &str) -> Option<&str> {
        // "/" is the OpenDocument file itself.
        let name = if name == "/" { name } else { name.trim_start_matches('/') }.to_ascii_lowercase();
        let end = || self.defaults.get(name.rsplit_once('.')?.1);
        self.types.get(&name).or_else(end).map(String::as_str)
    }

    /// What an OpenDocument file says it is, such as `application/vnd.oasis.opendocument.text`.
    pub fn mimetype(&self) -> Option<String> {
        let bytes = self.read("mimetype").ok().filter(|b| b.len() < 256)?;
        Some(core::str::from_utf8(&bytes).ok()?.trim().into())
    }

    /// The version of the OpenDocument standard that the file states, such as "1.3".
    pub fn version(&self) -> Option<&str> {
        self.version.as_deref()
    }

    /// Links of a part, or of the package itself for "". None at all is no error.
    pub fn relationships(&self, part: &str) -> Result<Vec<Relationship>, Error> {
        let mut found = Vec::new();
        let bytes = match self.read(&names::relationships(part.trim_start_matches('/'))) {
            Err(Error::Missing) => return Ok(found),
            bytes => bytes?,
        };
        let text = xml::decode(&bytes)?;
        let mut reader = xml::Reader::new(&text, NAMES);
        loop {
            match reader.next()? {
                xml::Event::Start(tag) if tag.key() == ("r", "Relationship") => {
                    let (Some(id), Some(uri), Some(target)) = (tag.attr("", "Id"), tag.attr("", "Type"), tag.attr("", "Target"))
                    else {
                        return Err(Error::Damaged);
                    };
                    if found.len() == MOST_RELATIONSHIPS {
                        return Err(Error::TooLarge);
                    }
                    let external = tag.attr("", "TargetMode") == Some("External");
                    found.push(Relationship {
                        id: id.into(),
                        kind: uri.rsplit('/').next().unwrap_or(uri).into(),
                        uri: uri.into(),
                        // A place in the same part, such as "#Sheet2!A1", is no part name.
                        target: if external || target.starts_with('#') { target.into() } else { names::resolve(part, target) },
                        external,
                    });
                }
                xml::Event::Eof => return Ok(found),
                _ => {}
            }
        }
    }

    /// The part that a relationship of this kind leads to, such as ("", "officeDocument").
    pub fn related(&self, part: &str, kind: &str) -> Result<Option<String>, Error> {
        Ok(self.relationships(part)?.into_iter().find(|r| r.kind == kind && !r.external).map(|r| r.target))
    }
}
