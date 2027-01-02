// SPDX-License-Identifier: MIT
//! Follow package relationships, loading each master, layout and image once.
use crate::{master, package, slide};
use alloc::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
    string::String,
};
use libopc::{Error, Limits, Package};
use libslides::{Deck, Layout, LayoutId, Loss, Master, Media, RoleKind, Slide};

struct Load<'a> {
    p: &'a Package,
    deck: Deck,
    visited: BTreeSet<String>,
    media: BTreeMap<String, usize>,
    remaining: usize,
}

impl Load<'_> {
    fn sheet(&mut self, name: &str, kind: &str) -> Result<slide::Contents, Error> {
        if !self.visited.insert(name.to_ascii_lowercase()) {
            return Err(Error::Damaged);
        }
        let mut images = BTreeMap::new();
        let mut links = BTreeMap::new();
        for rel in self.p.relationships(name)? {
            if rel.external && rel.kind == "hyperlink" {
                links.insert(rel.id, Rc::from(rel.target));
                continue;
            }
            if rel.external || rel.kind != "image" {
                continue;
            }
            let key = rel.target.to_ascii_lowercase();
            let id = if let Some(&n) = self.media.get(&key) {
                n
            } else {
                let data = self.p.read(&rel.target)?;
                let kind = self.p.content_type(&rel.target).and_then(|k| k.strip_prefix("image/")).unwrap_or("unknown");
                let n = self.deck.media.len();
                self.deck.media.push(Media { kind: kind.into(), data: Rc::new(data) });
                self.media.insert(key, n);
                n
            };
            images.insert(rel.id, id);
        }
        let sheet =
            slide::parse(&self.p.read(name)?, kind, &images, &links, &mut self.deck.lists, &mut self.remaining)?;
        if sheet.lost_change {
            self.deck.lose(Loss::Other("Slide transition".into()));
        }
        if sheet.lost_builds {
            self.deck.lose(Loss::Other("Slide animation".into()));
        }
        Ok(sheet)
    }
}

/// Everything that a file can have and the model has not.
pub const UNKNOWN: &str = "Special formatting and embedded objects";

pub const LIMITS: Limits = Limits { part: 32 << 20, total: 256 << 20, parts: 20000 };
pub fn read(bytes: &[u8]) -> Result<(Deck, bool), Error> {
    let limits = LIMITS;
    if bytes.len() as u64 > limits.total {
        return Err(Error::TooLarge);
    }
    let p = Package::open(bytes.to_vec(), &limits)?;
    let mut load =
        Load { p: &p, deck: Deck::default(), visited: BTreeSet::new(), media: BTreeMap::new(), remaining: 100000 };
    let idx = package::index(&p, &mut load.deck.lists)?;
    if let Some(levels) = idx.levels {
        load.deck.levels = Rc::unwrap_or_clone(levels);
    }
    load.deck.width = idx.size.0.into();
    load.deck.height = idx.size.1.into();
    let macros = p.names().any(|name| {
        name.to_ascii_lowercase().ends_with("vbaproject.bin")
            || p.content_type(name).is_some_and(|t| t.contains("macroEnabled") || t.contains("vbaProject"))
    });
    if macros {
        load.deck.lose(Loss::Macros);
    }
    // The writer reconstructs edited decks. Until all extensions, run properties
    // and inherited styles are represented, warn even for unfamiliar XML.
    load.deck.lose(Loss::Other(UNKNOWN.into()));
    let mut layouts = BTreeMap::new();
    let mut themes = BTreeMap::new();
    for path in idx.masters {
        let source = load.sheet(&path, "sldMaster")?;
        let [title, body, other] = source.styles.map(|s| s.map(Rc::unwrap_or_clone).unwrap_or_default());
        let mut m = Master {
            title,
            body,
            other,
            name: source.name,
            ground: source.ground.unwrap_or_default(),
            shapes: source.shapes,
            ..Master::default()
        };
        if let Some(theme) = p.related(&path, "theme")? {
            if !themes.contains_key(&theme) {
                themes.insert(theme.clone(), master::read_theme(&p.read(&theme)?)?);
            }
            m.theme = themes[&theme].clone();
        }
        for rel in p.relationships(&path)? {
            if rel.external || rel.kind != "slideLayout" {
                continue;
            }
            let l = load.sheet(&rel.target, "sldLayout")?;
            layouts.insert(
                rel.target.to_ascii_lowercase(),
                LayoutId { master: load.deck.masters.len(), layout: m.layouts.len() },
            );
            m.layouts.push(Rc::new(Layout {
                name: l.name,
                ground: l.ground,
                shapes: l.shapes,
                kind: l.kind,
                with_master: l.with_master,
                ..Layout::default()
            }));
        }
        load.deck.masters.push(Rc::new(m));
    }
    for name in idx.slides {
        let s = load.sheet(&name, "sld")?;
        let mut slide = Slide {
            builds: s.builds,
            change: s.change.unwrap_or_default(),
            name: s.name,
            ground: s.ground,
            shapes: s.shapes,
            with_master: s.with_master,
            hidden: s.hidden,
            ..Slide::default()
        };
        if let Some(path) = p.related(&name, "slideLayout")? {
            slide.layout = *layouts.get(&path.to_ascii_lowercase()).ok_or(Error::Damaged)?;
        }
        if let Some(path) = p.related(&name, "notesSlide")? {
            let notes = load.sheet(&path, "notes")?;
            for sh in notes.shapes {
                if sh.role.is_some_and(|r| r.kind == RoleKind::Body) {
                    if let Some(t) = &sh.text {
                        slide.notes.extend(t.blocks.iter().cloned());
                    }
                }
            }
        }
        load.deck.add(load.deck.slides.len(), slide);
    }
    Ok((load.deck, macros))
}
