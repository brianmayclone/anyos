//! How functions receive their arguments and give back their result.
//!
//! This follows the System V rules for x86-64, with every value treated as an
//! integer: up to 8 bytes take one register and up to 16 bytes two. Larger
//! arguments, and those for which no register is left, are copied onto the
//! stack. A larger result is written directly to memory of the caller, whose
//! address arrives as a hidden first argument.
use super::{CodeEmitter, ARG_REGS};
use crate::codegen::regalloc;
use crate::codegen::x86asm::Reg;
use crate::mir::*;
use crate::prelude::*;
use crate::typeck::{TyKind, UNKNOWN_FN};

/// Where one argument is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Passed {
    /// In this many registers, beginning with this one of `ARG_REGS`
    Registers(usize, usize),
    /// On the stack, at this distance from the first such argument
    Stack(i32),
}

/// The places of arguments of the given sizes, and the size of the stack part.
fn places(sizes: impl Iterator<Item = i32>, hidden_result: bool) -> (Vec<Passed>, i32) {
    let mut register = hidden_result as usize;
    let mut stack = 0;
    let places = sizes
        .map(|size| {
            let count = CodeEmitter::slots_for_size(size);
            if count <= 2 && register + count <= ARG_REGS.len() {
                register += count;
                Passed::Registers(register - count, count)
            } else {
                stack += count as i32 * 8;
                Passed::Stack(stack - count as i32 * 8)
            }
        })
        .collect();
    (places, stack)
}

