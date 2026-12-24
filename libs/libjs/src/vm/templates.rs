// SPDX-License-Identifier: MIT
//! The objects that tagged templates pass to their functions.

use alloc::{collections::BTreeMap, rc::Rc};
use core::cell::RefCell;

use crate::bytecode::TemplateTexts;
use crate::value::{JsValue, Property};

/// One frozen object per template in the code. Libraries recognize a template
/// by the identity of its object, so it is made once. The texts are kept with
/// it because their address stands for the template.
#[derive(Default)]
pub(super) struct Templates(RefCell<BTreeMap<usize, (Rc<TemplateTexts>, JsValue)>>);

impl Templates {
    pub fn object(&self, texts: &Rc<TemplateTexts>) -> JsValue {
        self.0.borrow_mut().entry(Rc::as_ptr(texts) as usize)
            .or_insert_with(|| (texts.clone(), make(texts))).1.clone()
    }
}

fn make(texts: &TemplateTexts) -> JsValue {
    let strings = JsValue::new_array(texts.iter().map(|(text, _)| JsValue::string(text.clone())).collect());
    let raw = JsValue::new_array(texts.iter().map(|(_, raw)| JsValue::string(raw.clone())).collect());
    super::native_object::freeze_value(Some(&raw));
    if let JsValue::Array(strings) = &strings {
        let property = Property { writable: false, configurable: false, ..Property::hidden(raw) };
        strings.borrow_mut().properties.insert("raw".into(), property);
    }
    super::native_object::freeze_value(Some(&strings));
    strings
}
