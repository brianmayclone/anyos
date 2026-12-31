//! Filling in forms. Scripts of a form are never run, so fields that a script
//! would work out stay as they are.
use crate::looks::Look;
use crate::notes::Style;
use crate::value::{dictionary, digits, link, put, read_text, text};
use crate::Editor;
use alloc::{format, string::String, vec, vec::Vec};
use libpdf::object::Value;
use libpdf::rect;

#[derive(Clone, Debug, PartialEq)]
pub enum FieldKind {
    /// With several lines or with one.
    Text { lines: bool },
    Check,
    Radio,
    /// What is stored and what is shown.
    Choice(Vec<(String, String)>),
    /// Buttons, signatures and passwords, which cannot be filled in here.
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FormField {
    pub kind: FieldKind,
    /// The text, or the stored value of a choice.
    pub value: String,
    pub on: bool,
    pub read_only: bool,
    /// Most characters of a text.
    pub most: Option<usize>,
}

/// Steps from a field to the ones above it.
const DEEP: usize = 16;

impl Editor {
    /// An entry that a field may take over from the ones above it.
    fn inherited(&self, widget: usize, key: &str) -> Value {
        let file = self.document.file();
        let mut at = widget;
        for _ in 0..DEEP {
            let value = file.entry(self.object(at), key);
            if *value != Value::Null {
                return value.clone();
            }
            match file.raw(self.object(at), "Parent") {
                Value::Reference(up) => at = *up,
                _ => break,
            }
        }
        // The form itself has common entries too.
        let form = file.entry(&file.root, "AcroForm");
        if matches!(key, "DA" | "Q") { file.entry(form, key).clone() } else { Value::Null }
    }
    /// The object with the value: the first one with a name.
    fn owner(&self, widget: usize) -> usize {
        let file = self.document.file();
        let mut at = widget;
        for _ in 0..DEEP {
            if *file.entry(self.object(at), "T") != Value::Null {
                return at;
            }
            let Value::Reference(up) = file.raw(self.object(at), "Parent") else { break };
            at = *up;
        }
        widget
    }
    /// All places where the same field is shown.
    fn widgets(&self, owner: usize) -> Vec<usize> {
        let kids: Vec<usize> = self.document.file().entry(self.object(owner), "Kids").array().iter()
            .filter_map(|k| if let Value::Reference(n) = k { Some(*n) } else { None })
            .filter(|n| self.document.file().entry(self.object(*n), "Subtype").is("Widget") && self.owner(*n) == owner).take(1000).collect();
        if kids.is_empty() { vec![owner] } else { kids }
    }
    /// The name of the state in which a box is ticked.
    fn on_name(&self, widget: usize) -> Option<Vec<u8>> {
        let file = self.document.file();
        let looks = file.entry(file.entry(self.object(widget), "AP"), "N");
        let Value::Dictionary(pairs, None) = looks else { return None };
        pairs.iter().map(|p| &p.0).find(|n| *n != b"Off").cloned()
    }

    pub fn field(&self, widget: usize) -> Option<FormField> {
        let file = self.document.file();
        if !file.entry(self.object(widget), "Subtype").is("Widget") {
            return None;
        }
        let flags = self.inherited(widget, "Ff").number().unwrap_or(0.) as u32;
        let value = self.inherited(widget, "V");
        let has = |bit: u32| flags >> (bit - 1) & 1 == 1;
        let kind = match self.inherited(widget, "FT") {
            // Passwords, files and formatted text are something else.
            Value::Name(n) if n == b"Tx" && !has(14) && !has(21) => FieldKind::Text { lines: has(13) },
            Value::Name(n) if n == b"Btn" && has(16) => FieldKind::Radio,
            Value::Name(n) if n == b"Btn" && !has(17) => FieldKind::Check,
            Value::Name(n) if n == b"Ch" && !has(22) => {
                let options = self.inherited(widget, "Opt");
                FieldKind::Choice(options.array().iter().take(10_000).map(|o| match file.follow(o) {
                    Value::Array(pair) if pair.len() == 2 => (read_text(file.follow(&pair[0])), read_text(file.follow(&pair[1]))),
                    one => (read_text(one), read_text(one)),
                }).collect())
            }
            _ => FieldKind::Other,
        };
        let state = file.entry(self.object(widget), "AS");
        Some(FormField {
            kind,
            on: matches!(state, Value::Name(n) if n != b"Off"),
            value: read_text(if let Value::Array(all) = &value { all.first().map_or(&Value::Null, |v| file.follow(v)) } else { &value }),
            read_only: has(1) || file.entry(self.object(widget), "F").number().unwrap_or(0.) as u32 & 64 != 0,
            most: self.inherited(widget, "MaxLen").number().filter(|v| *v >= 1.).map(|v| v as usize),
        })
    }

