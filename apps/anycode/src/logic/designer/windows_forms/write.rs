//! From a changed form back to its source text, one statement at a time.
use super::catalog::{self, Event, OTHER};
use super::class::{Class, Statement, What};
use super::read::{front_first, read};
use super::values::{self, Kind};
use super::*;
use core::ops::Range;

const NOT_READ: &str = "This form cannot be changed here. Change it as text.";
const FROM_CODE: &str = "This value comes from code or a resource. Change it as text.";
const IN_USE: &str = "Other parts of the form use this control. Change it as text.";

/// The source text with the changes that were made to the form since it was
/// read. What cannot be written exactly is refused.
pub fn write(doc: &DesignerDocument) -> Result<String, &'static str> {
    let before = read(&doc.source).ok_or(NOT_READ)?;
    let mut writer = Writer::new(&doc.source);
    if let Some((old, new)) = renamed(&before, doc) {
        writer.rename(&old, &new)?;
    }
    let before = read(&writer.text).ok_or(NOT_READ)?;
    let added = || doc.controls.iter().filter(|c| before.control(&c.name).is_none());
    let removed = before.controls.iter().filter(|c| doc.control(&c.name).is_none());
    for control in added() {
        writer.add(control)?;
    }
    writer.order(&before, doc)?;
    for control in removed {
        writer.remove(&control.name)?;
    }
    writer.properties(doc)?;
    // Only what reads as the wanted form is written.
    let after = read(&writer.text).ok_or(NOT_READ)?;
    if !same(&after, doc) {
        return Err(NOT_READ);
    }
    Ok(writer.text)
}

fn renamed(before: &DesignerDocument, after: &DesignerDocument) -> Option<(String, String)> {
    let mut gone = before.controls.iter().filter(|c| after.control(&c.name).is_none());
    let mut new = after.controls.iter().filter(|c| before.control(&c.name).is_none());
    let (old, new) = match (gone.next(), gone.next(), new.next(), new.next()) {
        (Some(old), None, Some(new), None) => (old, new),
        _ => return None,
    };
    let place = |doc: &DesignerDocument, name: &str| doc.controls.iter().position(|c| c.name == name);
    (old.kind == new.kind && place(before, &old.name) == place(after, &new.name)).then(|| (old.name.clone(), new.name.clone()))
}

fn children(doc: &DesignerDocument, container: Option<&str>) -> Vec<String> {
    let mut names = doc.children(container);
    if front_first(doc, container) {
        names.reverse();
    }
    names
}

fn same(a: &DesignerDocument, b: &DesignerDocument) -> bool {
    let value = |c: &DesignerControl, p: &catalog::Property| shown(c, p);
    a.title == b.title
        && (a.width, a.height) == (b.width, b.height)
        && a.background == b.background
        && a.on_load == b.on_load
        && a.controls.len() == b.controls.len()
        && children(a, None) == children(b, None)
        && a.controls.iter().all(|c| {
            b.control(&c.name).is_some_and(|d| {
                c.kind == d.kind
                    && c.rect() == d.rect()
                    && c.parent_name() == d.parent_name()
                    && children(a, Some(&c.name)) == children(b, Some(&c.name))
                    && catalog::properties(c.kind).all(|p| value(c, p) == value(d, p))
                    && catalog::events(c).all(|e| c.set_value(e.name) == d.set_value(e.name))
            })
        })
}

fn shown(control: &DesignerControl, property: &catalog::Property) -> String {
    if property.name == "Text" {
        return control.text.clone();
    }
    let value = control.set_value(property.name);
    match property.kind {
        _ if value.is_empty() => String::from(property.usual),
        // `One||Two` and `One|Two` are the same list.
        Kind::Items => values::lines(&value).collect::<Vec<_>>().join("|"),
        Kind::Sides => crate::logic::designer_arrange::sides_text(crate::logic::designer_arrange::parse_sides(&value)),
        Kind::Color => value.to_ascii_uppercase(),
        Kind::Number | Kind::Decimal => parse_i32(&value).map_or(value, |n| format!("{n}")),
        _ => value,
    }
}

struct Writer {
    text: String,
    line: &'static str,
    /// Members are named with `this.` before them.
    this: &'static str,
    /// Classes are named with their namespace.
    full: bool,
}

