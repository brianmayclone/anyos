//! Where the parts of a value are in memory.
//!
//! Every field begins at a multiple of 8 bytes. An enum begins with the number
//! of its variant. The first field of all variants has one common place that is
//! large enough for each of them, then follows that of the second field: this
//! way the place of a field does not depend on the variant.
use crate::hir::DefId;
use crate::mir::Projection;
use crate::prelude::*;
use crate::trait_lookup::subst_ty;
use crate::typeck::{FloatTy, IntTy, TyKind, UintTy, MAYBE_UNINIT_DEF_ID};
use anyos_std::collections::HashMap;

/// The fields of all types of a program. They can contain type parameters.
#[derive(Default)]
pub struct Layouts {
    pub structs: HashMap<DefId, Vec<TyKind>>,
    /// The fields of each variant. Enums without any fields are plain numbers.
    pub enums: HashMap<DefId, Vec<Vec<TyKind>>>,
}

/// A length that is not known, only that there are elements.
const UNKNOWN_LENGTH: usize = 1 << 30;

impl Layouts {
    pub fn new() -> Self {
        Self::default()
    }

    /// The number of bytes that hold the value.
    pub fn exact_size(&self, ty: &TyKind) -> i32 {
        match ty {
            TyKind::Bool | TyKind::Int(IntTy::I8) | TyKind::Uint(UintTy::U8) => 1,
            TyKind::Int(IntTy::I16) | TyKind::Uint(UintTy::U16) => 2,
            TyKind::Char
            | TyKind::Int(IntTy::I32)
            | TyKind::Uint(UintTy::U32)
            | TyKind::Float(FloatTy::F32) => 4,
            TyKind::Int(IntTy::I128) | TyKind::Uint(UintTy::U128) => 16,
            TyKind::Unit | TyKind::Never => 0,
            TyKind::Tuple(parts) => self.end_of(parts),
            // It has the size of its content, also as part of an array.
            TyKind::Adt(MAYBE_UNINIT_DEF_ID, args) if args.len() == 1 => self.exact_size(&args[0]),
            TyKind::Adt(id, args) => {
                if let Some(fields) = self.structs.get(id) {
                    let fields: Vec<TyKind> = fields.iter().map(|ty| subst_ty(ty, args)).collect();
                    self.end_of(&fields).max(8)
                } else {
                    8 + self.columns(*id, args).iter().sum::<i32>()
                }
            }
            // A closure: the address of its code and the variables it uses.
            TyKind::FnDef(_, captured) => 8 + self.end_of(captured),
            TyKind::Array(of, length) => {
                let length = if *length > UNKNOWN_LENGTH { 1 } else { *length };
                self.exact_size(of).max(1) * length as i32
            }
            TyKind::Ref(to, _) | TyKind::RawPtr(to, _)
                if matches!(**to, TyKind::Slice(_) | TyKind::Str | TyKind::DynTrait(_)) =>
            {
                16
            }
            TyKind::Slice(_) | TyKind::Str | TyKind::DynTrait(_) => 16,
            _ => 8,
        }
    }

    /// The number of bytes that are reserved for a value: whole registers.
    pub fn size(&self, ty: &TyKind) -> i32 {
        (self.exact_size(ty).max(1) + 7) / 8 * 8
    }

    fn end_of(&self, parts: &[TyKind]) -> i32 {
        parts.iter().map(|ty| self.size(ty)).sum()
    }

    /// The sizes of the common places for the fields of an enum.
    fn columns(&self, id: DefId, args: &[TyKind]) -> Vec<i32> {
        let mut columns: Vec<i32> = Vec::new();
        for variant in self.enums.get(&id).into_iter().flatten() {
            for (index, field) in variant.iter().enumerate() {
                let size = self.size(&subst_ty(field, args));
                match columns.get_mut(index) {
                    Some(column) => *column = size.max(*column),
                    None => columns.push(size),
                }
            }
        }
        columns
    }

    /// The type of a place that begins with a value of the type `ty`.
    pub fn place_type(&self, ty: &TyKind, steps: &[Projection]) -> TyKind {
        let mut ty = ty.clone();
        for step in steps {
            ty = match (step, ty) {
                (Projection::Deref, TyKind::Ref(inner, _) | TyKind::RawPtr(inner, _)) => *inner,
                (Projection::Field(index), ty) => self.field_type(&ty, *index),
                (Projection::Index(_), TyKind::Array(elem, _) | TyKind::Slice(elem)) => *elem,
                _ => TyKind::Error,
            };
        }
        ty
    }

    /// The type of a field. That of an enum depends on the variant.
    pub fn field_type(&self, ty: &TyKind, index: usize) -> TyKind {
        match ty {
            TyKind::Tuple(parts) => parts.get(index).cloned(),
            TyKind::FnDef(id, _) if index == 0 => Some(TyKind::FnDef(*id, Vec::new())),
            TyKind::FnDef(_, captured) => captured.get(index - 1).cloned(),
            TyKind::Adt(id, args) => {
                self.structs.get(id).and_then(|fields| fields.get(index)).map(|ty| subst_ty(ty, args))
            }
            _ => None,
        }
        .unwrap_or(TyKind::Error)
    }

    /// The distance of a field from the beginning of the value. For enums,
    /// field 0 is the number of the variant.
    pub fn field_offset(&self, ty: &TyKind, index: usize) -> i32 {
        match ty {
            TyKind::Tuple(parts) => self.end_of(&parts[..index.min(parts.len())]),
            TyKind::FnDef(_, captured) if index > 0 => 8 + self.end_of(&captured[..(index - 1).min(captured.len())]),
            TyKind::Adt(id, args) => {
                if let Some(fields) = self.structs.get(id) {
                    fields.iter().take(index).map(|ty| self.size(&subst_ty(ty, args))).sum()
                } else if index > 0 && self.enums.contains_key(id) {
                    8 + self.columns(*id, args).iter().take(index - 1).sum::<i32>()
                } else {
                    index as i32 * 8
                }
            }
            _ => index as i32 * 8,
        }
    }
}
