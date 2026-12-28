// The registers of the guest in the form of the processor.
#include "internal.h"
#include <FEXCore/Core/X86Enums.h>
#include <cstring>

using namespace x86run;
namespace X86 = FEXCore::X86State;

static_assert(X86::REG_RAX == uint32_t(X86_RAX) && X86::REG_RCX == uint32_t(X86_RCX) && X86::REG_RDX == uint32_t(X86_RDX) &&
              X86::REG_RBX == uint32_t(X86_RBX) && X86::REG_RSP == uint32_t(X86_RSP) && X86::REG_RBP == uint32_t(X86_RBP) &&
              X86::REG_RSI == uint32_t(X86_RSI) && X86::REG_RDI == uint32_t(X86_RDI));

void x86_get_state(x86_thread *thread, x86_state *out) {
    auto &core = *thread->process->core;
    const auto &in = thread->core->CurrentFrame->State;
    out->rip = in.rip;
    memcpy(out->reg, in.gregs, sizeof out->reg);
    out->fs_base = in.fs_cached;
    out->gs_base = in.gs_cached;
    out->eflags = core.ReconstructCompactedEFLAGS(thread->core, false, nullptr, 0);
    out->mxcsr = in.mxcsr;
    out->cs = in.cs_idx, out->ds = in.ds_idx, out->es = in.es_idx;
    out->fs = in.fs_idx, out->gs = in.gs_idx, out->ss = in.ss_idx;
    out->x87_control = in.FCW;
    out->x87_status = in.flags[X86::X87FLAG_IE_LOC] | in.flags[X86::X87FLAG_C0_LOC] << 8 | in.flags[X86::X87FLAG_C1_LOC] << 9 |
                      in.flags[X86::X87FLAG_C2_LOC] << 10 | in.flags[X86::X87FLAG_TOP_LOC] << 11 | in.flags[X86::X87FLAG_C3_LOC] << 14;
    out->x87_used = in.AbridgedFTW;
    memcpy(out->x87, in.mm, sizeof out->x87);
    __uint128_t low[16], high[16];
    core.ReconstructXMMRegisters(thread->core, low, high);
    memcpy(out->xmm, low, sizeof low);
    memcpy(out->ymm_high, high, sizeof high);
}

void x86_set_state(x86_thread *thread, const x86_state *in) {
    auto &core = *thread->process->core;
    auto &out = thread->core->CurrentFrame->State;
    out.rip = in->rip;
    memcpy(out.gregs, in->reg, sizeof in->reg);
    out.fs_cached = in->fs_base;
    out.gs_cached = in->gs_base;
    core.SetFlagsFromCompactedEFLAGS(thread->core, in->eflags);
    out.mxcsr = in->mxcsr;
    // The code segment decides about the width and is always our own.
    out.cs_idx = Guest::DEFAULT_USER_CS << 3;
    out.ds_idx = in->ds, out.es_idx = in->es, out.fs_idx = in->fs, out.gs_idx = in->gs, out.ss_idx = in->ss;
    out.FCW = in->x87_control;
    out.flags[X86::X87FLAG_IE_LOC] = in->x87_status & 1;
    out.flags[X86::X87FLAG_C0_LOC] = in->x87_status >> 8 & 1;
    out.flags[X86::X87FLAG_C1_LOC] = in->x87_status >> 9 & 1;
    out.flags[X86::X87FLAG_C2_LOC] = in->x87_status >> 10 & 1;
    out.flags[X86::X87FLAG_TOP_LOC] = in->x87_status >> 11 & 7;
    out.flags[X86::X87FLAG_C3_LOC] = in->x87_status >> 14 & 1;
    out.AbridgedFTW = in->x87_used;
    memcpy(out.mm, in->x87, sizeof in->x87);
    __uint128_t low[16], high[16];
    memcpy(low, in->xmm, sizeof low);
    memcpy(high, in->ymm_high, sizeof high);
    core.SetXMMRegistersFromState(thread->core, low, high);
}