impl CodeEmitter<'_> {
    fn size_of(&self, ty: &TyKind) -> i32 {
        regalloc::ty_size(ty, self.struct_sizes)
    }

    /// Whether this is the call of a function that this program contains, and
    /// not of a builtin with the same name.
    pub(super) fn is_own_function(&self, func: &Operand) -> bool {
        let Operand::Constant(constant) = func else { return false };
        // Calls of methods without a known definition have `UNKNOWN_FN`.
        let (ConstValue::FnItem(name), TyKind::FnDef(definition, _)) = (&constant.value, &constant.ty) else {
            return false;
        };
        // The functions of the standard library for system calls are builtins
        // everywhere, because they are made of machine instructions.
        *definition != UNKNOWN_FN
            && self.own_functions.contains(name)
            && Self::raw_syscall_arg_count(self.interner.resolve(*name)).is_none()
    }

    /// Whether this function writes its result to memory of its caller.
    pub(super) fn has_hidden_result(&self) -> bool {
        self.size_of(&self.body.locals[0].ty) > 16
    }

    /// Where the address for a large result is kept while the function runs.
    fn hidden_result_slot(&self) -> i32 {
        -(self.alloc.frame_size + 8)
    }

    /// The size of the frame with the place for that address.
    pub(super) fn whole_frame_size(&self) -> i32 {
        self.alloc.frame_size + if self.has_hidden_result() { 16 } else { 0 }
    }

    /// Takes over the arguments at the start of the function.
    pub(super) fn store_args_to_stack(&mut self) {
        let hidden = self.has_hidden_result();
        if hidden {
            let slot = self.hidden_result_slot();
            self.asm.mov_mr(Reg::RBP, slot, ARG_REGS[0]);
        }
        let last = self.body.arg_count.min(self.body.locals.len() - 1);
        let sizes: Vec<i32> =
            self.body.locals[1..=last].iter().map(|local| self.size_of(&local.ty)).collect();
        let (places, _) = places(sizes.iter().copied(), hidden);
        // Registers first: copying from the stack needs one of its own.
        for (index, place) in places.iter().enumerate() {
            if let Passed::Registers(first, count) = *place {
                let slot = self.alloc.stack_slots[index + 1];
                for part in 0..count {
                    self.asm.mov_mr(Reg::RBP, slot + part as i32 * 8, ARG_REGS[first + part]);
                }
            }
        }
        for (index, place) in places.iter().enumerate() {
            if let Passed::Stack(offset) = *place {
                // The frame pointer and the return address are below them.
                let slot = self.alloc.stack_slots[index + 1];
                self.copy_memory_bytes(Reg::RBP, slot, Reg::RBP, 16 + offset, sizes[index]);
            }
        }
    }

    /// Gives the result back to the caller.
    pub(super) fn emit_return(&mut self) {
        let slot = self.alloc.stack_slots[0];
        let size = self.size_of(&self.body.locals[0].ty);
        if self.has_hidden_result() {
            self.asm.mov_rm(Reg::R10, Reg::RBP, self.hidden_result_slot());
            self.copy_memory_bytes(Reg::R10, 0, Reg::RBP, slot, size);
            self.asm.mov_rr(Reg::RAX, Reg::R10);
        } else {
            self.asm.mov_rm(Reg::RAX, Reg::RBP, slot);
            if size > 8 {
                self.asm.mov_rm(Reg::RDX, Reg::RBP, slot + 8);
            }
        }
        self.emit_epilogue();
    }

    /// Passes the arguments, calls the function and stores its result.
    pub(super) fn emit_plain_call(&mut self, func: &Operand, args: &[Operand], dest: &Place) {
        let result_size = self.size_of(&self.projection_value_ty(dest));
        let hidden = result_size > 16;
        let sizes: Vec<i32> = args.iter().map(|arg| self.size_of(&self.operand_ty(arg))).collect();
        let (places, stack) = places(sizes.iter().copied(), hidden);
        // Calls keep the stack aligned to 16 bytes.
        let stack = (stack + 15) / 16 * 16;
        if stack > 0 {
            self.asm.sub_ri(Reg::RSP, stack);
        }
        for (index, place) in places.iter().enumerate() {
            if let Passed::Stack(offset) = *place {
                if sizes[index] > 8 && self.operand_address(&args[index], Reg::R10) {
                    self.copy_memory_bytes(Reg::RSP, offset, Reg::R10, 0, sizes[index]);
                } else {
                    if sizes[index] == 16 {
                        self.load_second_part(&args[index], Reg::RAX);
                        self.asm.mov_mr(Reg::RSP, offset + 8, Reg::RAX);
                    }
                    self.load_operand(&args[index], Reg::RAX);
                    self.asm.mov_mr(Reg::RSP, offset, Reg::RAX);
                }
            }
        }
        for (index, place) in places.iter().enumerate() {
            if let Passed::Registers(first, count) = *place {
                if count == 2 && self.operand_address(&args[index], Reg::R10) {
                    self.asm.mov_rm(ARG_REGS[first], Reg::R10, 0);
                    self.asm.mov_rm(ARG_REGS[first + 1], Reg::R10, 8);
                    continue;
                }
                self.load_operand(&args[index], ARG_REGS[first]);
                if count == 2 {
                    self.load_second_part(&args[index], ARG_REGS[first + 1]);
                }
            }
        }
        if hidden {
            self.emit_place_address(dest, ARG_REGS[0]);
        }
        self.emit_call_target(func);
        if stack > 0 {
            self.asm.add_ri(Reg::RSP, stack);
        }
        if hidden {
            return;
        }
        if result_size > 8 {
            self.asm.mov_rr(Reg::R10, Reg::RAX);
            self.emit_place_address(dest, Reg::R11);
            self.asm.mov_mr(Reg::R11, 0, Reg::R10);
            self.asm.mov_mr(Reg::R11, 8, Reg::RDX);
        } else {
            self.store_place(dest, Reg::RAX);
        }
    }

    /// The address of a value in memory. Constants have none.
    fn operand_address(&mut self, operand: &Operand, dst: Reg) -> bool {
        match operand {
            Operand::Copy(place) | Operand::Move(place) => {
                self.emit_place_address(place, dst);
                true
            }
            Operand::Ref(..) | Operand::Constant(_) => false,
        }
    }

    fn emit_call_target(&mut self, func: &Operand) {
        match func {
            Operand::Constant(constant) => match &constant.value {
                ConstValue::FnItem(name) | ConstValue::MethodRef(name) => {
                    if let Some(local) = self.local_named(*name) {
                        self.load_place(&Place::local(local), Reg::R10);
                        self.asm.call_reg(Reg::R10);
                    } else {
                        let name = self.interner.resolve(*name).to_string();
                        self.asm.call_extern(&name);
                    }
                }
                _ => self.asm.call_extern("__unknown"),
            },
            Operand::Copy(place) | Operand::Move(place) | Operand::Ref(place, _) => {
                self.load_place(place, Reg::R10);
                self.asm.call_reg(Reg::R10);
            }
        }
    }
}
