//! `MutationObserver` (DOM, section 4.3). The functions that change the page
//! report here what they do. One microtask then tells all observers.
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;
use libjs::vm::event_loop::Task;
use libjs::{vm::native_fn, JsValue, Vm};

#[cfg(all(test, feature = "host"))]
mod tests;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Attributes,
    CharacterData,
    ChildList,
}

struct Options {
    child_list: bool,
    attributes: bool,
    character_data: bool,
    subtree: bool,
    attribute_old: bool,
    data_old: bool,
    filter: Option<Vec<String>>,
}

impl Options {
    fn wants(&self, kind: Kind, attribute: &str) -> bool {
        match kind {
            Kind::Attributes => self.attributes && self.filter.as_ref().map_or(true, |names| names.iter().any(|name| name == attribute)),
            Kind::CharacterData => self.character_data,
            Kind::ChildList => self.child_list,
        }
    }

    fn wants_old(&self, kind: Kind) -> bool {
        match kind {
            Kind::Attributes => self.attribute_old,
            Kind::CharacterData => self.data_old,
            Kind::ChildList => false,
        }
    }
}

struct Watch {
    observer: JsValue,
    target: JsValue,
    options: Rc<Options>,
    /// Follows a removed part of the page until the next notification.
    transient: bool,
}

struct Record {
    kind: Kind,
    target: JsValue,
    attribute: String,
    old: JsValue,
    added: Vec<JsValue>,
    removed: Vec<JsValue>,
    previous: JsValue,
    next: JsValue,
    /// Changes of one operation share a record, 0 stands alone.
    group: u32,
}

impl Record {
    fn into_value(self, vm: &Vm) -> JsValue {
        let kind = match self.kind {
            Kind::Attributes => "attributes",
            Kind::CharacterData => "characterData",
            Kind::ChildList => "childList",
        };
        let name = if self.kind == Kind::Attributes { JsValue::String(self.attribute.into()) } else { JsValue::Null };
        let record = JsValue::new_object();
        for (key, value) in [
            ("type", JsValue::String(kind.into())),
            ("target", self.target),
            ("addedNodes", super::lists::make(vm, super::lists::List::Nodes, self.added)),
            ("removedNodes", super::lists::make(vm, super::lists::List::Nodes, self.removed)),
            ("previousSibling", self.previous),
            ("nextSibling", self.next),
            ("attributeName", name),
            ("attributeNamespace", JsValue::Null),
            ("oldValue", self.old),
        ] {
            record.set_property(key.into(), value);
        }
        record
    }
}

/// A write to `style` or `dataset`, which is stored without the engine.
struct Write {
    node: i64,
    attribute: String,
    old: JsValue,
}

#[derive(Default)]
pub(super) struct Queue {
    watches: Vec<Watch>,
    pending: Vec<(JsValue, Vec<Record>)>,
    writes: Vec<Write>,
    scheduled: bool,
    group: u32,
    groups: u32,
    /// Where microtasks can be left without the engine.
    late: Option<Rc<RefCell<Vec<Task>>>>,
}

impl Queue {
    fn take(&mut self, observer: &JsValue) -> Vec<Record> {
        self.pending
            .iter_mut()
            .find(|(owner, _)| owner.strict_eq(observer))
            .map(|(_, records)| core::mem::take(records))
            .unwrap_or_default()
    }

    /// Note a write to an attribute from a place without the engine.
    pub(super) fn write(&mut self, node: i64, attribute: &str, old: impl FnOnce() -> JsValue) {
        let mut interested = self.watches.iter().filter(|watch| watch.options.wants(Kind::Attributes, attribute)).peekable();
        if interested.peek().is_none() {
            return;
        }
        let old = if interested.any(|watch| watch.options.attribute_old) { old() } else { JsValue::Null };
        self.writes.push(Write { node, attribute: attribute.into(), old });
        if !self.scheduled {
            if let Some(late) = &self.late {
                self.scheduled = true;
                late.borrow_mut().push(Task { callback: native_fn("notifyMutationObservers", notify), args: Vec::new() });
            }
        }
    }
}

/// The changes until its end appear as one record per target.
pub(super) struct Group(Option<(Rc<RefCell<Queue>>, u32)>);

impl Drop for Group {
    fn drop(&mut self) {
        if let Some((queue, before)) = &self.0 {
            queue.borrow_mut().group = *before;
        }
    }
}

