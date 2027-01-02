// SPDX-License-Identifier: MIT
//! PresentationML for anyPresenter. Keep the Origin with the loaded deck so
//! unchanged files retain every original part. Check losses before exporting.
#![no_std]
#![forbid(unsafe_code)]
extern crate alloc;
mod bullet;
mod drawing;
mod effects;
mod emit;
mod geometry;
mod images;
mod ink;
mod line;
mod master;
mod package;
mod parts;
mod slide;
#[cfg(test)]
mod tests;
mod text;
mod timing;
mod transition;

use alloc::{string::String, vec::Vec};
pub use libopc::Error;
use libslides::{Block, Deck, Kind, Loss, Outline};

pub const FORMAT: &str = "pptx";

/// A cheap snapshot of the editor objects and the original source bytes.
pub struct Origin {
    original: Vec<u8>,
    before: Deck,
    macros: bool,
}
impl Origin {
    pub fn has_macros(&self) -> bool {
        self.macros
    }
    pub fn unchanged(&self, d: &Deck) -> bool {
        d == &self.before
    }
}

pub fn read(bytes: &[u8]) -> Result<(Deck, Origin), Error> {
    let (mut d, macros) = parts::read(bytes)?;
    // A file that comes out the same when it is written again has nothing else in it.
    if let [Loss::Other(name)] = &d.losses[..] {
        if name == parts::UNKNOWN && !macros {
            let doubts = core::mem::take(&mut d.losses);
            if !write(&d, None).is_ok_and(|again| again == bytes) {
                d.losses = doubts;
            }
        }
    }
    let origin = Origin { original: bytes.to_vec(), before: d.clone(), macros };
    Ok((d, origin))
}

/// Without the matching origin a new, macro-free package is built.
pub fn write(deck: &Deck, origin: Option<&Origin>) -> Result<Vec<u8>, Error> {
    if let Some(o) = origin {
        if o.unchanged(deck) {
            return Ok(o.original.clone());
        }
    }
    package::write(deck)
}

/// Includes losses from the import. An unchanged file saved with its origin
/// is always passed through intact.
pub fn losses(deck: &Deck) -> Vec<Loss> {
    let mut list = deck.losses.clone();
    let mut add = |l| {
        if !list.contains(&l) {
            list.push(l);
        }
    };
    let incomplete = |blocks: &[Block]| {
        blocks.iter().any(|b| match b {
            Block::Paragraph(p) => {
                p.objects().iter().any(|o| !text::supported(o)) || p.runs().any(|(_, s)| s.link.is_some())
            }
            _ => true,
        })
    };
    if bullet::simplified(&deck.lists) {
        add(Loss::Other("Custom list numbering".into()));
    }
    if deck.repeat
        || !deck.kept.is_empty()
        || deck.about != Default::default()
        || deck.masters.iter().any(|m| !m.kept.is_empty() || m.layouts.iter().any(|l| !l.kept.is_empty()))
    {
        add(Loss::Other("Presentation settings and metadata".into()));
    }
    for slide in &deck.slides {
        if incomplete(&slide.notes) {
            add(Loss::Notes);
        }
        if timing::lossy(slide) {
            add(Loss::Other("Slide animation".into()));
        }
        if matches!(slide.change.effect, libslides::Effect::Fly(_)) || !slide.kept.is_empty() {
            add(Loss::Other(String::from("Slide effects and extensions")));
        }
    }
    for shape in deck
        .slides
        .iter()
        .flat_map(|s| &s.shapes)
        .chain(deck.masters.iter().flat_map(|m| m.shapes.iter().chain(m.layouts.iter().flat_map(|l| &l.shapes))))
    {
        shape.each(&mut |shape| {
            let unsupported = match &shape.kind {
                Kind::Picture { outline, .. } | Kind::Line(outline) | Kind::Form(outline) => {
                    matches!(outline,Outline::Free(v) if !geometry::valid(v))
                }
                Kind::Group { .. } => shape.line.is_some(),
                _ => true,
            };
            if unsupported
                || shape.text.as_ref().is_some_and(|t| !matches!(shape.kind, Kind::Form(_)) || incomplete(&t.blocks))
                || shape.kept.is_some()
            {
                add(Loss::Shapes);
            }
        });
    }
    list
}
