//! Optional chains (ECMAScript, 13.3.9). A nullish base ends the whole
//! chain: `a?.b[c].d()` evaluates neither `c` nor the call.
use super::*;

/// Jumps taken when a base is nullish, by the values left on the stack.
#[derive(Default)]
struct Exits {
    value: Vec<usize>,
    receiver_and_value: Vec<usize>,
}

impl Compiler {
    /// Whether an optional link sits anywhere along this chain.
    pub(super) fn is_optional_chain(expr: &Expr) -> bool {
        match expr {
            Expr::OptionalChain { .. } | Expr::OptionalIndex { .. } | Expr::OptionalCall { .. } => true,
            Expr::Member { object, .. } | Expr::Index { object, .. } => Self::is_optional_chain(object),
            Expr::Call { callee, .. } => Self::is_optional_chain(callee),
            _ => false,
        }
    }

    pub(super) fn compile_chain(&mut self, expr: &Expr) {
        let mut exits = Exits::default();
        self.compile_link(expr, &mut exits);
        self.finish_chain(exits, Op::LoadUndefined);
    }

    /// `delete a?.b.c`: true without touching anything if the chain ends.
    pub(super) fn compile_chain_delete(&mut self, expr: &Expr) {
        let mut exits = Exits::default();
        match expr {
            Expr::Member { object, property, .. } | Expr::OptionalChain { object, property } => {
                self.compile_link(object, &mut exits);
                if matches!(expr, Expr::OptionalChain { .. }) {
                    exits.value.push(self.emit(Op::JumpIfNullish(0)));
                }
                let key = self.add_const(Constant::String(property.clone().into()));
                self.emit(Op::LoadConst(key));
                self.emit(Op::Delete);
            }
            Expr::Index { object, index } | Expr::OptionalIndex { object, index } => {
                self.compile_link(object, &mut exits);
                if matches!(expr, Expr::OptionalIndex { .. }) {
                    exits.value.push(self.emit(Op::JumpIfNullish(0)));
                }
                self.compile_expr(index);
                self.emit(Op::Delete);
            }
            _ => {
                self.compile_link(expr, &mut exits);
                self.emit(Op::Pop);
                self.emit(Op::LoadTrue);
            }
        }
        self.finish_chain(exits, Op::LoadTrue);
    }

    fn finish_chain(&mut self, exits: Exits, result: Op) {
        let end = self.emit(Op::Jump(0));
        if !exits.receiver_and_value.is_empty() {
            for jump in exits.receiver_and_value {
                self.patch_jump(jump);
            }
            self.emit(Op::Pop);
        }
        for jump in exits.value {
            self.patch_jump(jump);
        }
        self.emit(Op::Pop);
        self.emit(result);
        self.patch_jump(end);
    }

    /// Leave the value of one link on the stack.
    fn compile_link(&mut self, expr: &Expr, exits: &mut Exits) {
        if !Self::is_optional_chain(expr) {
            self.compile_expr(expr);
            return;
        }
        match expr {
            Expr::Call { callee, arguments } | Expr::OptionalCall { callee, arguments } => {
                let method = self.compile_callee(callee, exits);
                if matches!(expr, Expr::OptionalCall { .. }) {
                    let jump = self.emit(Op::JumpIfNullish(0));
                    if method { &mut exits.receiver_and_value } else { &mut exits.value }.push(jump);
                }
                if Self::args_have_spread(arguments) {
                    self.compile_args_as_array(arguments);
                    self.emit(if method { Op::CallMethodSpread } else { Op::CallSpread });
                } else {
                    for argument in arguments {
                        self.compile_expr(argument);
                    }
                    let count = arguments.len() as u8;
                    self.emit(if method { Op::CallMethod(count) } else { Op::Call(count) });
                }
            }
            _ => {
                self.compile_property(expr, exits, false);
            }
        }
    }

    /// Leave `receiver, function` on the stack, or only the function if the
    /// callee is no property. Returns whether there is a receiver.
    fn compile_callee(&mut self, callee: &Expr, exits: &mut Exits) -> bool {
        match callee {
            Expr::Member { object, .. } | Expr::Index { object, .. }
                if matches!(object.as_ref(), Expr::Ident(name) if name == "super") =>
            {
                self.emit(Op::LoadThis);
                self.compile_expr(callee);
                true
            }
            Expr::Member { .. } | Expr::Index { .. }
            | Expr::OptionalChain { .. } | Expr::OptionalIndex { .. } => {
                self.compile_property(callee, exits, true);
                true
            }
            _ => {
                self.compile_link(callee, exits);
                false
            }
        }
    }

    fn compile_property(&mut self, expr: &Expr, exits: &mut Exits, keep_receiver: bool) {
        let (Expr::Member { object, .. } | Expr::OptionalChain { object, .. }
            | Expr::Index { object, .. } | Expr::OptionalIndex { object, .. }) = expr
        else {
            return self.compile_expr(expr);
        };
        self.compile_link(object, exits);
        if matches!(expr, Expr::OptionalChain { .. } | Expr::OptionalIndex { .. }) {
            exits.value.push(self.emit(Op::JumpIfNullish(0)));
        }
        if keep_receiver {
            self.emit(Op::Dup);
        }
        match expr {
            Expr::Member { property, .. } | Expr::OptionalChain { property, .. } => {
                let key = self.add_const(Constant::String(property.clone().into()));
                self.emit(Op::GetPropNamed(key));
            }
            Expr::Index { index, .. } | Expr::OptionalIndex { index, .. } => {
                self.compile_expr(index);
                self.emit(Op::GetProp);
            }
            _ => {}
        }
    }
}
