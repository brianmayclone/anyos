//! Takes pages with everything they need from one file into another.
use crate::value::put;
use alloc::{collections::BTreeMap, vec::Vec};
use libpdf::object::{File, Value};

pub struct Copier<'a> {
    pub from: &'a File,
    /// Old and new numbers.
    known: BTreeMap<usize, usize>,
    waiting: Vec<(usize, usize)>,
}

impl<'a> Copier<'a> {
    pub fn new(from: &'a File) -> Self {
        Copier { from, known: BTreeMap::new(), waiting: Vec::new() }
    }
    /// The number that an object gets. Its content follows with [`Copier::run`].
    pub fn number(&mut self, to: &mut File, old: usize) -> Option<usize> {
        if let Some(new) = self.known.get(&old) {
            return Some(*new);
        }
        let new = to.free_number()?;
        self.known.insert(old, new);
        self.waiting.push((old, new));
        Some(new)
    }
    /// The page itself is made by the caller.
    pub fn page(&mut self, old: usize, new: usize) {
        self.known.insert(old, new);
    }
    pub fn value(&mut self, to: &mut File, value: &Value) -> Value {
        match value {
            Value::Reference(old) => {
                let object = self.from.object(*old);
                let missing = object.is_none();
                // A link to a page that stays behind leads nowhere.
                let page = !self.known.contains_key(old) && object.is_some_and(|o| {
                    let kind = self.from.entry(o, "Type");
                    kind.is("Page") || kind.is("Pages") || kind.is("Catalog")
                });
                if missing || page {
                    return Value::Null;
                }
                self.number(to, *old).map_or(Value::Null, Value::Reference)
            }
            Value::Array(all) => Value::Array(all.iter().map(|v| self.value(to, v)).collect()),
            Value::Dictionary(pairs, stream) => {
                let pairs = pairs.iter().map(|(k, v)| (k.clone(), self.value(to, v))).collect();
                let stream = stream.and_then(|(start, len)| Some(to.append(self.from.data.get(start..start.checked_add(len)?)?)));
                let mut value = Value::Dictionary(pairs, stream);
                if stream.is_some() {
                    put(&mut value, "Length", Value::Null);
                }
                value
            }
            other => other.clone(),
        }
    }
    /// Copies all objects that the ones before refer to. Gives their numbers.
    pub fn run(&mut self, to: &mut File) -> Vec<usize> {
        let mut made = Vec::new();
        while let Some((old, new)) = self.waiting.pop() {
            let value = self.from.object(old).map(|v| self.value(to, v));
            to.put(new, value);
            made.push(new);
        }
        made
    }
}
