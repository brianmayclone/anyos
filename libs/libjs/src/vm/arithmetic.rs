//! Conversions and operators for values of all kinds.
use super::*;

impl Vm {
    pub(super) fn converts_store(&self, target: &JsValue, value: &JsValue) -> bool {
        matches!(value, JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_))
            && matches!(target, JsValue::Object(object) if object.borrow().stores_text)
    }

    /// ToString as host interfaces need it: objects convert themselves.
    /// `None` leaves the exception of the page pending.
    pub fn string_of(&mut self, value: &JsValue) -> Option<String> {
        native_string::arg_to_string_checked(self, value)
    }

    /// ES Abstract ToPrimitive(val, hint) — converts objects to primitives.
    /// Returns the primitive value, or Undefined if an exception was set in pending_exception.
    pub fn to_primitive_for_op(&mut self, val: JsValue, hint: &str) -> JsValue {
        // Already a primitive?
        if !matches!(
            val,
            JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)
        ) {
            return val;
        }

        // Date objects override ToPrimitive: "default" hint becomes "string"
        // (per ES2023 §21.4.4.45 Date.prototype[@@toPrimitive])
        let effective_hint = if hint == "default" {
            if let JsValue::Object(obj) = &val {
                if obj.borrow().internal_tag.as_deref() == Some("__date__") {
                    "string"
                } else {
                    hint
                }
            } else {
                hint
            }
        } else {
            hint
        };

        // Check for Symbol.toPrimitive method
        // get_property_with_proto returns the getter function for accessor properties,
        // so we need to check if the property is an accessor and invoke the getter.
        let sym_to_prim_key = native_symbol::WELL_KNOWN_TO_PRIMITIVE;
        let raw_prop = self.get_property_with_proto(&val, sym_to_prim_key);
        let to_prim_fn = if raw_prop.is_function() {
            // Could be a getter or the actual toPrimitive function.
            // Check if the property is defined as an accessor on the object.
            let is_getter = if let JsValue::Object(obj) = &val {
                let o = obj.borrow();
                o.properties
                    .get(sym_to_prim_key)
                    .map(|p| p.is_accessor())
                    .unwrap_or(false)
            } else {
                false
            };
            if is_getter {
                // Invoke the getter to get the actual toPrimitive value
                let getter_result = self.call_value(&raw_prop, &[], val.clone());
                if let Some(exc) = self.last_exception.take() {
                    self.pending_exception = Some(exc);
                    return JsValue::Undefined;
                }
                if self.pending_exception.is_some() {
                    return JsValue::Undefined;
                }
                getter_result
            } else {
                raw_prop
            }
        } else {
            raw_prop
        };
        if to_prim_fn.is_function() {
            let hint_val = JsValue::String(alloc::string::String::from(effective_hint).into());
            let result = self.call_value(&to_prim_fn, &[hint_val], val.clone());
            if self.pending_exception.is_some() {
                return JsValue::Undefined;
            }
            if let Some(exc) = self.last_exception.take() {
                self.pending_exception = Some(exc);
                return JsValue::Undefined;
            }
            // If result is still an object, throw TypeError
            if matches!(
                result,
                JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)
            ) {
                let err = self.make_type_error("Cannot convert object to primitive value");
                self.pending_exception = Some(err);
                return JsValue::Undefined;
            }
            return result;
        } else if !matches!(to_prim_fn, JsValue::Undefined | JsValue::Null) {
            let err = self.make_type_error("@@toPrimitive is not callable");
            self.pending_exception = Some(err);
            return JsValue::Undefined;
        }

        // No Symbol.toPrimitive — use valueOf/toString
        // "string" hint: toString first, then valueOf
        // "number" and "default" hints: valueOf first, then toString
        let methods: &[&str] = if effective_hint == "string" {
            &["toString", "valueOf"]
        } else {
            &["valueOf", "toString"]
        };

        for &method_name in methods {
            let method = self.get_property_invoking_getter(&val, method_name);
            if self.pending_exception.is_some() {
                return JsValue::Undefined;
            }
            if method.is_function() {
                let result = self.call_value(&method, &[], val.clone());
                if self.pending_exception.is_some() {
                    return JsValue::Undefined;
                }
                // If the called function threw (unhandled → last_exception),
                // propagate it as pending_exception for the caller to handle.
                if let Some(exc) = self.last_exception.take() {
                    self.pending_exception = Some(exc);
                    return JsValue::Undefined;
                }
                // Primitive result — use it
                if !matches!(
                    result,
                    JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)
                ) {
                    return result;
                }
                // Object/Function result — try next method
            }
        }

        // Both methods failed to return a primitive
        let err = self.make_type_error("Cannot convert object to primitive value");
        self.pending_exception = Some(err);
        JsValue::Undefined
    }

    pub fn op_add(&self, a: &JsValue, b: &JsValue) -> JsValue {
        match (a, b) {
            (JsValue::String(sa), _) => {
                let mut result = sa.clone();
                crate::units::append(result.make_mut(), &b.to_js_string());
                JsValue::String(result)
            }
            (_, JsValue::String(sb)) => {
                let mut result = a.to_js_string();
                crate::units::append(&mut result, sb);
                JsValue::String(result.into())
            }
            _ => JsValue::Number(a.to_number() + b.to_number()),
        }
    }

    /// ToPrimitive for operators, with a thrown exception as the error.
    pub(super) fn operand(&mut self, value: JsValue, hint: &str) -> Result<JsValue, JsValue> {
        if !is_object_like(&value) {
            return Ok(value);
        }
        let primitive = self.to_primitive_for_op(value, hint);
        self.pending_exception.take().map_or(Ok(primitive), Err)
    }

    /// ToNumeric (ES2023 §7.1.3): a Number or a BigInt.
    pub(super) fn to_numeric(&mut self, value: JsValue) -> Result<JsValue, JsValue> {
        let primitive = self.operand(value, "number")?;
        if matches!(primitive, JsValue::Number(_) | JsValue::BigInt(_)) {
            return Ok(primitive);
        }
        let number = native_array::to_number_vm(self, &primitive);
        self.pending_exception.take().map_or(Ok(JsValue::Number(number)), Err)
    }

    /// ApplyStringOrNumericBinaryOperator (§13.15.3) without addition.
    pub(super) fn numeric_op(&mut self, op: &Op, a: JsValue, b: JsValue) -> Result<JsValue, JsValue> {
        let a = self.to_numeric(a)?;
        let b = self.to_numeric(b)?;
        match (&a, &b) {
            (JsValue::Number(a), JsValue::Number(b)) => Ok(number_op(op, *a, *b)),
            (JsValue::BigInt(a), JsValue::BigInt(b)) => {
                let zero = b.digits.is_empty();
                Ok(JsValue::BigInt(match op {
                    Op::Sub => a.sub(b).into(),
                    Op::Mul => a.mul(b).into(),
                    Op::Div | Op::Mod if zero => return Err(self.make_range_error("Division by zero")),
                    Op::Div => a.div(b).into(),
                    Op::Mod => a.rem(b).into(),
                    Op::Exp if b.negative => {
                        return Err(self.make_range_error("Exponent must be non-negative"))
                    }
                    Op::Exp => match a.pow(b) {
                        Some(power) => power.into(),
                        None => return Err(self.make_range_error("Maximum BigInt size exceeded")),
                    },
                    Op::BitAnd => a.bitwise(b, |a, b| a & b).into(),
                    Op::BitOr => a.bitwise(b, |a, b| a | b).into(),
                    Op::BitXor => a.bitwise(b, |a, b| a ^ b).into(),
                    Op::Shl | Op::Shr => match a.shift(b, matches!(op, Op::Shl)) {
                        Some(shifted) => shifted.into(),
                        None => return Err(self.make_range_error("Maximum BigInt size exceeded")),
                    },
                    _ => {
                        return Err(self.make_type_error("BigInts have no unsigned right shift, use >> instead"))
                    }
                }))
            }
            _ => Err(self.make_type_error("Cannot mix BigInt and other types, use explicit conversions")),
        }
    }

    /// IsLessThan (§7.2.13) as an ordering. None for unordered operands.
    pub(super) fn compare(&mut self, a: JsValue, b: JsValue) -> Result<Option<core::cmp::Ordering>, JsValue> {
        if let (JsValue::Number(a), JsValue::Number(b)) = (&a, &b) {
            return Ok(a.partial_cmp(b));
        }
        let a = self.operand(a, "number")?;
        let b = self.operand(b, "number")?;
        if let (JsValue::String(left), JsValue::String(right)) = (&a, &b) {
            if !is_symbol_value(&a) && !is_symbol_value(&b) {
                return Ok(Some(if left.is_ascii() || right.is_ascii() {
                    left.as_str().cmp(right.as_str())
                } else {
                    crate::units::units(left).cmp(crate::units::units(right))
                }));
            }
        }
        let a = self.to_numeric(a)?;
        let b = self.to_numeric(b)?;
        Ok(match (&a, &b) {
            (JsValue::BigInt(a), JsValue::BigInt(b)) => Some(a.cmp_val(b)),
            _ => a.to_number().partial_cmp(&b.to_number()),
        })
    }

    /// IsLooselyEqual (§7.2.14). Only an object against a primitive runs code.
    pub(super) fn loosely_equal(&mut self, a: JsValue, b: JsValue) -> Result<bool, JsValue> {
        let (left, right) = (is_object_like(&a), is_object_like(&b));
        if left == right || a.is_nullish() || b.is_nullish() {
            return Ok(a.abstract_eq(&b));
        }
        let a = self.operand(a, "default")?;
        let b = self.operand(b, "default")?;
        Ok(a.abstract_eq(&b))
    }
}
