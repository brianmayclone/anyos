//! The font faces scripts see and ask for.
//! https://www.w3.org/TR/css-font-loading-3/
//!
//! `webapi/fonts.js` holds the interfaces. This side knows the faces of the
//! document; the web view fills them in and has the files fetched.

use alloc::{string::String, vec::Vec};

use libjs::{JsValue, Vm};

use super::{get_bridge, make_array, JsRuntime, PendingTimer, TimerKind};
use crate::css::{self, CssValue, FontFaceRule, Property};
use crate::fonts::Face;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum State {
    Unloaded,
    Loading,
    Loaded,
    Failed,
}

/// A face made by a script.
pub(crate) struct Own {
    pub(crate) id: u32,
    pub(crate) rule: FontFaceRule,
    /// In `document.fonts`, where text can use it.
    pub(crate) shown: bool,
}

#[derive(Default)]
pub(crate) struct Fonts {
    /// The faces of the style sheets and of scripts, with the number of the
    /// latter or zero.
    pub(crate) faces: Vec<(Face, State, u32)>,
    pub(crate) own: Vec<Own>,
    /// Faces scripts want loaded, used or not.
    pub(crate) asked: Vec<Face>,
    /// Something in `asked` or `own` is new to the web view.
    pub(crate) news: bool,
    next: u32,
    /// Called when a face has changed.
    watcher: Option<JsValue>,
}

/// `__fonts(operation, argument)`
pub(super) fn native(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(fonts) = get_bridge(vm).map(|bridge| bridge.fonts.clone()) else { return JsValue::Undefined };
    let mut fonts = fonts.borrow_mut();
    let text = |value: String| JsValue::String(value.into());
    let operation = args.first().map(JsValue::to_js_string).unwrap_or_default();
    let argument = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    match operation.as_str() {
        "watch" => fonts.watcher = Some(argument),
        "list" => {
            let faces = fonts.faces.iter().map(|((family, weight, italic), state, own)| make_array(alloc::vec![
                text(family.clone()),
                text(alloc::format!("{}", weight & 0xFFFF)),
                JsValue::Bool(*italic),
                JsValue::Number(*state as u8 as f64),
                JsValue::Number(*own as f64),
            ]));
            return make_array(faces.collect());
        }
        // The faces that text in this `font` would use.
        "match" => {
            let Some((families, weight, italic)) = parse_font(&argument.to_js_string()) else { return JsValue::Null };
            let known: Vec<_> = fonts.faces.iter().enumerate()
                .map(|(index, ((family, weight, italic), ..))| (family.clone(), *weight, *italic, index as u32))
                .collect();
            let found = families.split(',')
                .filter_map(|family| crate::choose_web_font(&known, crate::fonts::family_name(family), weight, italic));
            return make_array(found.map(|index| JsValue::Number(index as f64)).collect());
        }
        "ask" => {
            let face = fonts.faces.get(argument.to_number() as usize).map(|(face, ..)| face.clone());
            if let Some(face) = face.filter(|face| !fonts.asked.contains(face)) {
                fonts.asked.push(face);
                fonts.news = true;
            }
        }
        // A rule for a new face. Returns its number, or zero if it is of no use.
        "add" => {
            let sheet = css::parse_stylesheet(&argument.to_js_string());
            let Some(rule) = sheet.font_faces.into_iter().next() else { return JsValue::Number(0.0) };
            fonts.next += 1;
            let id = fonts.next;
            fonts.faces.push((crate::fonts::key(&rule), State::Unloaded, id));
            fonts.own.push(Own { id, rule, shown: false });
            fonts.news = true;
            return JsValue::Number(id as f64);
        }
        "show" | "hide" => {
            let id = argument.to_number() as u32;
            if let Some(own) = fonts.own.iter_mut().find(|own| own.id == id) {
                own.shown = operation == "show";
                fonts.news = true;
            }
        }
        _ => {}
    }
    JsValue::Undefined
}

/// Families, weight and slant of a `font` value.
fn parse_font(value: &str) -> Option<(String, u32, bool)> {
    if value.contains([';', '{', '}']) {
        return None;
    }
    let (mut families, mut weight, mut italic) = (None, 400, false);
    for declaration in css::parse_inline_style(&alloc::format!("font:{value}")) {
        match (&declaration.property, &declaration.value) {
            (Property::FontFamily, CssValue::Keyword(name)) => families = Some(String::from(name.as_str())),
            (Property::FontWeight, CssValue::Keyword(name)) if name == "bold" => weight = 700,
            (Property::FontWeight, CssValue::Number(number)) => weight = (*number / 100).clamp(1, 1000) as u32,
            (Property::FontStyle, CssValue::Keyword(name)) => italic = name.starts_with(['i', 'o']),
            _ => {}
        }
    }
    Some((families?, weight, italic))
}

impl JsRuntime {
    /// Whether the document is with a script worker at the moment.
    pub(crate) fn is_away(&self) -> bool {
        self.stand_in.is_some()
    }

    /// Take over the faces the web view knows. Scripts hear about changes.
    pub(crate) fn publish_fonts(&mut self, faces: Vec<(Face, State, u32)>) {
        let mut fonts = self.fonts.borrow_mut();
        if fonts.faces == faces {
            return;
        }
        fonts.faces = faces;
        let Some(callback) = fonts.watcher.clone() else { return };
        drop(fonts);
        let id = self.next_timer_id;
        self.next_timer_id += 1;
        super::push_pending_timer(&mut self.timers, PendingTimer {
            id, callback, this_arg: JsValue::Undefined, args: Vec::new(), delay_ms: 0, repeat: false,
            elapsed_ms: 0, kind: TimerKind::Ordinary,
        });
    }
}
