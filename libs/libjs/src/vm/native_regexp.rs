// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! RegExp built-in object and prototype methods.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;

use super::Vm;
use crate::collection::Slot;
use crate::regexp::{Regex, RegexFlags};
use crate::units;
use crate::value::*;

/// Internal tag for RegExp objects.
pub const REGEXP_TAG: &str = "__regexp__";

const LAST_INDEX_KEY: &str = "lastIndex";

/// Names of the properties of expressions and of their results. Every result
/// shares them.
pub(super) struct Names {
    last_index: JsStr,
    index: JsStr,
    input: JsStr,
    groups: JsStr,
}

impl Default for Names {
    fn default() -> Self {
        let name = |text: &str| JsStr::from(String::from(text));
        Self { last_index: name(LAST_INDEX_KEY), index: name("index"), input: name("input"), groups: name("groups") }
    }
}

/// Matchers by source, then by flags. A literal is evaluated every time its
/// function runs, but its meaning never changes.
pub(super) type Patterns = BTreeMap<String, Vec<(String, Rc<Regex>)>>;

/// Sources to remember. Pages that build expressions from data start over.
const PATTERN_LIMIT: usize = 1024;

fn compile(vm: &Vm, pattern: &str, flags: &str) -> Result<Rc<Regex>, String> {
    let mut patterns = vm.patterns.borrow_mut();
    if let Some(known) = patterns.get(pattern) {
        if let Some((_, regex)) = known.iter().find(|(other, _)| other == flags) {
            return Ok(regex.clone());
        }
    }
    // Pages try letters out to learn what the engine can do, so a letter that
    // means nothing must not pass (ECMA-262, 22.2.3.3).
    let known = |letter: char| FLAGS.iter().any(|(own, _, _)| *own == letter);
    let twice = flags.char_indices().any(|(at, letter)| flags[..at].contains(letter));
    if twice || !flags.chars().all(known) || (flags.contains('u') && flags.contains('v')) {
        return Err(alloc::format!("Invalid flags supplied to RegExp constructor '{flags}'"));
    }
    let regex = Rc::new(Regex::new(pattern, flags)?);
    if patterns.len() >= PATTERN_LIMIT {
        patterns.clear();
    }
    patterns
        .entry(String::from(pattern))
        .or_default()
        .push((String::from(flags), regex.clone()));
    Ok(regex)
}

/// The message of the SyntaxError for a wrong literal.
pub fn check(vm: &Vm, pattern: &str, flags: &str) -> Result<(), String> {
    compile(vm, pattern, flags).map(|_| ())
}

/// Create a RegExp object from pattern and flags strings.
pub fn create_regexp_object(vm: &Vm, pattern: &str, flags: &str) -> JsValue {
    // An expression with an error matches the empty string.
    let Ok(regex) = compile(vm, pattern, flags).or_else(|_| compile(vm, "(?:)", "")) else {
        return JsValue::Undefined;
    };

    let mut obj = JsObject::with_tag(REGEXP_TAG);
    obj.prototype = Some(vm.regexp_proto.clone());
    obj.set_hidden(String::from(LAST_INDEX_KEY), JsValue::Number(0.0));
    obj.collection = Some(Slot::Pattern(regex));

    JsValue::Object(Rc::new(RefCell::new(obj)))
}

/// The matcher of a RegExp object.
pub fn get_regex(val: &JsValue) -> Option<Rc<Regex>> {
    let JsValue::Object(obj) = val else { return None };
    match &obj.borrow().collection {
        Some(Slot::Pattern(regex)) => Some(regex.clone()),
        _ => None,
    }
}

/// Source and flags of a RegExp object.
pub(super) fn parts(value: &JsValue) -> Option<(String, String)> {
    get_regex(value).map(|regex| (regex.source.clone(), flag_text(&regex)))
}

fn get_last_index(val: &JsValue) -> usize {
    if let JsValue::Object(obj) = val {
        let o = obj.borrow();
        match o.get(LAST_INDEX_KEY) {
            JsValue::Number(n) if n >= 0.0 => n as usize,
            _ => 0,
        }
    } else {
        0
    }
}

