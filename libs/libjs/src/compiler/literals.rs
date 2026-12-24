//! Object literals whose first properties have plain names.

use alloc::{rc::Rc, vec::Vec};

use super::Compiler;
use crate::ast::{PropKey, PropKind, ObjProp};
use crate::bytecode::{Constant, Op};
use crate::text::JsStr;

/// The operand stack holds that many values at once.
const MOST: usize = 64;

/// The name, unless the property needs an instruction of its own.
fn plain_name(property: &ObjProp) -> Option<&str> {
    let (PropKey::Ident(name) | PropKey::String(name)) = &property.key else { return None };
    // `__proto__` and other names with a meaning, private names and spread.
    let plain = !matches!(property.kind, PropKind::Get | PropKind::Set)
        && name != "..." && !name.starts_with("__") && !name.starts_with('#');
    plain.then_some(name.as_str())
}

impl Compiler {
    /// Leave an object with the leading plain properties on the stack and
    /// return how many of them there were.
    pub(super) fn compile_plain_properties(&mut self, properties: &[ObjProp]) -> usize {
        let mut names: Vec<JsStr> = Vec::new();
        for property in properties.iter().take(MOST) {
            let Some(name) = plain_name(property) else { break };
            // A later property with the same name replaces the value.
            if names.iter().any(|known| known.as_str() == name) {
                break;
            }
            names.push(name.into());
        }
        let count = names.len();
        if count == 0 {
            self.emit(Op::NewObject);
            return 0;
        }
        for (property, name) in properties.iter().zip(&names) {
            self.compile_expr_with_name(&property.value, name);
        }
        let names = self.add_const(Constant::Names(Rc::from(names)));
        self.emit(Op::NewLiteral(names));
        count
    }
}
