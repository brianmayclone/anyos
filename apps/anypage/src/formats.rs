// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The formats of files that can be opened and saved.

use alloc::boxed::Box;
use alloc::vec::Vec;
use libdocument::{Document, Loss};

pub enum Refused {
    /// A file of another kind.
    Foreign,
    Damaged,
    TooLarge,
    /// Needs a password.
    Locked,
    /// Written by a program from before Word 97.
    TooOld,
    OldPages,
}

/// What a file has besides the document. Saved in the same format, it stays.
#[derive(Default)]
pub enum Origin {
    #[default]
    New,
    Docx(Box<libdocx::Origin>),
    Odt(Box<libodt::Origin>),
    Rtf(Box<librtfdoc::Origin>),
    Text(librtfdoc::plain::Origin),
}

pub struct Format {
    /// Endings of its files.
    pub endings: &'static [&'static str],
    /// The ending for saving. Without one the format is only read.
    pub saved: Option<&'static str>,
    /// In English.
    pub name: &'static str,
    pub looks_like: fn(&[u8]) -> bool,
    pub read: fn(&[u8]) -> Result<(Document, Origin), Refused>,
    pub write: fn(&Document, &Origin) -> Option<Vec<u8>>,
    /// What this format cannot hold.
    pub losses: fn(&Document) -> Vec<Loss>,
    /// Holds nothing but text.
    pub plain: bool,
    /// Its name in `libdocument::Kept`.
    pub key: &'static str,
}

/// The first one is offered for new documents. Text comes last, as it takes nearly every file.
pub static FORMATS: &[Format] = &[
    Format {
        endings: &["docx", "docm", "dotx", "dotm"],
        saved: Some("docx"),
        name: "Word document",
        looks_like: |data| data.starts_with(b"PK\x03\x04") || is_locked(data),
        read: read_docx,
        write: |document, origin| {
            let own = match origin {
                Origin::Docx(own) => Some(&**own),
                _ => None,
            };
            libdocx::write(document, own).ok()
        },
        losses: libdocx::losses,
        plain: false,
        key: libdocx::FORMAT,
    },
    Format {
        endings: &["odt"],
        saved: Some("odt"),
        name: "OpenDocument text",
        looks_like: |data| data.starts_with(b"PK\x03\x04"),
        read: |data| match libodt::read(data) {
            Ok((document, origin)) => Ok((document, Origin::Odt(Box::new(origin)))),
            Err(libodt::Error::NotADocument) => Err(Refused::Foreign),
            Err(libodt::Error::Package(error)) => Err(package(error)),
        },
        write: |document, origin| {
            let own = match origin {
                Origin::Odt(own) => Some(&**own),
                _ => None,
            };
            libodt::write(document, own).ok()
        },
        losses: libodt::losses,
        plain: false,
        key: libodt::FORMAT,
    },
    Format {
        endings: &["doc", "dot"],
        saved: None,
        name: "Word 97-2003 document",
        looks_like: |data| data.starts_with(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1"),
        read: |data| match libmsdoc::read(data) {
            Ok(document) => Ok((document, Origin::New)),
            Err(libmsdoc::Error::NotADocument) => Err(Refused::Foreign),
            Err(libmsdoc::Error::TooOld) => Err(Refused::TooOld),
            Err(libmsdoc::Error::Encrypted) => Err(Refused::Locked),
            Err(libmsdoc::Error::Container(libole::Error::TooLarge)) => Err(Refused::TooLarge),
            Err(libmsdoc::Error::Damaged | libmsdoc::Error::Container(_)) => Err(Refused::Damaged),
        },
        write: |_, _| None,
        losses: |_| Vec::new(),
        plain: false,
        key: "doc",
    },
    Format {
        endings: &["pages"],
        saved: None,
        name: "Pages document",
        looks_like: |data| data.starts_with(b"PK\x03\x04"),
        read: |data| match libiwork::read(data.to_vec()) {
            Ok(document) => Ok((document, Origin::New)),
            Err(libiwork::Error::NotADocument) => Err(Refused::Foreign),
            Err(libiwork::Error::TooOld) => Err(Refused::OldPages),
            Err(libiwork::Error::Encrypted) => Err(Refused::Locked),
            Err(libiwork::Error::TooLarge) => Err(Refused::TooLarge),
            Err(libiwork::Error::Damaged) => Err(Refused::Damaged),
        },
        write: |_, _| None,
        losses: |_| Vec::new(),
        plain: false,
        key: "pages",
    },
    Format {
        endings: &["rtf"],
        saved: Some("rtf"),
        name: "Rich text (RTF)",
        looks_like: librtfdoc::looks_like_rtf,
        read: |data| match librtfdoc::read(data) {
            Ok((document, origin)) => Ok((document, Origin::Rtf(Box::new(origin)))),
            Err(librtfdoc::Error::TooLarge) => Err(Refused::TooLarge),
            Err(librtfdoc::Error::NotRtf) => Err(Refused::Foreign),
        },
        write: |document, origin| {
            let own = match origin {
                Origin::Rtf(own) => Some(&**own),
                _ => None,
            };
            Some(librtfdoc::write(document, own))
        },
        losses: librtfdoc::losses,
        plain: false,
        key: librtfdoc::FORMAT,
    },
    Format {
        endings: &["txt"],
        saved: Some("txt"),
        name: "Plain text",
        looks_like: |data| !data[..data.len().min(4096)].contains(&0) || data.starts_with(b"\xff\xfe") || data.starts_with(b"\xfe\xff"),
        read: |data| {
            let (mut document, origin) = librtfdoc::plain::read(data).ok_or(Refused::Foreign)?;
            // The document has no place for control characters.
            if librtfdoc::plain::write(&document, Some(&origin)) != data {
                document.losses.push(Loss::Other("Control characters or mixed line endings".into()));
            }
            Ok((document, Origin::Text(origin)))
        },
        write: |document, origin| {
            let own = match origin {
                Origin::Text(own) => Some(own),
                _ => None,
            };
            Some(librtfdoc::plain::write(document, own))
        },
        losses: |_| Vec::new(),
        plain: true,
        key: "txt",
    },
];

impl Origin {
    fn key(&self) -> &'static str {
        match self {
            Origin::New => "",
            Origin::Docx(_) => libdocx::FORMAT,
            Origin::Odt(_) => libodt::FORMAT,
            Origin::Rtf(_) => librtfdoc::FORMAT,
            Origin::Text(_) => "txt",
        }
    }

    fn has_macros(&self) -> bool {
        match self {
            Origin::Docx(own) => own.has_macros(),
            Origin::Odt(own) => own.has_macros(),
            _ => false,
        }
    }
}