fn set_last_index(vm: &Vm, val: &JsValue, idx: usize) {
    if let JsValue::Object(obj) = val {
        obj.borrow_mut().set_key(vm.regexp_names.last_index.clone(), JsValue::Number(idx as f64));
    }
}

fn is_global_or_sticky(val: &JsValue) -> bool {
    get_regex(val).is_some_and(|regex| regex.flags.global || regex.flags.sticky)
}

/// The flags in the order of the specification.
const FLAGS: [(char, &str, fn(&RegexFlags) -> bool); 8] = [
    ('d', "hasIndices", |f| f.has_indices),
    ('g', "global", |f| f.global),
    ('i', "ignoreCase", |f| f.ignore_case),
    ('m', "multiline", |f| f.multiline),
    ('s', "dotAll", |f| f.dot_all),
    ('u', "unicode", |f| f.unicode && !f.unicode_sets),
    ('v', "unicodeSets", |f| f.unicode_sets),
    ('y', "sticky", |f| f.sticky),
];

fn flag_text(regex: &Regex) -> String {
    FLAGS.iter().filter(|(_, _, read)| read(&regex.flags)).map(|(letter, _, _)| *letter).collect()
}

/// The pattern as it can stand between two slashes.
fn source_text(regex: &Regex) -> String {
    if regex.source.is_empty() {
        return String::from("(?:)");
    }
    let mut text = String::with_capacity(regex.source.len());
    let (mut class, mut escaped) = (false, false);
    for letter in regex.source.chars() {
        match letter {
            '/' if !escaped && !class => text.push_str("\\/"),
            '\n' => text.push_str(if escaped { "n" } else { "\\n" }),
            '\r' => text.push_str(if escaped { "r" } else { "\\r" }),
            _ => text.push(letter),
        }
        if !escaped && (letter == '[' || letter == ']') {
            class = letter == '[';
        }
        escaped = letter == '\\' && !escaped;
    }
    text
}

/// `source`, `flags` and one accessor for every flag. The prototype itself
/// answers as well; any other receiver without a pattern is an error.
pub(super) fn install_accessors(proto: &mut JsObject) {
    fn read(vm: &mut Vm, on_prototype: &str, get: impl Fn(&Regex) -> JsValue) -> JsValue {
        let this = vm.current_this.clone();
        if let Some(regex) = get_regex(&this) {
            return get(&regex);
        }
        if matches!(&this, JsValue::Object(object) if Rc::ptr_eq(object, &vm.regexp_proto)) {
            return if on_prototype.is_empty() { JsValue::Undefined } else { JsValue::String(String::from(on_prototype).into()) };
        }
        vm.throw_native(vm.make_type_error("RegExp accessor called on incompatible receiver"));
        JsValue::Undefined
    }
    /// Reads the single flags from any object, as the specification asks.
    fn flags(vm: &mut Vm, _: &[JsValue]) -> JsValue {
        let this = vm.current_this.clone();
        if !matches!(this, JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)) {
            vm.throw_native(vm.make_type_error("RegExp.prototype.flags called on incompatible receiver"));
            return JsValue::Undefined;
        }
        let mut text = String::new();
        for (letter, name, _) in FLAGS {
            if vm.get_property_invoking_getter(&this, name).to_boolean() {
                text.push(letter);
            }
            if vm.pending_exception.is_some() || vm.last_exception.is_some() {
                return JsValue::Undefined;
            }
        }
        JsValue::String(text.into())
    }
    macro_rules! flag {
        ($($index:literal)*) => {
            [$((FLAGS[$index].1, |vm: &mut Vm, _: &[JsValue]| read(vm, "", |regex| JsValue::Bool(FLAGS[$index].2(&regex.flags)))),)*]
        };
    }
    type Getter = fn(&mut Vm, &[JsValue]) -> JsValue;
    let list: [(&str, Getter); 8] = flag!(0 1 2 3 4 5 6 7);
    let texts: [(&str, Getter); 2] = [
        ("source", |vm, _| read(vm, "(?:)", |regex| JsValue::String(source_text(regex).into()))),
        ("flags", flags),
    ];
    for (name, getter) in list.into_iter().chain(texts) {
        let mut property = Property::accessor(Some(super::native_fn(&format!("get {name}"), getter)), None);
        property.enumerable = false;
        property.configurable = true;
        proto.properties.insert(name.into(), property);
    }
}