/// The queue, unless nobody observes anything.
fn active(vm: &mut Vm) -> Option<Rc<RefCell<Queue>>> {
    let bridge = super::get_bridge(vm)?;
    if bridge.observers.borrow().watches.is_empty() { None } else { Some(bridge.observers.clone()) }
}

pub(super) fn group(vm: &mut Vm) -> Group {
    Group(active(vm).map(|queue| {
        let mut state = queue.borrow_mut();
        state.groups = state.groups.wrapping_add(1).max(1);
        let number = state.groups;
        let before = core::mem::replace(&mut state.group, number);
        drop(state);
        (queue, before)
    }))
}

pub(super) fn constructor(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(callback) = args.first().filter(|callback| callback.is_function()) else {
        vm.throw_native(vm.make_type_error("MutationObserver requires a callback"));
        return JsValue::Undefined;
    };
    let observer = JsValue::new_object();
    observer.set_hidden_property("__callback".into(), callback.clone());
    observer.set_hidden_property("observe".into(), native_fn("observe", observe));
    observer.set_hidden_property("disconnect".into(), native_fn("disconnect", disconnect));
    observer.set_hidden_property("takeRecords".into(), native_fn("takeRecords", take_records));
    observer
}

fn take_records(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    flush(vm);
    let owner = vm.current_this.clone();
    let records = super::get_bridge(vm).map(|bridge| bridge.observers.borrow_mut().take(&owner)).unwrap_or_default();
    JsValue::new_array(records.into_iter().map(|record| record.into_value(vm)).collect())
}

/// The options of `observe`, or why they are wrong.
fn read_options(vm: &mut Vm, options: &JsValue) -> Result<Options, &'static str> {
    let mut read = |name: &str| vm.get_property_invoking_getter(options, name);
    let [attributes, attribute_old, data, data_old, filter] =
        ["attributes", "attributeOldValue", "characterData", "characterDataOldValue", "attributeFilter"].map(&mut read);
    let [child_list, subtree] = ["childList", "subtree"].map(|name| read(name).to_boolean());
    let wanted = |value: &JsValue, implied: bool| if value.is_undefined() { implied } else { value.to_boolean() };
    let options = Options {
        child_list,
        subtree,
        attributes: wanted(&attributes, !attribute_old.is_undefined() || !filter.is_undefined()),
        character_data: wanted(&data, !data_old.is_undefined()),
        attribute_old: attribute_old.to_boolean(),
        data_old: data_old.to_boolean(),
        filter: match filter {
            JsValue::Undefined => None,
            list => Some((0..list.get_property("length").to_number() as usize)
                .map(|index| list.get_property(&alloc::format!("{index}")).to_js_string()).collect()),
        },
    };
    if !options.child_list && !options.attributes && !options.character_data {
        Err("The options must ask for childList, attributes or characterData")
    } else if !options.attributes && (options.attribute_old || options.filter.is_some()) {
        Err("attributeOldValue and attributeFilter need attributes")
    } else if !options.character_data && options.data_old {
        Err("characterDataOldValue needs characterData")
    } else {
        Ok(options)
    }
}

fn observe(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let target = args.first().cloned().unwrap_or(JsValue::Undefined);
    let node = target.is_object() && !vm.get_property_invoking_getter(&target, "nodeType").is_undefined();
    let options = if node {
        read_options(vm, args.get(1).unwrap_or(&JsValue::Undefined))
    } else {
        Err("MutationObserver.observe requires a node")
    };
    let options = match options {
        Ok(options) => Rc::new(options),
        Err(message) => {
            vm.throw_native(vm.make_type_error(message));
            return JsValue::Undefined;
        }
    };
    // What was written before does not concern this observer.
    flush(vm);
    let observer = vm.current_this.clone();
    let late = vm.event_loop.late.clone();
    let Some(bridge) = super::get_bridge(vm) else {
        return JsValue::Undefined;
    };
    let mut list = bridge.observers.borrow_mut();
    list.late = Some(late);
    list.watches.retain(|entry| !entry.observer.strict_eq(&observer) || !entry.target.strict_eq(&target));
    list.watches.push(Watch { observer, target, options, transient: false });
    JsValue::Undefined
}

fn disconnect(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    flush(vm);
    let owner = vm.current_this.clone();
    if let Some(bridge) = super::get_bridge(vm) {
        let mut list = bridge.observers.borrow_mut();
        list.watches.retain(|entry| !entry.observer.strict_eq(&owner));
        list.take(&owner);
    }
    JsValue::Undefined
}