    /// Fills in a text or chooses a value.
    pub fn fill(&mut self, widget: usize, words: &str) -> bool {
        let Some(field) = self.field(widget).filter(|f| self.can_change() && !f.read_only) else { return false };
        let shown = match &field.kind {
            FieldKind::Text { .. } => words.chars().take(field.most.unwrap_or(usize::MAX)).collect(),
            FieldKind::Choice(options) => options.iter().find(|o| o.0 == words).map_or(words.into(), |o| o.1.clone()),
            _ => return false,
        };
        let stored: &str = if matches!(field.kind, FieldKind::Choice(_)) { words } else { &shown };
        let owner = self.owner(widget);
        let mut value = self.object(owner).clone();
        put(&mut value, "V", text(stored));
        // The number of a choice and formatted text would tell of the old value.
        put(&mut value, "I", Value::Null);
        put(&mut value, "RV", Value::Null);
        self.set(owner, Some(value));
        for w in self.widgets(owner) {
            let Some(look) = self.field_look(w, &shown, field.kind == FieldKind::Text { lines: true }) else { continue };
            let form = self.write_look(look, 1., false);
            let mut value = self.object(w).clone();
            put(&mut value, "AP", dictionary([("N", link(form))]));
            self.set(w, Some(value));
        }
        self.plain_form();
        self.finish();
        true
    }

    /// Some files only name the values and leave the drawing to the reader.
    /// Call it once after opening. It is no step to undo.
    pub fn show_values(&mut self) {
        if !self.can_change() {
            return;
        }
        let all: Vec<usize> = (0..self.document.pages().len()).flat_map(|p| self.document.annotations(p)).take(5000).collect();
        for w in all {
            let looks = self.document.file();
            if *looks.entry(looks.entry(self.object(w), "AP"), "N") != Value::Null {
                continue;
            }
            let Some(field) = self.field(w).filter(|f| !f.value.is_empty()) else { continue };
            let shown = match &field.kind {
                FieldKind::Text { .. } => field.value.clone(),
                FieldKind::Choice(options) => options.iter().find(|o| o.0 == field.value).map_or(field.value.clone(), |o| o.1.clone()),
                _ => continue,
            };
            let Some(look) = self.field_look(w, &shown, field.kind == FieldKind::Text { lines: true }) else { continue };
            let form = self.write_look(look, 1., false);
            let mut value = self.object(w).clone();
            put(&mut value, "AP", dictionary([("N", link(form))]));
            self.set(w, Some(value));
        }
        self.now = Default::default();
    }

    /// Ticks a box or takes the tick away. Of several round ones only one is on.
    pub fn tick(&mut self, widget: usize) -> bool {
        let Some(field) = self.field(widget).filter(|f| self.can_change() && !f.read_only) else { return false };
        let radio = field.kind == FieldKind::Radio;
        if !radio && field.kind != FieldKind::Check || radio && field.on {
            return false;
        }
        let state = if field.on { b"Off".to_vec() } else { self.on_name(widget).unwrap_or(b"Yes".to_vec()) };
        let owner = self.owner(widget);
        for w in self.widgets(owner) {
            let own = self.on_name(w);
            let on = !field.on && (w == widget || own.as_ref() == Some(&state));
            let mut value = self.object(w).clone();
            if on && own.is_none() {
                // The file says nothing about the look of a tick.
                let Some(look) = self.field_look(w, "✔", false) else { continue };
                let form = self.write_look(look, 1., false);
                put(&mut value, "AP", dictionary([("N", Value::Dictionary(vec![(state.clone(), link(form))], None))]));
            }
            put(&mut value, "AS", Value::Name(if on { state.clone() } else { b"Off".to_vec() }));
            self.set(w, Some(value));
        }
        let mut value = self.object(owner).clone();
        put(&mut value, "V", Value::Name(state));
        self.set(owner, Some(value));
        self.plain_form();
        self.finish();
        true
    }