/// The pattern of an argument that is no expression. Without one everything matches.
fn pattern_text(vm: &mut Vm, arg: &JsValue) -> Option<String> {
    if arg.is_undefined() { Some(String::new()) } else { super::native_string::arg_to_string_checked(vm, arg) }
}

fn subject_text(vm: &Vm) -> JsStr {
    match &vm.current_this {
        JsValue::String(text) => text.clone(),
        other => other.to_js_string().into(),
    }
}

/// `text` taken apart for `regex`, kept for the next call on the same text.
fn subject(vm: &mut Vm, text: &JsStr, regex: &crate::regexp::Regex) -> Rc<crate::regexp::Subject> {
    let unicode = regex.flags.unicode;
    match &vm.last_subject {
        Some(last) if last.is(text, unicode) => last.clone(),
        _ => {
            let subject = Rc::new(crate::regexp::Subject::new(text.clone(), unicode));
            vm.last_subject = Some(subject.clone());
            subject
        }
    }
}

/// Remember a match for the static members of `RegExp`.
fn remember(vm: &mut Vm, input: &JsStr, groups: Vec<Option<(usize, usize)>>) {
    vm.last_match = Some((input.clone(), groups));
}

/// `RegExp.$1` and its relatives (proposal-regexp-legacy-features).
pub(super) fn install_last_match(vm: &mut Vm) {
    let JsValue::Function(constructor) = vm.get_global("RegExp") else { return };
    let mut constructor = constructor.borrow_mut();
    let names = [("lastMatch", 0), ("$&", 0), ("input", 10), ("$_", 10), ("lastParen", 11), ("$+", 11),
        ("leftContext", 12), ("$`", 12), ("rightContext", 13), ("$'", 13)];
    let groups = ["$1", "$2", "$3", "$4", "$5", "$6", "$7", "$8", "$9"].into_iter().zip(1..);
    for (name, part) in names.into_iter().chain(groups) {
        let getter = super::native_fn(name, last_match_part);
        if let JsValue::Function(getter) = &getter {
            getter.borrow_mut().bound_args.push(JsValue::Number(part as f64));
        }
        constructor.own_props.insert(format!("__get_{name}"), getter);
    }
}

fn last_match_part(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let part = args.first().map_or(0, |part| part.to_number() as usize);
    let Some((input, groups)) = &vm.last_match else { return JsValue::String("".into()) };
    let whole = groups.first().copied().flatten().unwrap_or_default();
    let range = match part {
        10 => return JsValue::String(input.clone()),
        11 => groups.iter().skip(1).last().copied().flatten(),
        12 => Some((0, whole.0)),
        13 => Some((whole.1, usize::MAX)),
        _ => groups.get(part).copied().flatten(),
    };
    JsValue::String(range.map_or_else(String::new, |(start, end)| input.unit_slice(start, end)).into())
}

/// Build a match result array (like `exec` returns).
fn build_exec_result(vm: &Vm, regex: &Regex, m: &crate::regexp::Match, input: &JsStr) -> JsValue {
    let text = |range: (usize, usize)| JsValue::String(input.unit_slice(range.0, range.1).into());
    let groups = m.groups.iter().map(|group| group.map_or(JsValue::Undefined, text)).collect();
    let mut result = JsArray::from_vec(groups);

    let named = named_values(m, &result);
    let names = &vm.regexp_names;
    result.properties.expect(3);
    for (name, value) in [
        (&names.index, JsValue::Number(m.start as f64)),
        (&names.input, JsValue::String(input.clone())),
        (&names.groups, named),
    ] {
        result.properties.insert_key(name.clone(), Property::data(value));
    }
    if regex.flags.has_indices {
        let place = |(start, end): (usize, usize)| JsValue::new_array(vec![JsValue::Number(start as f64), JsValue::Number(end as f64)]);
        let places = m.groups.iter().map(|group| group.map_or(JsValue::Undefined, place)).collect();
        let mut places = JsArray::from_vec(places);
        let named = named_values(m, &places);
        places.properties.insert_key(names.groups.clone(), Property::data(named));
        let places = JsValue::Array(Rc::new(RefCell::new(places)));
        result.properties.insert("indices".into(), Property::data(places));
    }
    JsValue::Array(Rc::new(RefCell::new(result)))
}

