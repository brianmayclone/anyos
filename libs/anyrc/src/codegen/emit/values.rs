//! How values get from memory into registers.
//!
//! A register always holds a whole number of 64 bits: smaller numbers are
//! extended by their sign or with zeros. In memory only as many bytes as the
//! type has are valid, so every value is loaded by its type.
use super::CodeEmitter;
use crate::codegen::layout::Layouts;
use crate::codegen::x86asm::{CondCode, Reg};
use crate::mir::*;
use crate::prelude::*;
use crate::typeck::TyKind;

/// Whether numbers of this type can be negative.
pub(super) fn is_signed(ty: &TyKind) -> bool {
    !matches!(
        ty,
        TyKind::Uint(_) | TyKind::Bool | TyKind::Char | TyKind::Ref(..) | TyKind::RawPtr(..)
    )
}

/// The size of a number, or none for all other types.
fn number_size(ty: &TyKind) -> Option<i32> {
    match ty {
        TyKind::Int(_) | TyKind::Uint(_) | TyKind::Bool | TyKind::Char => {
            Some(Layouts::default().exact_size(ty))
        }
        _ => None,
    }
}

/// The condition for numbers without a sign.
fn unsigned(condition: CondCode) -> CondCode {
    match condition {
        CondCode::Less => CondCode::Below,
        CondCode::LessEqual => CondCode::BelowEqual,
        CondCode::Greater => CondCode::Above,
        CondCode::GreaterEqual => CondCode::AboveEqual,
        other => other,
    }
}

impl CodeEmitter<'_> {
    /// Loads the value at an address into a register.
    pub(super) fn load_typed(&mut self, dst: Reg, base: Reg, offset: i32, ty: &TyKind, size: i32) {
        match number_size(ty) {
            Some(size) if size < 8 && is_signed(ty) => {
                self.asm.movsx_rm_sized(dst, base, offset, size)
            }
            Some(size) => self.asm.movzx_rm_sized(dst, base, offset, size),
            None => self.asm.movzx_rm_sized(dst, base, offset, size),
        }
    }

    /// Loads a place, or its first 8 bytes, into a register.
    pub(super) fn load_place(&mut self, place: &Place, dst: Reg) {
        let ty = self.projection_value_ty(place);
        if place.projections.is_empty() {
            self.load_typed(dst, Reg::RBP, self.alloc.stack_slots[place.local.0], &ty, 8);
        } else {
            let size = self.place_value_size(place);
            self.emit_place_address(place, dst);
            self.load_typed(dst, dst, 0, &ty, size);
        }
    }

    /// Loads the second 8 bytes of a value into a register.
    pub(super) fn load_second_part(&mut self, operand: &Operand, dst: Reg) {
        match operand {
            Operand::Copy(place) | Operand::Move(place) => {
                self.emit_place_address(place, dst);
                self.asm.mov_rm(dst, dst, 8);
            }
            Operand::Constant(Constant { value: ConstValue::Str(text), .. }) => {
                self.asm.mov_ri(dst, text.len() as i64);
            }
            _ => self.asm.xor_rr(dst, dst),
        }
    }

    /// Writes the address of a place into a register. Uses R11, or RCX if the
    /// address goes to R11.
    pub(super) fn emit_place_address(&mut self, place: &Place, dst: Reg) {
        let index = if dst == Reg::R11 { Reg::RCX } else { Reg::R11 };
        // The address is `base` and `offset` until a pointer is followed.
        let mut base = Reg::RBP;
        let mut offset = self.alloc.stack_slots[place.local.0];
        for (i, projection) in place.projections.iter().enumerate() {
            match projection {
                Projection::Deref => {
                    self.asm.mov_rm(dst, base, offset);
                    offset = 0;
                }
                Projection::Field(_) => {
                    offset += self.field_byte_offset(place, i);
                    continue;
                }
                Projection::Index(local) => {
                    self.asm.lea(dst, base, offset);
                    offset = 0;
                    self.asm.mov_rm(index, Reg::RBP, self.alloc.stack_slots[local.0]);
                    match self.index_stride(place, i) {
                        1 => {}
                        8 => self.asm.shl_ri(index, 3),
                        stride => self.asm.imul_ri(index, stride as i64),
                    }
                    self.asm.add_rr(dst, index);
                }
            }
            base = dst;
        }
        if base != dst || offset != 0 {
            self.asm.lea(dst, base, offset);
        }
    }

    /// Whether an operation on these two values has to respect their sign.
    pub(super) fn has_sign(&self, left: &Operand, right: &Operand) -> bool {
        // The type of a constant may still be open, the other one decides then.
        let ty = match left {
            Operand::Constant(_) => self.operand_ty(right),
            _ => self.operand_ty(left),
        };
        is_signed(&ty)
    }

    /// Divides RAX by RCX. The result is in RAX and the rest in RDX.
    pub(super) fn emit_division(&mut self, signed: bool) {
        if signed {
            self.asm.cqo();
            self.asm.idiv_r(Reg::RCX);
        } else {
            self.asm.xor_rr(Reg::RDX, Reg::RDX);
            self.asm.div_r(Reg::RCX);
        }
    }

    pub(super) fn condition(&self, condition: CondCode, signed: bool) -> CondCode {
        if signed { condition } else { unsigned(condition) }
    }

    /// Loads the address of bytes that are stored behind the function.
    pub(super) fn load_bytes_address(&mut self, bytes: &[u8], dst: Reg) {
        let label = self.asm.new_label();
        self.asm.lea_label(dst, label);
        self.literals.push((label, bytes.to_vec()));
    }

    /// Stores the bytes of all constants behind the function.
    pub(super) fn emit_literals(&mut self) {
        for (label, bytes) in core::mem::take(&mut self.literals) {
            self.asm.bind_label(label);
            self.asm.raw_bytes(&bytes);
        }
    }
}
