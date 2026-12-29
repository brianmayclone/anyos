//! Lower non-range for loops to repeated calls to next.
use super::MirBuilder;
use crate::ast::Mutability;
use crate::hir::*;
use crate::mir::*;
use crate::prelude::*;
use crate::typeck::{IntTy, TyKind, UNKNOWN_FN};

impl<'a> MirBuilder<'a> {
    pub(super) fn lower_iterator_loop(
        &mut self,
        expr: &HirExpr,
        pat: &HirPattern,
        iter: &HirExpr,
        body: &HirBlock,
    ) {
        // Iterator-based for loop:
        // Desugar `for pat in iterable { body }` to:
        //   let mut __iter = iterable.into_iter();  // or just iterable
        //   loop {
        //     match __iter.next() {
        //       Some(val) => { let pat = val; body; }
        //       None => break;
        //     }
        //   }
        let iter_op = self.lower_expr(iter);
        let iter_ty = self.get_expr_ty(iter);

        // Store iterator in a local
        let iter_local = self.alloc_temp(iter_ty.clone(), expr.span);
        self.locals[iter_local.0].mutability = Mutability::Mut;
        self.emit_assign(Place::local(iter_local), Rvalue::Use(iter_op), expr.span);

        // Determine element type from typeck's pattern binding when available.
        // The `for` expression itself has type `()`, so using its expression type
        // here would collapse iterator item payloads to Unit in MIR.
        let elem_ty = match pat {
            HirPattern::Ident(hir_id, _, _, _, _) => self
                .resolve
                .resolutions
                .get(hir_id)
                .and_then(|def_id| self.typeck.local_types.get(def_id))
                .cloned()
                .unwrap_or_else(|| self.get_expr_ty(expr)),
            _ => self.get_expr_ty(expr),
        };

        let loop_header = self.push_block();
        let loop_body = self.push_block();
        let loop_exit = self.push_block();
        self.terminate(Terminator::Goto(loop_header));

        // Loop header: call .next() on iterator
        self.current_block = loop_header;

        let next_sym = self.interner.intern("next");
        let concrete = self.call_substs(expr.id).and_then(|(id, _)| {
            let (_, result) = self.typeck.fn_sigs.get(&id)?;
            let TyKind::Adt(option, _) = result else { return None };
            let some = self.interner.lookup("Some")?;
            let tag = self.known_enum_variant_index(*option, some)?;
            Some((id, result.clone(), tag))
        });
        let (callee, value, next_result_ty, some_tag) = match concrete {
            Some((id, result, tag)) => {
                let name = self.fn_symbol_for_def(id, next_sym);
                (id, ConstValue::FnItem(name), result, tag)
            }
            None => (UNKNOWN_FN, ConstValue::MethodRef(next_sym),
                TyKind::Tuple(vec![TyKind::Int(IntTy::I64), elem_ty.clone()]), 0),
        };
        let next_result = self.alloc_temp(next_result_ty, expr.span);
        let next_block = self.push_block();
        self.terminate(Terminator::Call {
            func: Operand::Constant(Constant {
                ty: TyKind::FnDef(callee, vec![]),
                value,
            }),
            args: vec![Operand::Ref(Place::local(iter_local), Mutability::Mut)],
            dest: Place::local(next_result),
            target: next_block,
        });
        self.current_block = next_block;

        // Read discriminant of the Option result
        let disc = self.alloc_temp(TyKind::Int(IntTy::I64), expr.span);
        self.emit_assign(
            Place::local(disc),
            Rvalue::Discriminant(Place::local(next_result)),
            expr.span,
        );

        self.terminate(Terminator::SwitchInt {
            operand: Operand::Copy(Place::local(disc)),
            targets: vec![(some_tag as _, loop_body)],
            default: loop_exit,
        });

        // Body block: extract value from Some, bind to pattern
        self.current_block = loop_body;
        self.loop_stack.push((loop_header, loop_exit));

        // Extract field 1 (the value inside Some)
        if let HirPattern::Ident(hir_id, sym, _, _, _) = pat {
            let local = self.alloc_local(elem_ty.clone(), Some(*sym), expr.span);
            if let Some(&def_id) = self.resolve.resolutions.get(hir_id) {
                self.var_map.insert(def_id, local);
            }
            self.emit_assign(
                Place::local(local),
                Rvalue::Use(Operand::Copy(Place {
                    local: next_result,
                    projections: vec![Projection::Field(1)],
                })),
                expr.span,
            );
        }

        let _ = self.lower_block(body);
        self.loop_stack.pop();

        // Back edge
        self.terminate(Terminator::Goto(loop_header));
        self.current_block = loop_exit;
    }
}