fn notify(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    flush(vm);
    let Some(bridge) = super::get_bridge(vm) else {
        return JsValue::Undefined;
    };
    let state = bridge.observers.clone();
    let owners = {
        let mut queue = state.borrow_mut();
        queue.scheduled = false;
        queue.watches.retain(|entry| !entry.transient);
        queue.pending.iter().map(|(owner, _)| owner.clone()).collect::<Vec<_>>()
    };
    // A previous callback may have disconnected another observer, taken its
    // records or appended new ones. Drain each list just before calling it.
    for observer in owners {
        let records = {
            let mut queue = state.borrow_mut();
            let records = queue.take(&observer);
            queue.pending.retain(|(owner, _)| !owner.strict_eq(&observer));
            records
        };
        if !records.is_empty() {
            let records = records.into_iter().map(|record| record.into_value(vm)).collect();
            let callback = observer.get_property("__callback");
            vm.call_value(&callback, &[JsValue::new_array(records), observer.clone()], observer);
        }
    }
    JsValue::Undefined
}

/// Turn the noted writes into records.
fn flush(vm: &mut Vm) {
    let Some(state) = active(vm) else { return };
    let writes = core::mem::take(&mut state.borrow_mut().writes);
    for write in writes {
        let target = super::element::make_element(vm, write.node);
        attribute_changed(vm, &state, &target, &write.attribute, &write.old);
    }
}

/// The observers of a change with whether they want the old value.
fn interested(vm: &mut Vm, state: &RefCell<Queue>, target: &JsValue, kind: Kind, attribute: &str) -> Vec<(JsValue, bool)> {
    let watches: Vec<_> = state.borrow().watches.iter().filter(|watch| watch.options.wants(kind, attribute))
        .map(|watch| (watch.observer.clone(), watch.target.clone(), watch.options.clone())).collect();
    let mut found: Vec<(JsValue, bool)> = Vec::new();
    let mut note = |node: &JsValue, own: bool| {
        for (observer, root, options) in &watches {
            if (own || options.subtree) && root.strict_eq(node) {
                let old = options.wants_old(kind);
                match found.iter_mut().find(|(other, _)| other.strict_eq(observer)) {
                    Some((_, needed)) => *needed |= old,
                    None => found.push((observer.clone(), old)),
                }
            }
        }
    };
    note(target, true);
    if watches.iter().any(|(_, _, options)| options.subtree) {
        let mut node = target.clone();
        for _ in 0..4096 {
            node = super::element::live_parent(vm, &node);
            if !node.is_object() {
                break;
            }
            note(&node, false);
        }
    }
    found
}

fn schedule(vm: &mut Vm, queue: &mut Queue) {
    if !core::mem::replace(&mut queue.scheduled, true) {
        vm.enqueue_microtask(native_fn("notifyMutationObservers", notify), Vec::new());
    }
}

/// The list of an observer, in the order of the first record.
fn records<'a>(queue: &'a mut Queue, observer: &JsValue) -> &'a mut Vec<Record> {
    let at = queue.pending.iter().position(|(owner, _)| owner.strict_eq(observer)).unwrap_or_else(|| {
        queue.pending.push((observer.clone(), Vec::new()));
        queue.pending.len() - 1
    });
    &mut queue.pending[at].1
}

fn value_changed(vm: &mut Vm, state: &RefCell<Queue>, kind: Kind, target: &JsValue, attribute: &str, old: impl Fn(&mut Vm) -> JsValue) {
    for (observer, wants_old) in interested(vm, state, target, kind, attribute) {
        let old = if wants_old { old(vm) } else { JsValue::Null };
        let mut queue = state.borrow_mut();
        schedule(vm, &mut queue);
        records(&mut queue, &observer).push(Record {
            kind,
            target: target.clone(),
            attribute: attribute.into(),
            old,
            added: Vec::new(),
            removed: Vec::new(),
            previous: JsValue::Null,
            next: JsValue::Null,
            group: 0,
        });
    }
}

fn attribute_changed(vm: &mut Vm, state: &RefCell<Queue>, target: &JsValue, name: &str, old: &JsValue) {
    value_changed(vm, state, Kind::Attributes, target, name, |_| old.clone());
}

/// An attribute gets a value or goes. `old` is null if it was not there.
pub(super) fn attribute(vm: &mut Vm, target: &JsValue, name: &str, old: &JsValue) {
    let Some(state) = active(vm) else { return };
    flush(vm);
    if name.bytes().any(|byte| byte.is_ascii_uppercase()) {
        attribute_changed(vm, &state, target, &name.to_ascii_lowercase(), old);
    } else {
        attribute_changed(vm, &state, target, name, old);
    }
}