/// The entries of `list` that belong to groups with a name.
fn named_values(m: &crate::regexp::Match, list: &JsArray) -> JsValue {
    if m.named_groups.is_empty() {
        return JsValue::Undefined;
    }
    let named = JsValue::new_object();
    for (name, index) in &m.named_groups {
        named.set_property(name.clone(), list.get(*index as usize));
    }
    named
}

// ── RegExp.prototype methods ──

/// `RegExp.prototype.test(string)`
pub fn regexp_test(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let this = vm.current_this.clone();
    let Some(input) = super::native_string::arg_to_text_checked(vm, args.first().unwrap_or(&JsValue::Undefined))
        else {return JsValue::Undefined;};
    let regex = match get_regex(&this) {
        Some(r) => r,
        None => return JsValue::Bool(false),
    };

    let start = if is_global_or_sticky(&this) {
        get_last_index(&this)
    } else {
        0
    };
    let found = regex.exec_on(&subject(vm, &input, &regex), start);
    if is_global_or_sticky(&this) {
        set_last_index(vm, &this, found.as_ref().map_or(0, |m| m.end));
    }
    let matched = found.is_some();
    if let Some(found) = found {
        remember(vm, &input, found.groups);
    }
    JsValue::Bool(matched)
}

/// `RegExp.prototype.exec(string)`
pub fn regexp_exec(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let this = vm.current_this.clone();
    let Some(input) = super::native_string::arg_to_text_checked(vm, args.first().unwrap_or(&JsValue::Undefined))
        else {return JsValue::Undefined;};
    let regex = match get_regex(&this) {
        Some(r) => r,
        None => return JsValue::Null,
    };

    let start = if is_global_or_sticky(&this) {
        get_last_index(&this)
    } else {
        0
    };
    match regex.exec_on(&subject(vm, &input, &regex), start) {
        Some(m) => {
            if is_global_or_sticky(&this) {
                set_last_index(vm, &this, m.end);
            }
            let result = build_exec_result(vm, &regex, &m, &input);
            remember(vm, &input, m.groups);
            result
        }
        None => {
            if is_global_or_sticky(&this) {
                set_last_index(vm, &this, 0);
            }
            JsValue::Null
        }
    }
}

/// `RegExp.prototype.toString()`
pub fn regexp_to_string(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let this = vm.current_this.clone();
    match get_regex(&this) {
        Some(regex) => JsValue::String(format!("/{}/{}", source_text(&regex), flag_text(&regex)).into()),
        None => JsValue::String(String::from("/(?:)/").into()),
    }
}

/// `RegExp.prototype[Symbol.replace](string, replaceValue)`.
pub fn regexp_symbol_replace(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let regexp = vm.current_this.clone();
    let Some(input) = super::native_string::arg_to_text_checked(vm, args.first().unwrap_or(&JsValue::Undefined))
        else { return JsValue::Undefined };
    let replacement = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let saved_this = vm.current_this.clone();
    vm.current_this = JsValue::String(input);
    let result = string_replace_regexp(vm, &[regexp, replacement]);
    vm.current_this = saved_this;
    result
}

/// `RegExp.prototype[Symbol.match](string)`.
pub fn regexp_symbol_match(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let regexp = vm.current_this.clone();
    let Some(input) = super::native_string::arg_to_text_checked(vm, args.first().unwrap_or(&JsValue::Undefined))
        else { return JsValue::Undefined };
    let regex = match get_regex(&regexp) {
        Some(r) => r,
        None => return JsValue::Null,
    };

    if regex.flags.global {
        let matches = regex.all_in(&subject(vm, &input, &regex));
        if matches.is_empty() {
            return JsValue::Null;
        }
        let elements: Vec<JsValue> = matches
            .iter()
            .map(|m| JsValue::String(m.full_match(&input).into()))
            .collect();
        JsValue::new_array(elements)
    } else {
        match regex.exec_on(&subject(vm, &input, &regex), 0) {
            Some(m) => build_exec_result(vm, &regex, &m, &input),
            None => JsValue::Null,
        }
    }
}