/// End of the line without its line break.
fn line_end(text: &str, from: usize) -> usize {
    let end = super::lexer::line_end(text.as_bytes(), from);
    if end > from && text.as_bytes()[end - 1] == b'\r' { end - 1 } else { end }
}

fn line_start(text: &str, from: usize) -> usize {
    text[..from].rfind('\n').map_or(0, |n| n + 1)
}

fn indent(text: &str, at: usize) -> &str {
    let line = &text[line_start(text, at)..];
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

impl Writer {
    fn new(text: &str) -> Self {
        let class = Class::read(text);
        let words = class.as_ref().map(|c| c.body_words()).unwrap_or_default();
        Self {
            text: String::from(text),
            line: if text.contains("\r\n") { "\r\n" } else { "\n" },
            this: if words.windows(2).any(|w| w == ["this", "."]) { "this." } else { "" },
            full: words.windows(3).any(|w| w == ["System", ".", "Windows"]),
        }
    }

    fn class(&self) -> Result<Class<'_>, &'static str> {
        Class::read(&self.text).ok_or(NOT_READ)
    }

    fn forms(&self) -> &'static str {
        if self.full { "System.Windows.Forms." } else { "" }
    }

    /// The name of a member as statements begin with it.
    fn path(&self, target: Option<&str>, member: &str) -> String {
        match target {
            Some(target) => format!("{}{target}.{member}", self.this),
            None => format!("{}{member}", self.this),
        }
    }

    fn insert_line_after(&mut self, span: Range<usize>, line: &str) {
        let text = format!("{}{}{line}", self.line, indent(&self.text, span.start));
        let at = line_end(&self.text, span.end);
        self.text.insert_str(at, &text);
    }

    /// Takes the whole line if nothing else stands on it.
    fn cut(&mut self, span: Range<usize>) {
        let start = line_start(&self.text, span.start);
        let end = super::lexer::line_end(self.text.as_bytes(), span.end);
        if self.text[start..span.start].trim().is_empty() && self.text[span.end..end].trim().is_empty() {
            self.text.replace_range(start..(end + 1).min(self.text.len()), "");
        } else {
            self.text.replace_range(span, "");
        }
    }

    fn cut_statements(&mut self, wanted: impl Fn(&Class, &Statement) -> bool) -> Result<(), &'static str> {
        let class = self.class()?;
        let spans: Vec<Range<usize>> = class.statements.iter().filter(|s| wanted(&class, s)).map(|s| s.span.clone()).collect();
        spans.into_iter().rev().for_each(|span| self.cut(span));
        Ok(())
    }

    // ── Controls ────────────────────────────────────────────────

    fn rename(&mut self, old: &str, new: &str) -> Result<(), &'static str> {
        let class = self.class()?;
        let mut places: Vec<(Range<usize>, String)> =
            class.member_places(old).into_iter().map(|span| (span, String::from(new))).collect();
        if let Some(name) = class.set(Some(old), "Name") {
            places.push((class.value_span(name), values::quoted(new)));
        }
        places.sort_by_key(|(span, _)| span.start);
        let heading = self.heading(old);
        for (span, name) in places.into_iter().rev() {
            self.text.replace_range(span, &name);
        }
        // Stands before the statements of the control, its place is the same.
        if let Some(span) = heading.filter(|span| self.text.get(span.clone()).is_some_and(|text| text.contains(old))) {
            let text = self.text[span.clone()].replacen(old, new, 1);
            self.text.replace_range(span, &text);
        }
        Ok(())
    }

    /// The comment of three lines over the statements of a control.
    fn heading(&self, name: &str) -> Option<Range<usize>> {
        let mut lines: Vec<(usize, &str)> = Vec::new();
        let mut at = 0;
        for line in self.text.split_inclusive('\n') {
            lines.push((at, line.trim()));
            at += line.len();
            if let [.., (start, "//"), (_, middle), (_, "//")] = lines[..] {
                if middle.strip_prefix("//").is_some_and(|text| text.trim() == name) {
                    return Some(start..at);
                }
            }
        }
        None
    }

    fn add(&mut self, control: &DesignerControl) -> Result<(), &'static str> {
        let known = catalog::known(control).ok_or("Controls of this class can only be added as text.")?;
        let (name, class_name) = (&control.name, format!("{}{}", self.forms(), known.class));
        let class = self.class()?;
        let inner = class.statements.first().map_or_else(
            || format!("{}    ", indent(&self.text, class.body.end)),
            |s| String::from(indent(&self.text, s.span.start)),
        );
        let tab = class.statements.iter().filter_map(|s| match &s.what {
            What::Set { member, .. } if member == "TabIndex" => class.value(s).first()?.parse::<u32>().ok(),
            _ => None,
        });
        let tab = tab.max().map_or(0, |last| last + 1);

        // From the end of the file to its beginning, so that places stay right.
        let field = format!("private {class_name} {name};");
        let last_field = class.fields.iter().filter(|f| f.span.start > class.body.end).map(|f| f.span.clone()).last();
        let class_end = class.end;
        let body = class.body.clone();
        let form = class.statements.iter().find(|s| matches!(&s.what, What::Set { target: None, .. } | What::Add { target: None, .. }));
        let block_at = form.map(|s| s.span.start);
        let last = class.statements.last().map(|s| s.span.clone());
        let made = class.statements.iter().filter(|s| matches!(s.what, What::Create { .. })).map(|s| s.span.clone()).last();

        let drawing = if self.full { "System.Drawing." } else { "" };
        let mut lines = alloc::vec![
            String::from("// "),
            format!("// {name}"),
            String::from("// "),
            format!("{} = new {drawing}Point({}, {});", self.path(Some(name), "Location"), control.x, control.y),
            format!("{} = {};", self.path(Some(name), "Name"), values::quoted(name)),
            format!("{} = new {drawing}Size({}, {});", self.path(Some(name), "Size"), control.width, control.height),
            format!("{} = {tab};", self.path(Some(name), "TabIndex")),
        ];
        for (member, value) in known.fixed {
            lines.push(format!("{} = {};", self.path(Some(name), member), value.replace('@', self.forms())));
        }
        let block: String = lines.iter().map(|line| format!("{inner}{line}{}", self.line)).collect();

        match last_field {
            Some(span) => self.insert_line_after(span, &field),
            None => {
                let at = line_start(&self.text, class_end);
                let field = format!("{}{}    {field}{}", self.line, indent(&self.text, class_end), self.line);
                self.text.insert_str(at, &field);
            }
        }
        let create = format!("{} = new {class_name}();", self.path(None, name));
        match (block_at, last) {
            (Some(at), _) => {
                // Before the heading of the form's own statements.
                let mut at = line_start(&self.text, at);
                while at > body.start {
                    let above = line_start(&self.text, at - 1);
                    if above <= body.start || !self.text[above..at].trim_start().starts_with("//") {
                        break;
                    }
                    at = above;
                }
                self.text.insert_str(at, &block);
            }
            (None, Some(last)) => {
                let block = format!("{}{}", self.line, block.trim_end());
                let at = line_end(&self.text, last.end);
                self.text.insert_str(at, &block);
            }
            (None, None) => {
                let at = line_end(&self.text, body.start);
                self.text.insert_str(at, &format!("{}{}", self.line, block.trim_end()));
            }
        }
        match made {
            Some(span) => self.insert_line_after(span, &create),
            None => {
                let at = line_end(&self.text, body.start);
                self.text.insert_str(at, &format!("{}{inner}{create}", self.line));
            }
        }
        Ok(())
    }

    fn remove(&mut self, name: &str) -> Result<(), &'static str> {
        let class = self.class()?;
        let belongs = |class: &Class, s: &Statement| {
            let words = class.statement_words(s);
            words.strip_prefix(&["this", "."]).unwrap_or(&words).first() == Some(&name)
        };
        // A list that names other things, too, cannot simply go.
        let listed = |s: &&Statement| class.mentions(s, name) && !belongs(&class, s) && class.statement_words(s).contains(&"AddRange");
        if class.statements.iter().any(|s| listed(&s)) {
            return Err(IN_USE);
        }
        let field = class.field(name).filter(|field| !field.shared).map(|field| field.span.clone());
        let after = field.as_ref().is_some_and(|span| span.start > class.body.end);
        if let Some(span) = field.clone().filter(|_| after) {
            self.cut(span);
        }
        self.cut_statements(|class, s| class.mentions(s, name))?;
        if let Some(span) = self.heading(name) {
            self.text.replace_range(span, "");
        }
        if let Some(span) = field.filter(|_| !after) {
            self.cut(span);
        }
        Ok(())
    }

    // ── Order and containers ────────────────────────────────────

    fn order(&mut self, before: &DesignerDocument, doc: &DesignerDocument) -> Result<(), &'static str> {
        let containers = doc.controls.iter().map(|c| Some(c.name.as_str()));
        for container in core::iter::once(None).chain(containers) {
            let mut wanted = children(doc, container);
            let class = self.class()?;
            let now = class.children(container);
            // What the designer does not show stays.
            wanted.extend(now.iter().filter(|name| before.control(name).is_none() && doc.control(name).is_none()).cloned());
            let gone = |name: &String| doc.control(name).is_none() && before.control(name).is_some();
            if now.iter().filter(|name| !gone(name)).eq(wanted.iter()) && !now.iter().any(gone) {
                continue;
            }
            let adds: Vec<&Statement> = class
                .statements
                .iter()
                .filter(|s| matches!(&s.what, What::Add { target, .. } if target.as_deref() == container))
                .collect();
            let lines: Vec<String> = wanted
                .iter()
                .map(|name| {
                    // As it was: a table names the cell there, too.
                    let own = adds.iter().find(|s| matches!(&s.what, What::Add { children, .. } if children[..] == [name.clone()]));
                    match own {
                        Some(s) if !class.statement_words(s).contains(&"AddRange") => String::from(&self.text[s.span.clone()]),
                        _ => format!("{}({}{name});", self.path(container, "Controls.Add"), self.this),
                    }
                })
                .collect();
            let spans: Vec<Range<usize>> = adds.iter().map(|s| s.span.clone()).collect();
            // Where the first one stood, or after the last own statement.
            let first = spans.first().cloned();
            let place = first.or_else(|| self.last_of(&class, container)).ok_or(NOT_READ)?;
            if spans.is_empty() {
                lines.iter().rev().for_each(|line| self.insert_line_after(place.clone(), line));
                continue;
            }
            for span in spans[1..].iter().rev() {
                self.cut(span.clone());
            }
            if lines.is_empty() {
                self.cut(place);
            } else {
                let gap = format!("{}{}", self.line, indent(&self.text, place.start));
                self.text.replace_range(place, &lines.join(&gap));
            }
        }
        Ok(())
    }

    /// The statement after which new ones of the control or form belong.
    fn last_of(&self, class: &Class, target: Option<&str>) -> Option<Range<usize>> {
        let own = class.statements.iter().rev().find(|s| match &s.what {
            What::Set { target: t, .. } | What::Event { target: t, .. } => t.as_deref() == target,
            _ => false,
        });
        let made = || class.statements.iter().find(|s| matches!(&s.what, What::Create { name, .. } if Some(name.as_str()) == target));
        own.or_else(made).or_else(|| class.statements.last()).map(|s| s.span.clone())
    }

    // ── Properties and events ───────────────────────────────────

    fn properties(&mut self, doc: &DesignerDocument) -> Result<(), &'static str> {
        let now = read(&self.text).ok_or(NOT_READ)?;
        if now.title != doc.title {
            self.set(None, "Text", Kind::Text, &doc.title)?;
        }
        if (now.width, now.height) != (doc.width, doc.height) {
            self.set_pair(None, "ClientSize", "Size", (doc.width as i32, doc.height as i32))?;
        }
        if now.background != doc.background {
            self.set_or_clear(None, "BackColor", Kind::Color, &doc.background, "")?;
        }
        if now.on_load != doc.on_load {
            self.connect(None, &catalog::LOAD, &doc.on_load)?;
        }
        for control in &doc.controls {
            let old = now.control(&control.name).ok_or(NOT_READ)?;
            let name = Some(control.name.as_str());
            if (old.x, old.y) != (control.x, control.y) {
                self.set_pair(name, "Location", "Point", (control.x, control.y))?;
            }
            if (old.width, old.height) != (control.width, control.height) {
                self.set_pair(name, "Size", "Size", (control.width as i32, control.height as i32))?;
            }
            for property in catalog::properties(control.kind) {
                let value = shown(control, property);
                if value == shown(old, property) {
                    continue;
                }
                if property.kind == Kind::Items {
                    self.set_items(&control.name, &value)?;
                } else {
                    self.set_or_clear(name, property.member, property.kind, &value, property.usual)?;
                }
            }
            for event in catalog::events(control) {
                let handler = control.set_value(event.name);
                if handler != old.set_value(event.name) {
                    self.connect(name, event, &handler)?;
                }
            }
        }
        Ok(())
    }

    fn assign(&mut self, target: Option<&str>, member: &str, value: &str) -> Result<(), &'static str> {
        let class = self.class()?;
        match class.set(target, member).map(|s| class.value_span(s)) {
            Some(span) => self.text.replace_range(span, value),
            None => {
                let place = self.last_of(&class, target).ok_or(NOT_READ)?;
                self.insert_line_after(place, &format!("{} = {value};", self.path(target, member)));
            }
        }
        Ok(())
    }

    fn set_pair(&mut self, target: Option<&str>, member: &str, kind: &str, (a, b): (i32, i32)) -> Result<(), &'static str> {
        let class = self.class()?;
        if class.set(target, member).is_some_and(|s| values::pair(&class.value(s)).is_none()) {
            return Err(FROM_CODE);
        }
        let drawing = if self.full { "System.Drawing." } else { "" };
        self.assign(target, member, &format!("new {drawing}{kind}({a}, {b})"))
    }

    fn set(&mut self, target: Option<&str>, member: &str, kind: Kind, value: &str) -> Result<(), &'static str> {
        let class = self.class()?;
        // A colour of the system may give way to a chosen one.
        let known = |s: &Statement| kind == Kind::Color || values::read(kind, &class.value(s)).is_some();
        if class.set(target, member).is_some_and(|s| !known(s)) {
            return Err(FROM_CODE);
        }
        self.assign(target, member, &values::write(kind, value, self.full))
    }

    /// The usual value needs no statement.
    fn set_or_clear(&mut self, target: Option<&str>, member: &str, kind: Kind, value: &str, usual: &str) -> Result<(), &'static str> {
        if value != usual {
            return self.set(target, member, kind, value);
        }
        self.cut_statements(|_, s| {
            matches!(&s.what, What::Set { target: t, member: m } if t.as_deref() == target && m == member)
        })
    }

    fn set_items(&mut self, name: &str, value: &str) -> Result<(), &'static str> {
        let class = self.class()?;
        let old = class.items(name);
        if old.is_some_and(|s| values::items(&class.statement_words(s)).is_none()) {
            return Err(FROM_CODE);
        }
        let old = old.map(|s| s.span.clone());
        let line = format!("{}({});", self.path(Some(name), "Items.AddRange"), values::write(Kind::Items, value, self.full));
        match old {
            Some(span) if value.is_empty() => self.cut(span),
            Some(span) => self.text.replace_range(span, &line),
            None => {
                let place = self.last_of(&class, Some(name)).ok_or(NOT_READ)?;
                self.insert_line_after(place, &line);
            }
        }
        Ok(())
    }

    fn connect(&mut self, target: Option<&str>, event: &Event, handler: &str) -> Result<(), &'static str> {
        let class = self.class()?;
        let old = class.event(target, event.member).map(|s| (s.span.clone(), matches!(&s.what, What::Event { handler: Some(_), .. })));
        if matches!(old, Some((_, false))) {
            return Err(FROM_CODE);
        }
        let value = match (self.full, event.data) {
            (true, "") => format!("new System.EventHandler({}{handler})", self.this),
            (true, data) => format!("new System.Windows.Forms.{data}EventHandler({}{handler})", self.this),
            _ => format!("{}{handler}", self.this),
        };
        let line = format!("{} += {value};", self.path(target, event.member));
        match old {
            Some((span, _)) if handler.is_empty() => self.cut(span),
            Some((span, _)) => self.text.replace_range(span, &line),
            None => {
                let place = self.last_of(&class, target).ok_or(NOT_READ)?;
                self.insert_line_after(place, &line);
            }
        }
        Ok(())
    }
}