impl Format {
    /// Everything of the document and its file that a file of this format would lack.
    pub fn losses(&self, document: &Document, origin: &Origin) -> Vec<Loss> {
        let mut all = (self.losses)(document);
        if origin.key() != self.key {
            // Parts for this format need the file that they came from.
            all.extend(document.kept_of(self.key).into_iter().map(Loss::Other));
            if origin.has_macros() {
                all.push(Loss::Macros);
            }
        }
        all
    }

    /// The ending that a file from `origin` gets. Macros need one of their own.
    pub fn ending(&self, origin: &Origin) -> Option<&'static str> {
        match origin {
            Origin::Docx(own) if self.saved == Some("docx") && own.has_macros() => Some("docm"),
            _ => self.saved,
        }
    }
}

/// By what is in the file, not by its name.
pub fn read(data: &[u8]) -> Result<(Document, Origin, &'static Format), Refused> {
    for format in FORMATS.iter().filter(|f| (f.looks_like)(data)) {
        match (format.read)(data) {
            Ok((document, origin)) => return Ok((document, origin, format)),
            Err(Refused::Foreign) => {}
            Err(refused) => return Err(refused),
        }
    }
    Err(Refused::Foreign)
}

pub fn ending(path: &str) -> alloc::string::String {
    path.rsplit_once('.').map_or(Default::default(), |(_, ending)| ending.to_ascii_lowercase())
}

/// An Office file with a password is an old container that holds the encrypted file.
fn is_locked(data: &[u8]) -> bool {
    const NAME: &[u8] = b"E\0n\0c\0r\0y\0p\0t\0e\0d\0P\0a\0c\0k\0a\0g\0e\0";
    data.starts_with(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1") && data.windows(NAME.len()).any(|part| part == NAME)
}

fn read_docx(data: &[u8]) -> Result<(Document, Origin), Refused> {
    if is_locked(data) {
        return Err(Refused::Locked);
    }
    match libdocx::read(data) {
        Ok((document, origin)) => Ok((document, Origin::Docx(Box::new(origin)))),
        Err(libdocx::Error::NotADocument) => Err(Refused::Foreign),
        Err(libdocx::Error::Package(error)) => Err(package(error)),
    }
}

fn package(error: libopc::Error) -> Refused {
    match error {
        libopc::Error::NotAPackage => Refused::Foreign,
        libopc::Error::Encrypted => Refused::Locked,
        libopc::Error::TooLarge => Refused::TooLarge,
        libopc::Error::Missing | libopc::Error::Damaged => Refused::Damaged,
    }
}
