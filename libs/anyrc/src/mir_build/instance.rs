//! What differs between the instances of a function with type parameters.
//!
//! The body is lowered once for every set of types. Calls, constants and
//! functions that belong to a type parameter get their meaning here.
use super::MirBuilder;
use crate::hir::*;
use crate::intern::Symbol;
use crate::mir::*;
use crate::prelude::*;
use crate::trait_lookup::is_concrete;
use crate::typeck::{ConstVal, TyKind};

impl<'a> MirBuilder<'a> {
    /// The function with type parameters that this call means, and its types.
    pub(super) fn call_substs(&self, call: HirId) -> Option<(DefId, Vec<TyKind>)> {
        let (def_id, substs) = self.typeck.generic_call_substs.get(&call)?;
        Some((*def_id, substs.iter().map(|ty| self.typeck.instance_ty(ty, self.substs)).collect()))
    }

    /// Without the real type nobody can say what runs here. The program ends
    /// at this place instead of going on with a wrong value.
    pub(super) fn unknown_instance(&mut self) -> Operand {
        self.terminate(Terminator::Unreachable);
        self.current_block = self.push_block();
        Operand::Constant(Constant { ty: TyKind::Unit, value: ConstValue::Unit })
    }

    /// `T::name(...)`: the function that the type of this instance has.
    fn param_fn(&mut self, callee: &HirExpr) -> Option<Operand> {
        let (owner, name) = self.typeck.param_fns.get(&callee.id)?;
        let owner = self.typeck.instance_ty(owner, self.substs);
        let def_id = self.typeck.trait_method_of(&owner, *name)?;
        let symbol = self.fn_symbol_for_def(def_id, *name);
        Some(Operand::Constant(Constant {
            ty: TyKind::FnDef(def_id, Vec::new()),
            value: ConstValue::FnItem(symbol),
        }))
    }

    /// A call of `T::name(...)`. None if the callee is something else.
    pub(super) fn lower_param_call(&mut self, call: &HirExpr, callee: &HirExpr, args: &[HirExpr]) -> Option<Operand> {
        let (owner, _) = self.typeck.param_fns.get(&callee.id)?;
        if !is_concrete(&self.typeck.instance_ty(owner, self.substs)) {
            return Some(self.unknown_instance());
        }
        let func = self.param_fn(callee)?;
        let args = args.iter().map(|arg| self.lower_expr(arg)).collect();
        let dest = Place::local(self.alloc_temp(self.get_expr_ty(call), call.span));
        let target = self.push_block();
        self.terminate(Terminator::Call { func, args, dest: dest.clone(), target });
        self.current_block = target;
        Some(Operand::Copy(dest))
    }

    /// The value of a path that names a constant, also one of a type parameter.
    pub(super) fn named_constant(&self, path: HirId, resolved: Option<&DefId>) -> Option<Operand> {
        let of_param = || {
            let (owner, name) = self.typeck.param_consts.get(&path)?;
            self.typeck.assoc_const_values.get(&(self.typeck.instance_ty(owner, self.substs), *name))
        };
        let (value, ty) = self
            .typeck
            .path_consts
            .get(&path)
            .or_else(of_param)
            .or_else(|| self.typeck.const_values.get(resolved?))?;
        Some(constant(value, ty))
    }
}

pub(super) fn constant(value: &ConstVal, ty: &TyKind) -> Operand {
    let value = match value {
        ConstVal::Int(v) => ConstValue::Int(*v),
        ConstVal::Bool(v) => ConstValue::Bool(*v),
        ConstVal::Char(v) => ConstValue::Char(*v),
    };
    Operand::Constant(Constant { ty: ty.clone(), value })
}
