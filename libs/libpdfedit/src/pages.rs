//! Order, direction, removing and adding of pages.
use crate::copy::Copier;
use crate::value::{dictionary, link, name, number, numbers, put};
use crate::{save, Editor};
use alloc::vec::Vec;
use libpdf::object::{File, Value};
use libpdf::{Document, Rect};

/// Entries that a page may take over from the nodes above it.
fn alone(document: &Document, page: usize) -> Value {
    let p = &document.pages()[page];
    let mut value = document.file().object(p.object).cloned().unwrap_or(Value::Null);
    if *document.file().raw(&value, "Resources") == Value::Null {
        put(&mut value, "Resources", document.resources(page).clone());
    }
    put(&mut value, "MediaBox", numbers(&p.media));
    if p.crop != p.media {
        put(&mut value, "CropBox", numbers(&p.crop));
    }
    put(&mut value, "Rotate", if p.rotation == 0 { Value::Null } else { number(p.rotation as f64) });
    value
}

impl Editor {
    fn tree(&self) -> Option<usize> {
        let file = self.document.file();
        if let Value::Reference(n) = file.raw(&file.root, "Pages") { Some(*n) } else { None }
    }
    /// Sets the pages by their objects; all of them lie directly below the top.
    fn arrange(&mut self, order: Vec<usize>) {
        let Some(tree) = self.tree() else { return };
        let count = order.len();
        for n in &order {
            let Some(i) = self.document.pages().iter().position(|p| p.object == *n) else { continue };
            if *self.document.file().raw(self.object(*n), "Parent") != Value::Reference(tree) {
                let mut page = alone(&self.document, i);
                put(&mut page, "Parent", link(tree));
                // Not `set`: the list of pages must stay until all are done.
                self.set(*n, Some(page));
            }
        }
        let mut top = self.object(tree).clone();
        // What the top gave to its pages stays for those that rely on it.
        put(&mut top, "Kids", Value::Array(order.into_iter().map(link).collect()));
        put(&mut top, "Count", number(count as f64));
        self.set(tree, Some(top));
    }
    fn order(&self) -> Vec<usize> {
        self.document.pages().iter().map(|p| p.object).collect()
    }

    /// Turns pages clockwise by a multiple of 90 degrees.
    pub fn turn_pages(&mut self, pages: &[usize], by: i32) {
        if !self.can_change() {
            return;
        }
        for &i in pages {
            let Some(p) = self.document.pages().get(i) else { continue };
            let (n, turned) = (p.object, (p.rotation as i32 + by).rem_euclid(360));
            let mut page = self.object(n).clone();
            // Zero is written too, as the page may take over another one.
            put(&mut page, "Rotate", number(turned as f64));
            self.set(n, Some(page));
        }
        self.finish();
    }
    /// One page has to stay. Says whether the pages are gone.
    pub fn remove_pages(&mut self, pages: &[usize]) -> bool {
        let order: Vec<usize> = self.order().into_iter().enumerate().filter(|(i, _)| !pages.contains(i)).map(|p| p.1).collect();
        if order.is_empty() || pages.is_empty() || !self.can_change() {
            return false;
        }
        self.arrange(order);
        self.finish();
        true
    }
    /// Puts pages in front of the page that is at `to` now.
    pub fn move_pages(&mut self, pages: &[usize], to: usize) {
        let before = self.order();
        let taken: Vec<usize> = (0..before.len()).filter(|i| pages.contains(i)).map(|i| before[i]).collect();
        let mut order: Vec<usize> = (0..before.len().min(to)).filter(|i| !pages.contains(i)).map(|i| before[i]).collect();
        order.extend(taken);
        order.extend((to..before.len()).filter(|i| !pages.contains(i)).map(|i| before[i]));
        if order != before && self.can_change() {
            self.arrange(order);
            self.finish();
        }
    }
    /// An empty page with this size in points.
    pub fn insert_page(&mut self, at: usize, width: f64, height: f64) {
        let Some(tree) = self.tree().filter(|_| self.can_change()) else { return };
        let contents = self.add_stream(Vec::new(), b"");
        let page = self.add(dictionary([
            ("Type", name("Page")), ("Parent", link(tree)), ("MediaBox", numbers(&[0., 0., width, height])),
            ("Resources", dictionary([])), ("Rotate", number(0.)), ("CropBox", numbers(&[0., 0., width, height])), ("Contents", link(contents)),
        ]));
        let mut order = self.order();
        order.insert(at.min(order.len()), page);
        self.arrange(order);
        self.finish();
    }
    /// Takes all pages of another file. Gives their count, or nothing if that
    /// file cannot be used.
    pub fn insert_file(&mut self, at: usize, data: Vec<u8>) -> Option<usize> {
        let other = Document::open(data)?;
        let tree = self.tree().filter(|_| self.can_change())?;
        if other.is_locked() || other.pages().is_empty() || other.pages().iter().any(|p| p.object == 0) {
            return None;
        }
        let all: Vec<usize> = (0..other.pages().len()).collect();
        let (pages, made) = take(&other, &all, self.document.file_mut(), tree);
        // They were not there before, for undoing and for saving.
        for n in made {
            let value = self.document.file_mut().put(n, None);
            self.set(n, value);
        }
        let count = pages.len();
        let mut order = self.order();
        let at = at.min(order.len());
        order.splice(at..at, pages);
        self.arrange(order);
        self.finish();
        Some(count)
    }
    /// A new file with some of the pages.
    pub fn extract(&self, pages: &[usize]) -> Option<Vec<u8>> {
        if self.document.is_locked() || pages.is_empty() {
            return None;
        }
        let mut file = File::open(b"%PDF-1.7\n".to_vec());
        let (root, tree) = (file.free_number()?, file.free_number()?);
        let (kids, _) = take(&self.document, pages, &mut file, tree);
        let count = kids.len();
        file.put(tree, Some(dictionary([("Type", name("Pages")), ("Kids", Value::Array(kids.into_iter().map(link).collect())), ("Count", number(count as f64))])));
        file.put(root, Some(dictionary([("Type", name("Catalog")), ("Pages", link(tree))])));
        file.trailer.push((b"Root".to_vec(), link(root)));
        file.root = link(root);
        let out = save::whole(&file);
        (Document::open(out.clone())?.pages().len() == count).then_some(out)
    }
    /// The size of a page as it is shown.
    pub fn page_size(&self, page: usize) -> (f64, f64) {
        let Some(p) = self.document.pages().get(page) else { return (595., 842.) };
        let [l, b, r, t]: Rect = p.crop;
        if p.rotation % 180 == 90 { (t - b, r - l) } else { (r - l, t - b) }
    }
}

/// Copies pages. Gives the new pages and all new objects.
fn take(from: &Document, pages: &[usize], to: &mut File, tree: usize) -> (Vec<usize>, Vec<usize>) {
    let mut copier = Copier::new(from.file());
    let mut new = Vec::new();
    for &i in pages {
        let (Some(p), Some(n)) = (from.pages().get(i), to.free_number()) else { continue };
        copier.page(p.object, n);
        new.push((i, n));
    }
    let mut made = Vec::new();
    for (i, n) in &new {
        let mut page = alone(from, *i);
        // The way up does not belong to the page.
        for key in ["Parent", "StructParents", "B"] {
            put(&mut page, key, Value::Null);
        }
        let mut page = copier.value(to, &page);
        put(&mut page, "Parent", link(tree));
        to.put(*n, Some(page));
        made.push(*n);
        made.extend(copier.run(to));
    }
    (new.into_iter().map(|p| p.1).collect(), made)
}
