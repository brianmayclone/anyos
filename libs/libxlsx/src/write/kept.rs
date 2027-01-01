//! Puts back what the workbook only carried along.
use super::LINKS;
use alloc::{collections::{BTreeMap, BTreeSet}, format, string::String, vec::Vec};
use libopc::{Builder, Error, Package, Relationship};
use libsheet::sheet::Kept;

/// Links of one old part that go over to a new one.
pub struct Links<'a> {
    package: Option<&'a Package>,
    old: Vec<Relationship>,
    /// New ids of old ones, so that two mentions stay one link
    new: BTreeMap<String, String>,
    part: String,
}

/// Parts that were taken over. A copy of a sheet may not share them with the first one, except pictures.
pub type Used = BTreeSet<String>;

impl<'a> Links<'a> {
    pub fn new(package: Option<&'a Package>, old: Option<&str>, part: &str) -> Result<Links<'a>, Error> {
        let old = match (package, old) {
            (Some(package), Some(old)) => package.relationships(old)?,
            _ => Vec::new(),
        };
        Ok(Links { package, old, new: BTreeMap::new(), part: part.into() })
    }

    pub fn old(&self) -> &[Relationship] {
        &self.old
    }

    /// Takes over what an old id leads to. `None`: it cannot be done, or another sheet has it.
    pub fn take(&mut self, id: &str, to: &mut Builder, used: &mut Used) -> Result<Option<String>, Error> {
        if let Some(new) = self.new.get(id) {
            return Ok(Some(new.clone()));
        }
        let (Some(package), Some(link)) = (self.package, self.old.iter().find(|link| link.id == id)) else { return Ok(None) };
        let new = if link.external {
            to.relate_external(&self.part, &link.uri, &link.target)
        } else {
            // A picture leads nowhere else, so sheets may share it as they did before.
            if !package.has(&link.target) || !used.insert(link.target.clone()) && link.kind != "image" {
                return Ok(None);
            }
            to.keep(package, &link.target)?;
            to.relate(&self.part, &link.uri, &link.target)
        };
        self.new.insert(id.into(), new.clone());
        Ok(Some(new))
    }

    /// Kept XML with the new ids. `None` when something that it needs is gone.
    pub fn xml(&mut self, xml: &str, to: &mut Builder, used: &mut Used) -> Result<Option<String>, Error> {
        let mut out = String::with_capacity(xml.len());
        let mut rest = xml;
        while let Some(at) = rest.find("=\"") {
            let (before, value) = rest.split_at(at + 2);
            let Some(end) = value.find('"') else { break };
            out.push_str(before);
            let name = before[..at].rsplit([' ', '\n', '\t', '\r']).next().unwrap_or("");
            // Ids stand in attributes with a prefix, such as `r:id` or `r:embed`.
            let is_link = name.contains(':') && !name.starts_with("xmlns") && self.old.iter().any(|link| link.id == value[..end]);
            if is_link {
                let Some(new) = self.take(&value[..end], to, used)? else { return Ok(None) };
                out.push_str(&new);
            } else {
                out.push_str(&value[..end]);
            }
            rest = &value[end..];
        }
        out.push_str(rest);
        Ok(Some(out))
    }
}

/// The text of a kept thing of this format.
pub fn find<'a>(kept: &'a [Kept], name: &str) -> Option<&'a str> {
    all(kept).find(|(own, _)| *own == name).map(|(_, text)| text)
}

pub fn all(kept: &[Kept]) -> impl Iterator<Item = (&str, &str)> {
    kept.iter().filter(|k| k.format == crate::FORMAT && k.name != crate::own::PACKAGE).filter_map(|k| Some((k.name.as_str(), core::str::from_utf8(&k.data).ok()?)))
}

/// An element that only names a link.
pub fn link(name: &str, id: &str) -> String {
    format!("<{name} xmlns:r=\"{LINKS}\" r:id=\"{id}\"/>")
}