    /// A second description of the form in XML would keep the old values.
    fn plain_form(&mut self) {
        let file = self.document.file();
        let mut form = file.entry(&file.root, "AcroForm").clone();
        if *file.raw(&form, "XFA") == Value::Null {
            return;
        }
        put(&mut form, "XFA", Value::Null);
        let below = if let Value::Reference(n) = file.raw(&file.root, "AcroForm") { Some(*n) } else { None };
        let root = if let Value::Reference(n) = &file.root { Some(*n) } else { None };
        match (below, root) {
            (Some(n), _) => self.set(n, Some(form)),
            // The form stands in the catalog itself.
            (None, Some(n)) => {
                let mut root = self.object(n).clone();
                put(&mut root, "AcroForm", form);
                self.set(n, Some(root));
            }
            _ => {}
        }
    }

    fn field_look(&mut self, widget: usize, words: &str, several: bool) -> Option<Look> {
        let file = self.document.file();
        let object = self.object(widget);
        let area = rect(file, file.entry(object, "Rect"))?;
        let marks = file.entry(object, "MK");
        let turned = (file.entry(marks, "R").number().unwrap_or(0.) as i64).rem_euclid(360) as u32;
        let colour = |key| match file.numbers(file.entry(marks, key), 4)[..] {
            [g] => Some([g; 3]),
            [r, g, b] => Some([r, g, b]),
            _ => None,
        };
        let (ground, edge) = (colour("BG"), colour("BC"));
        let line = file.entry(file.entry(object, "BS"), "W").number().unwrap_or(1.).clamp(0., 20.);
        let align = self.inherited(widget, "Q").number().unwrap_or(0.);
        let (mut w, mut h) = (area[2] - area[0], area[3] - area[1]);
        if turned % 180 == 90 {
            (w, h) = (h, w);
        }
        let style: Style = crate::notes::text_style(&read_text(&self.inherited(widget, "DA")));
        let room = 2. + if edge.is_some() { line } else { 0. };
        let mut size = style.size;
        if size <= 0. {
            size = if several { 12. } else { (h * 0.62).clamp(4., 24.) };
            if !several {
                // As large as it fits.
                let width = self.lines(words, f64::MAX).first().map_or(0., |l| l.width).max(0.01);
                size = size.min((w - 2. * room).max(1.) / width).max(4.);
            }
        }
        let mut c = String::new();
        let list = |all: &[f64]| all.iter().map(|v| digits(*v)).collect::<Vec<_>>().join(" ");
        if let Some(g) = ground {
            c += &format!("{} rg 0 0 {} re f\n", list(&g), list(&[w, h]));
        }
        if let Some(e) = edge.filter(|_| line > 0.) {
            c += &format!("{} RG {} w {} re S\n", list(&e), digits(line), list(&[line / 2., line / 2., w - line, h - line]));
        }
        c += &format!("/Tx BMC q {} re W n BT\n{} rg\n", list(&[room / 2., room / 2., (w - room).max(0.), (h - room).max(0.)]), list(&style.colour));
        let lines = if several { self.lines(words, (w - 2. * room).max(size) / size) } else { self.lines(&words.replace('\n', " "), f64::MAX) };
        let mut y = if several { h - room - size * 0.95 } else { h / 2. - size * 0.36 };
        for l in &lines {
            let free = w - 2. * room - l.width * size;
            let x = room + free.max(0.) * if align == 1. { 0.5 } else if align == 2. { 1. } else { 0. };
            c += &format!("1 0 0 1 {} Tm\n", list(&[x, y]));
            for piece in &l.pieces {
                let codes: String = piece.codes.iter().map(|b| format!("{b:02X}")).collect();
                c += &format!("/F{} {} Tf <{codes}> Tj\n", piece.font, digits(size));
            }
            y -= size * crate::looks::LINE;
        }
        c += "ET Q EMC\n";
        let fonts = self.write_fonts(words);
        Some(Look { commands: c, bounds: [0., 0., w, h], turned, resources: vec![(b"Font".to_vec(), fonts)] })
    }
}