/// Run one of the string functions below with the expression as argument.
fn with_subject(vm: &mut Vm, args: &[JsValue], run: fn(&mut Vm, &[JsValue]) -> JsValue) -> JsValue {
    let regexp = vm.current_this.clone();
    if get_regex(&regexp).is_none() {
        let error = vm.make_type_error("The receiver is not a RegExp");
        vm.throw_native(error);
        return JsValue::Undefined;
    }
    let Some(input) = super::native_string::arg_to_text_checked(vm, args.first().unwrap_or(&JsValue::Undefined))
        else { return JsValue::Undefined };
    let mut call = vec![regexp.clone()];
    call.extend_from_slice(args.get(1..).unwrap_or(&[]));
    vm.current_this = JsValue::String(input);
    let result = run(vm, &call);
    vm.current_this = regexp;
    result
}

/// `RegExp.prototype[Symbol.split](string, limit)`.
pub fn regexp_symbol_split(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    with_subject(vm, args, string_split_regexp)
}

/// `RegExp.prototype[Symbol.search](string)`.
pub fn regexp_symbol_search(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    with_subject(vm, args, search)
}

/// `RegExp.prototype[Symbol.matchAll](string)`.
pub fn regexp_symbol_match_all(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    with_subject(vm, args, match_all)
}

// ── RegExp constructor ──

/// `RegExp(pattern, flags)` / `new RegExp(pattern, flags)`
pub fn regexp_constructor(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let given = |at: usize| args.get(at).filter(|value| !matches!(value, JsValue::Undefined));
    let template = args.first().and_then(get_regex);
    let pattern = match (&template, given(0)) {
        (Some(regex), _) => regex.source.clone(),
        (None, None) => String::new(),
        (None, Some(value)) => match vm.string_of(value) {
            Some(text) => text,
            None => return JsValue::Undefined,
        },
    };
    let flags = match (given(1), &template) {
        (Some(value), _) => match vm.string_of(value) {
            Some(text) => text,
            None => return JsValue::Undefined,
        },
        (None, Some(regex)) => flag_text(regex),
        (None, None) => String::new(),
    };
    if let Err(message) = check(vm, &pattern, &flags) {
        let error = vm.make_syntax_error(&message);
        vm.throw_native(error);
        return JsValue::Undefined;
    }
    create_regexp_object(vm, &pattern, &flags)
}

// ── String methods that use RegExp ──

/// Per ECMA §22.1.3.{11,15,17,21}: the String.prototype.{match,replace,search,split,matchAll}
/// methods must first call GetMethod(arg, well-known symbol). If a callable
/// is returned, dispatch to it. Otherwise fall through to the regex-based path.
///
/// Returns Some(result) if dispatched (caller should return immediately).
/// Returns None if no custom method was found and the caller should continue.
fn dispatch_well_known(vm: &mut Vm, args: &[JsValue], sym_key: &str) -> Option<JsValue> {
    let arg = args.first()?;
    if !matches!(arg, JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)) {
        return None;
    }
    let arg_clone = arg.clone();
    let method = vm.get_property_invoking_getter(&arg_clone, sym_key);
    if vm.pending_exception.is_some() {
        return Some(JsValue::Undefined);
    }
    if !method.is_function() {
        return None;
    }
    // ToString(this) — propagate exceptions from the receiver coercion.
    let this_str = match super::native_string::this_string_checked(vm) {
        Some(s) => JsValue::String(s.into()),
        None => return Some(JsValue::Undefined),
    };
    let result = vm.call_value(&method, &[this_str], arg_clone);
    if let Some(exc) = vm.last_exception.take() {
        vm.pending_exception = Some(exc);
        return Some(JsValue::Undefined);
    }
    if vm.pending_exception.is_some() {
        return Some(JsValue::Undefined);
    }
    Some(result)
}

