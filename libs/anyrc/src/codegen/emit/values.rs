//! Compute addresses and load values from projected places. The emitter
//! uses these operations for local variables, fields and array elements.
use super::*;

impl CodeEmitter<'_> {
    pub(super) fn emit_place_address(&mut self, place: &Place, dst: Reg) {
        let slot = self.alloc.stack_slots[place.local.0];
        if place.projections.is_empty() {
            self.asm.lea(dst, Reg::RBP, slot);
            return;
        }

        enum Base {
            Stack(i32),
            Reg,
        }
        let mut base = Base::Stack(slot);

        for (i, proj) in place.projections.iter().enumerate() {
            match proj {
                Projection::Deref => {
                    match base {
                        Base::Stack(off) => self.asm.mov_rm(dst, Reg::RBP, off),
                        Base::Reg => self.asm.mov_rm(dst, dst, 0),
                    }
                    base = Base::Reg;
                }
                Projection::Field(_) => {
                    let field_offset = self.field_byte_offset(place, i);
                    match base {
                        Base::Stack(ref mut off) => *off += field_offset,
                        Base::Reg => {
                            if field_offset != 0 {
                                self.asm.add_ri(dst, field_offset);
                            }
                        }
                    }
                }
                Projection::Index(idx_local) => {
                    match base {
                        Base::Stack(off) => self.asm.lea(dst, Reg::RBP, off),
                        Base::Reg => {}
                    }
                    self.asm
                        .mov_rm(Reg::RAX, Reg::RBP, self.alloc.stack_slots[idx_local.0]);
                    let stride = self.index_stride(place, i);
                    if stride == 8 {
                        self.asm.shl_ri(Reg::RAX, 3);
                    } else if stride != 1 {
                        self.asm.imul_ri(Reg::RAX, stride as i64);
                    }
                    self.asm.add_rr(dst, Reg::RAX);
                    base = Base::Reg;
                }
            }
        }

        if let Base::Stack(off) = base {
            self.asm.lea(dst, Reg::RBP, off);
        }
    }

    pub(super) fn load_place(&mut self, place: &Place, dst: Reg) {
        let slot = self.alloc.stack_slots[place.local.0];
        if place.projections.is_empty() {
            self.asm.mov_rm(dst, Reg::RBP, slot);
            return;
        }

        // State: (base_reg, offset) or "stack-based" (RBP, slot)
        // After Deref: dst = pointer loaded from current location; future ops use [dst + off]
        // After Field: adjust offset
        enum Base {
            Stack(i32),
            Reg,
        }
        let mut base = Base::Stack(slot);

        for (i, proj) in place.projections.iter().enumerate() {
            let is_last = i == place.projections.len() - 1;
            match proj {
                Projection::Deref => {
                    match base {
                        Base::Stack(off) => {
                            self.asm.mov_rm(dst, Reg::RBP, off);
                        }
                        Base::Reg => {
                            self.asm.mov_rm(dst, dst, 0);
                        }
                    }
                    // dst now holds a pointer to the deref'd data
                    if is_last {
                        // Lone deref: load the value pointed to
                        self.asm.mov_rm(dst, dst, 0);
                    }
                    base = Base::Reg;
                }
                Projection::Field(_) => {
                    let field_offset = self.field_byte_offset(place, i);
                    // Check if the next projection needs an address (Index)
                    let next_needs_addr = place
                        .projections
                        .get(i + 1)
                        .map(|p| matches!(p, Projection::Index(_)))
                        .unwrap_or(false);
                    match base {
                        Base::Stack(off) => {
                            if next_needs_addr {
                                self.asm.lea(dst, Reg::RBP, off + field_offset);
                            } else {
                                self.asm.movzx_rm_sized(
                                    dst,
                                    Reg::RBP,
                                    off + field_offset,
                                    self.place_value_size(place),
                                );
                            }
                        }
                        Base::Reg => {
                            if next_needs_addr {
                                if field_offset != 0 {
                                    self.asm.add_ri(dst, field_offset);
                                }
                            } else {
                                self.asm.movzx_rm_sized(
                                    dst,
                                    dst,
                                    field_offset,
                                    self.place_value_size(place),
                                );
                            }
                        }
                    }
                    base = Base::Reg;
                }
                Projection::Index(idx_local) => {
                    // Load index into R11 (scratch, won't conflict with dst)
                    self.asm
                        .mov_rm(Reg::R11, Reg::RBP, self.alloc.stack_slots[idx_local.0]);
                    // Compute base address into dst
                    match base {
                        Base::Stack(off) => {
                            self.asm.lea(dst, Reg::RBP, off);
                        }
                        Base::Reg => {
                            // dst already holds the address
                        }
                    }
                    let stride = self.index_stride(place, i);
                    if stride == 8 {
                        self.asm.shl_ri(Reg::R11, 3);
                    } else if stride != 1 {
                        self.asm.imul_ri(Reg::R11, stride as i64);
                    }
                    self.asm.add_rr(dst, Reg::R11);
                    // Load the value at [dst]
                    self.asm
                        .movzx_rm_sized(dst, dst, 0, self.place_value_size(place));
                    base = Base::Reg;
                }
            }
        }
    }
}