/// The text of the current node is about to change.
pub(super) fn text(vm: &mut Vm, id: i64) {
    let Some(state) = active(vm) else { return };
    flush(vm);
    let target = vm.current_this.clone();
    value_changed(vm, &state, Kind::CharacterData, &target, "", |vm| match target.get_property("__dom_prop_textContent") {
        JsValue::Undefined => JsValue::String(super::read_text_content(vm, id).into()),
        value => value,
    });
}

/// Pass a change of children to `update` with the group and the records of
/// each observer.
fn children_changed(vm: &mut Vm, parent: &JsValue, update: impl Fn(&mut Vec<Record>, u32)) {
    let Some(state) = active(vm) else { return };
    flush(vm);
    for (observer, _) in interested(vm, &state, parent, Kind::ChildList, "") {
        let mut queue = state.borrow_mut();
        schedule(vm, &mut queue);
        let group = queue.group;
        update(records(&mut queue, &observer), group);
    }
}

fn child_record(parent: &JsValue, previous: &JsValue, next: &JsValue, group: u32) -> Record {
    Record {
        kind: Kind::ChildList,
        target: parent.clone(),
        attribute: String::new(),
        old: JsValue::Null,
        added: Vec::new(),
        removed: Vec::new(),
        previous: previous.clone(),
        next: next.clone(),
        group,
    }
}

fn same_group<'a>(list: &'a mut [Record], parent: &JsValue, group: u32) -> Option<&'a mut Record> {
    list.iter_mut().rev().find(|record| group != 0 && record.group == group && record.target.strict_eq(parent))
}

/// `child` is now between `previous` and `next`.
pub(super) fn inserted(vm: &mut Vm, parent: &JsValue, child: &JsValue, previous: &JsValue, next: &JsValue) {
    children_changed(vm, parent, |list, group| {
        if let Some(record) = same_group(list, parent, group) {
            if record.added.last().unwrap_or(&record.previous).strict_eq(previous) {
                record.added.push(child.clone());
                return;
            }
        }
        let mut record = child_record(parent, previous, next, group);
        record.added.push(child.clone());
        list.push(record);
    });
}

/// `child` was between `previous` and `next`. A node that moves elsewhere is
/// `moving`, which stands for itself.
pub(super) fn removed(vm: &mut Vm, parent: &JsValue, child: &JsValue, previous: &JsValue, next: &JsValue, moving: bool) {
    children_changed(vm, parent, |list, group| {
        let group = if moving { 0 } else { group };
        if let Some(record) = same_group(list, parent, group) {
            // New nodes went in before or after the one they replace.
            let after = record.next.strict_eq(child);
            if after || record.previous.strict_eq(child) {
                *(if after { &mut record.next } else { &mut record.previous }) = if after { next.clone() } else { previous.clone() };
                record.removed.push(child.clone());
                return;
            }
        }
        let mut record = child_record(parent, previous, next, group);
        record.removed.push(child.clone());
        list.push(record);
    });
    follow(vm, parent, child);
}

/// All children go at once.
pub(super) fn cleared(vm: &mut Vm, parent: &JsValue, children: &[JsValue]) {
    if children.is_empty() {
        return;
    }
    children_changed(vm, parent, |list, group| {
        let mut record = child_record(parent, &JsValue::Null, &JsValue::Null, group);
        record.removed.extend_from_slice(children);
        list.push(record);
    });
    for child in children {
        follow(vm, parent, child);
    }
}

/// Who watched the removed part through its parent does so until the next
/// notification.
fn follow(vm: &mut Vm, parent: &JsValue, child: &JsValue) {
    let Some(state) = active(vm) else { return };
    let roots: Vec<_> = state.borrow().watches.iter().filter(|watch| watch.options.subtree)
        .map(|watch| (watch.observer.clone(), watch.target.clone(), watch.options.clone())).collect();
    if roots.is_empty() || child.get_property("nodeType").to_number() != 1. {
        return;
    }
    let mut node = parent.clone();
    for _ in 0..4096 {
        for (observer, _, options) in roots.iter().filter(|(_, root, _)| root.strict_eq(&node)) {
            let mut queue = state.borrow_mut();
            schedule(vm, &mut queue);
            queue.watches.push(Watch { observer: observer.clone(), target: child.clone(), options: options.clone(), transient: true });
        }
        node = super::element::live_parent(vm, &node);
        if !node.is_object() {
            break;
        }
    }
}