/// Implements `String.prototype.match(regexp)`
pub fn string_match(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if let Some(r) = dispatch_well_known(vm, args, super::native_symbol::WELL_KNOWN_MATCH) {
        return r;
    }
    let this_str = subject_text(vm);
    let arg = args.first().cloned().unwrap_or(JsValue::Undefined);

    let regex = match get_regex(&arg) {
        Some(regex) => regex,
        None => {
            let Some(pattern) = pattern_text(vm, &arg) else { return JsValue::Undefined };
            match compile(vm, &pattern, "").ok() {
                Some(regex) => regex,
                None => return JsValue::Null,
            }
        }
    };

    if regex.flags.global {
        // Global: return array of all matches
        let matches = regex.all_in(&subject(vm, &this_str, &regex));
        if matches.is_empty() {
            return JsValue::Null;
        }
        let elements: Vec<JsValue> = matches
            .iter()
            .map(|m| JsValue::String(m.full_match(&this_str).into()))
            .collect();
        JsValue::new_array(elements)
    } else {
        // Non-global: return first exec result
        match regex.exec_on(&subject(vm, &this_str, &regex), 0) {
            Some(m) => {
                let result = build_exec_result(vm, &regex, &m, &this_str);
                remember(vm, &this_str, m.groups);
                result
            }
            None => JsValue::Null,
        }
    }
}

/// Implements `String.prototype.search(regexp)`
pub fn string_search(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if let Some(r) = dispatch_well_known(vm, args, super::native_symbol::WELL_KNOWN_SEARCH) {
        return r;
    }
    search(vm, args)
}

fn search(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let this_str = subject_text(vm);
    let arg = args.first().cloned().unwrap_or(JsValue::Undefined);

    let regex = match &arg {
        JsValue::Object(obj) if obj.borrow().internal_tag.as_deref() == Some(REGEXP_TAG) => {
            get_regex(&arg)
        }
        _ => {
            let Some(pattern) = pattern_text(vm, &arg) else { return JsValue::Undefined };
            compile(vm, &pattern, "").ok()
        }
    };

    match regex {
        Some(r) => match r.exec_on(&subject(vm, &this_str, &r), 0) {
            Some(m) => JsValue::Number(m.start as f64),
            None => JsValue::Number(-1.0),
        },
        None => JsValue::Number(-1.0),
    }
}

