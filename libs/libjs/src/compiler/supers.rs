//! `super` in object literals, and writes through `super`.

use alloc::string::ToString;

use super::Compiler;
use crate::ast::{AssignOp, Expr, UpdateOp};
use crate::bytecode::{Constant, Op, SuperBase};
use crate::name::Name;

/// The hidden variable with the object a literal is making.
const HOME: &str = "$$home$$";

/// A literal with methods that say `super`.
pub(super) struct Home {
    slot: u16,
    outer: SuperBase,
}

impl Compiler {
    /// Begin an object whose methods can search its prototype.
    pub(super) fn begin_home(&mut self) -> Home {
        self.begin_scope();
        let slot = self.scope_mut().add_local(Name::from(HOME));
        self.emit(Op::ResetLocal(slot));
        self.emit(Op::NewObject);
        self.emit(Op::StoreLocal(slot));
        Home { slot, outer: self.super_base }
    }

    /// The next property is a method with its own `super`, or it is not.
    pub(super) fn enter_property(&mut self, home: &Home, uses_super: bool) {
        self.super_base = if uses_super { SuperBase::Literal } else { home.outer };
    }

    pub(super) fn end_home(&mut self, home: Home) {
        self.super_base = home.outer;
        // Another round of a loop makes another object.
        self.emit(Op::CloneLocal(home.slot));
        self.end_scope();
    }

    /// `super.name` of a class without a parent finds the members that every
    /// object has.
    pub(super) fn emit_no_parent(&mut self) -> u16 {
        let slot = self.scope_mut().add_local(Name::from("$$super$$"));
        self.emit(Op::ResetLocal(slot));
        let [prototype, parent] = ["prototype", "__proto__"]
            .map(|name| self.add_const(Constant::String(name.to_string().into())));
        self.emit(Op::NewObject);
        self.emit(Op::StoreLocal(slot));
        self.emit(Op::Dup);
        self.emit(Op::GetPropNamed(parent));
        self.emit(Op::SetPropNamed(prototype));
        self.emit(Op::Pop);
        slot
    }

    /// Capture what `super` needs in the function that is being described.
    pub(super) fn capture_super(&mut self, scope: usize) {
        self.resolve_upvalue_in_scope(scope, "$$super$$");
        if self.super_base == SuperBase::Literal {
            self.resolve_upvalue_in_scope(scope, HOME);
        }
    }

    /// Leave the object on the stack where `super.name` begins to search.
    pub(super) fn emit_super_base(&mut self) {
        let (from, name) = match self.super_base {
            SuperBase::Static => return self.emit_load_name(&Name::from("$$super$$")),
            SuperBase::Instance => ("$$super$$", "prototype"),
            SuperBase::Literal => (HOME, "__proto__"),
        };
        self.emit_load_name(&Name::from(from));
        let name = self.add_const(Constant::String(name.to_string().into()));
        self.emit(Op::GetPropNamed(name));
    }

    /// Leave base and key of `super.name` or `super[key]` on the stack.
    /// False if the expression is something else.
    pub(super) fn emit_super_reference(&mut self, target: &Expr) -> bool {
        let is_super = |object: &Expr| matches!(object, Expr::Ident(name) if name == "super");
        match target {
            Expr::Member { object, property, .. } if is_super(object) => {
                self.emit_super_base();
                let name = self.add_const(Constant::String(property.clone().into()));
                self.emit(Op::LoadConst(name));
            }
            Expr::Index { object, index } if is_super(object) => {
                self.emit_super_base();
                self.compile_expr(index);
                self.emit(Op::ToPropertyKey);
            }
            _ => return false,
        }
        true
    }

    /// `super.name = value` and its relatives. False for other targets.
    pub(super) fn compile_super_assignment(&mut self, op: &AssignOp, left: &Expr, right: &Expr) -> bool {
        if *op == AssignOp::Define || !self.emit_super_reference(left) {
            return false;
        }
        if *op == AssignOp::Assign {
            self.compile_expr(right);
            self.emit(Op::SetSuperProp);
            return true;
        }
        self.emit(Op::DupPair);
        self.emit(Op::GetSuperProp); // [base, key, old]
        if !Self::is_logical_assign(op) {
            self.compile_expr(right);
            self.emit_compound_op(op);
            self.emit(Op::SetSuperProp);
            return true;
        }
        let result = self.scope_mut().add_local(Name::from("__logical_super__"));
        self.emit(Op::StoreLocal(result));
        let skip = self.emit_logical_skip(op);
        if *op == AssignOp::NullishAssign {
            self.emit(Op::Pop);
        }
        self.compile_expr(right);
        self.emit(Op::SetSuperProp);
        let done = self.emit(Op::Jump(0));
        self.patch_jump(skip);
        if *op == AssignOp::NullishAssign {
            self.emit(Op::Pop);
        }
        self.emit(Op::Pop);
        self.emit(Op::Pop);
        self.emit(Op::LoadLocal(result));
        self.patch_jump(done);
        true
    }

    /// `super.name++` and its relatives. False for other targets.
    pub(super) fn compile_super_update(&mut self, op: &UpdateOp, target: &Expr, prefix: bool) -> bool {
        if !self.emit_super_reference(target) {
            return false;
        }
        self.emit(Op::DupPair);
        self.emit(Op::GetSuperProp);
        self.emit(Op::Update { increment: matches!(op, UpdateOp::Inc), postfix: (!prefix).then_some(2) });
        self.emit(Op::SetSuperProp);
        if !prefix {
            self.emit(Op::Pop);
        }
        true
    }
}
