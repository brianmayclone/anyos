use super::{CodeEmitter, CondCode, Operand, Place, Reg};

impl CodeEmitter<'_> {
    // Both arguments have already been evaluated in source order.
    pub(super) fn emit_vec_repeat(&mut self, args: &[Operand], dest: &Place) {
        let width = self.ty_layout_size(&self.operand_ty(&args[0]));
        let slot = self.alloc.stack_slots[dest.local.0];
        let fail = self.asm.new_label();
        let fill = self.asm.new_label();
        let done = self.asm.new_label();
        let block = self.asm.new_label();
        self.asm.mov_ri(Reg::RAX, i64::MAX / i64::from(width));
        self.asm.cmp_rr(Reg::RSI, Reg::RAX);
        self.asm.jcc(CondCode::Above, fail);
        self.asm.mov_mr(Reg::RBP, slot + 8, Reg::RSI);
        self.asm.mov_mr(Reg::RBP, slot + 16, Reg::RSI);
        self.asm.mov_ri(Reg::RAX, i64::from(width));
        self.asm.test_rr(Reg::RSI, Reg::RSI);
        self.asm.jcc(CondCode::Equal, done);
        self.asm.push(Reg::RDI);
        self.asm.push(Reg::RSI);
        self.asm.mov_rr(Reg::RDI, Reg::RSI);
        self.asm.imul_ri(Reg::RDI, i64::from(width));
        self.asm.call_extern("__anyrc_alloc");
        self.asm.pop(Reg::RCX);
        self.asm.pop(Reg::RDI);
        self.asm.cmp_ri(Reg::RAX, 0);
        self.asm.jcc(CondCode::Greater, block);
        self.asm.bind_label(fail);
        self.asm.raw_bytes(&Self::assemble_instruction("ud2"));
        self.asm.bind_label(block);
        self.asm.mov_rr(Reg::RDX, Reg::RAX);
        self.asm.bind_label(fill);
        self.asm.mov_mr_sized(Reg::RDX, 0, Reg::RDI, width);
        self.asm.add_ri(Reg::RDX, width);
        self.asm.sub_ri(Reg::RCX, 1);
        self.asm.jcc(CondCode::NotEqual, fill);
        self.asm.bind_label(done);
        self.asm.mov_mr(Reg::RBP, slot, Reg::RAX);
    }
}

impl CodeEmitter<'_> {
    pub(super) fn emit_vec_index(&mut self, dest: &Place) {
        let valid = self.asm.new_label();
        self.asm.cmp_rr(Reg::RDX, Reg::RSI);
        self.asm.jcc(CondCode::Below, valid);
        self.asm.raw_bytes(&Self::assemble_instruction("ud2"));
        self.asm.bind_label(valid);
        self.asm.imul_rr(Reg::RDX, Reg::RCX);
        self.asm.add_rr(Reg::RDI, Reg::RDX);
        self.store_place(dest, Reg::RDI);
    }
}