/// Implements `String.prototype.replace(searchValue, replaceValue)` with RegExp support.
pub fn string_replace_regexp(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let this_str = subject_text(vm);
    let search = args.first().cloned().unwrap_or(JsValue::Undefined);
    let replace_arg = args.get(1).cloned().unwrap_or(JsValue::Undefined);

    // Check if search is a RegExp
    let is_regexp = if let JsValue::Object(obj) = &search {
        obj.borrow().internal_tag.as_deref() == Some(REGEXP_TAG)
    } else {
        false
    };

    if !is_regexp {
        // Delegate to plain string replace (original behavior)
        return JsValue::Undefined; // Sentinel: caller handles non-regexp case
    }

    let regex = match get_regex(&search) {
        Some(r) => r,
        None => return JsValue::String(this_str.into()),
    };

    let functional = replace_arg.is_function();
    let replace_str = if functional { Some(String::new()) } else { super::native_string::arg_to_string_checked(vm, &replace_arg) };
    let Some(replace_str) = replace_str else { return JsValue::Undefined };
    // Finish matching before invoking user callbacks, which can mutate
    // lastIndex or run the same expression recursively.
    let matches = if regex.flags.global {
        set_last_index(vm, &search, 0);
        regex.all_in(&subject(vm, &this_str, &regex))
    } else {
        regex.exec_on(&subject(vm, &this_str, &regex), 0).into_iter().collect()
    };
    if matches.is_empty() {
        return JsValue::String(this_str.into());
    }
    if let Some(last) = matches.last() {
        remember(vm, &this_str, last.groups.clone());
    }
    // In ASCII text all places are bytes.
    let chars = (!this_str.is_ascii()).then(|| units::unit_vec(&this_str));
    let copy = |out: &mut String, start: usize, end: usize| match &chars {
        None => out.push_str(&this_str[start..end]),
        Some(chars) => chars[start..end].iter().for_each(|&c| units::push(out, c)),
    };
    let mut result = String::with_capacity(this_str.len());
    let mut last_end = 0usize;
    for m in &matches {
        copy(&mut result, last_end, m.start);
        if functional {
            let mut args = Vec::with_capacity(m.groups.len() + 3);
            for group in &m.groups {
                args.push(group.map_or(JsValue::Undefined, |(start, end)| {
                    let mut text = String::with_capacity(end - start);
                    copy(&mut text, start, end);
                    JsValue::String(text.into())
                }));
            }
            args.push(JsValue::Number(m.start as f64));
            args.push(JsValue::String(this_str.clone().into()));
            if !m.named_groups.is_empty() {
                let groups = JsValue::new_object();
                for (name, index) in &m.named_groups {
                    groups.set_property(name.clone(), args[*index as usize].clone());
                }
                args.push(groups);
            }
            let value = vm.call_value(&replace_arg, &args, JsValue::Undefined);
            if let Some(exception) = vm.last_exception.take() {
                vm.pending_exception = Some(exception);
            }
            if vm.pending_exception.is_some() {
                return JsValue::Undefined;
            }
            let Some(value) = super::native_string::arg_to_string_checked(vm, &value) else { return JsValue::Undefined };
            units::append(&mut result, &value);
        } else {
            apply_replacement(&mut result, &replace_str, m, &this_str);
        }
        last_end = m.end;
    }
    copy(&mut result, last_end, chars.as_ref().map_or(this_str.len(), Vec::len));
    JsValue::String(result.into())
}

/// Implements `String.prototype.split(separator)` with RegExp support.
pub fn string_split_regexp(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let this_str = subject_text(vm);
    let sep = args.first().cloned().unwrap_or(JsValue::Undefined);
    let limit = args.get(1).filter(|v| !v.is_undefined())
        .map_or(u32::MAX, |v| super::native_math::to_uint32(v.to_number())) as usize;

    let is_regexp = if let JsValue::Object(obj) = &sep {
        obj.borrow().internal_tag.as_deref() == Some(REGEXP_TAG)
    } else {
        false
    };

    if !is_regexp {
        return JsValue::Undefined; // Sentinel: caller handles non-regexp case
    }

    let regex = match get_regex(&sep) {
        Some(r) => r,
        None => return JsValue::new_array(vec![JsValue::String(this_str.into())]),
    };

    if limit == 0 || (this_str.is_empty() && regex.test("",0)) {
        return JsValue::new_array(Vec::new());
    }
    let subject = subject(vm, &this_str, &regex);
    let mut result = Vec::new();
    let mut last_end = 0usize;
    regex.split_matches(&subject, |start, end, captures| {
        result.push(JsValue::String(subject.slice(last_end, start).into()));
        for capture in captures {
            if result.len() >= limit { return false; }
            result.push(match capture {
                Some((a,b)) => JsValue::String(subject.slice(a, b).into()),
                None => JsValue::Undefined,
            });
        }
        last_end=end;
        result.len() < limit
    });
    if result.len() < limit {
        result.push(JsValue::String(subject.slice(last_end, subject.len()).into()));
    }

    JsValue::new_array(result)
}

/// Apply $-substitution patterns in replacement string.
pub(super) fn apply_replacement(out: &mut String, replace: &str, m: &crate::regexp::Match, input: &JsStr) {
    if !replace.contains('$') {
        units::append(out, replace);
        return;
    }
    let chars: Vec<char> = replace.chars().collect();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        if chars[i] == '$' && i + 1 < len {
            match chars[i + 1] {
                '$' => {
                    out.push('$');
                    i += 2;
                }
                '&' => {
                    units::append(out, &m.full_match(input));
                    i += 2;
                }
                '`' => {
                    // Text before match
                    units::append(out, &input.unit_slice(0, m.start));
                    i += 2;
                }
                '\'' => {
                    // Text after match
                    units::append(out, &input.unit_slice(m.end, usize::MAX));
                    i += 2;
                }
                d if d >= '1' && d <= '9' => {
                    // $1..$9 or $10..$99
                    let mut n = (d as u32 - '0' as u32) as usize;
                    i += 2;
                    if i < len && chars[i] >= '0' && chars[i] <= '9' {
                        let n2 = n * 10 + (chars[i] as u32 - '0' as u32) as usize;
                        if n2 <= m.groups.len().saturating_sub(1) {
                            n = n2;
                            i += 1;
                        }
                    }
                    // Without such a group the text stays as it is.
                    if n == 0 || n >= m.groups.len() {
                        out.push('$');
                        out.extend(&chars[i - 1..i]);
                    } else if let Some(s) = m.group(n, input) {
                        units::append(out, &s);
                    }
                }
                '<' if !m.named_groups.is_empty() && chars[i..].contains(&'>') => {
                    let end = i + chars[i..].iter().position(|&c| c == '>').unwrap_or(0);
                    let name: String = chars[i + 2..end].iter().collect();
                    let group = m.named_groups.iter().find(|(known, _)| *known == name);
                    if let Some(text) = group.and_then(|(_, n)| m.group(*n as usize, input)) {
                        units::append(out, &text);
                    }
                    i = end + 1;
                }
                _ => {
                    out.push('$');
                    i += 1;
                }
            }
        } else {
            units::push(out, chars[i]);
            i += 1;
        }
    }
}

/// `String.prototype.matchAll(regexp)`: an iterator over all exec results.
pub fn string_match_all(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if let Some(r) = dispatch_well_known(vm, args, super::native_symbol::WELL_KNOWN_MATCH_ALL) {
        return r;
    }
    match_all(vm, args)
}

fn match_all(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let this_str = subject_text(vm);
    let arg = args.first().cloned().unwrap_or(JsValue::Undefined);

    let regex = match &arg {
        JsValue::Object(obj) if obj.borrow().internal_tag.as_deref() == Some(REGEXP_TAG) => {
            get_regex(&arg)
        }
        _ => {
            let Some(pattern) = pattern_text(vm, &arg) else { return JsValue::Undefined };
            compile(vm, &pattern, "g").ok()
        }
    };

    let regex = match regex {
        Some(r) => r,
        None => return vm.make_internal_iterator(Vec::new()),
    };
    if !regex.flags.global {
        let error = vm.make_type_error("String.prototype.matchAll called with a non-global RegExp argument");
        vm.throw_native(error);
        return JsValue::Undefined;
    }

    let matches = regex.all_in(&subject(vm, &this_str, &regex));
    let elements: Vec<JsValue> = matches
        .iter()
        .map(|m| build_exec_result(vm, &regex, m, &this_str))
        .collect();
    vm.iterator_over(
        super::iterators::Class::RegExpString,
        crate::collection::Source::List(elements),
        crate::collection::IterKind::Values,
    )
}

#[cfg(test)]
#[test]
fn replacements_and_repeated_matching() {
    let mut engine = crate::JsEngine::new();
    engine.eval(r#"
        console.log('abc'.replace('b', "[$&|$`|$'|$$|$1]"), 'a.b.c'.replaceAll('.', '$&$&'));
        console.log('2026-12'.replace(/(?<y>\d+)-(?<m>\d+)/, '$<m>/$<y>$<no>.'), 'ab'.replace(/(a)/, '$1$2$0'), 'ab'.replace(/a/, '$<x>'));
        const text = '\u{1f600} eins zwei \u00e4 drei', word = /[a-z]+/g, found = [];
        for (let m; (m = word.exec(text));) found.push(m[0] + m.index);
        console.log(found.join(), word.lastIndex, /^\u{1f600}/u.exec(text)[0].length, /^./.exec(text)[0].length);
    "#);
    assert_eq!(engine.console_output(), ["a[b|a|c|$|$1]c a..b..c", "12/2026. a$2$0b $<x>b", "eins3,zwei8,drei15 0 2 1"]);
}
