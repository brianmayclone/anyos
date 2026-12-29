// SPDX-License-Identifier: MIT
// Registers of a thread for PE32. Garbage collectors suspend a thread and read
// them to find what it still uses. The kernel waits until the thread stands
// still. The changes for a thread inside a system call are refused, because
// it returns through 64-bit code.
#include "runtime.h"
#include "exception32.h"
u32 __stdcall GetLastError(void);
u32 __stdcall SuspendThread(u32);
u32 __stdcall ResumeThread(u32);
u32 wxe_child_thread(u32);

enum {
    SUSPEND = 0x318, READ_CONTEXT = 5, WRITE_CONTEXT = 6,
    I386 = 0x10000, CONTROL = 1, INTEGER = 2, SEGMENTS = 4, FLOATING = 8, DEBUGGING = 16, EXTENDED = 32,
    NOT_SUPPORTED = 50, BAD_ARGUMENT = 87, BAD_POINTER = 998
};

typedef struct {
    uint64_t rax, rbx, rcx, rdx, rsi, rdi, rbp, r8, r9, r10, r11, r12, r13, r14, r15, rsp, rip, rflags, cs, ss, fs, gs;
    u32 parts, fpu; // To write: CONTROL and INTEGER
    u8 fx[512];
} KernelContext;
_Static_assert(sizeof(KernelContext) == 696, "kernel context");

static int fail(u32 error) {
    SetLastError(error);
    return 0;
}

// ---- The x87 state has an older layout beside that of FXSAVE.
static u32 tag_of(const u8 *value) {
    const u32 exponent = (value[8] | (u32)value[9] << 8) & 0x7fff;
    const u32 low = *(const u32 *)value, high = *(const u32 *)(value + 4);
    if (exponent == 0x7fff) return 2;                    // infinity or not a number
    if (!exponent) return low | high ? 2 : 1;            // denormal or zero
    return high >> 31 ? 0 : 2;                           // valid
}
static void to_old_layout(u32 *out, const u8 *fx) {
    const u32 control = *(const uint16_t *)fx, status = *(const uint16_t *)(fx + 2), top = status >> 11 & 7;
    u32 tags = 0;
    for (u32 i = 0; i < 8; ++i) tags |= (fx[4] >> i & 1 ? tag_of(fx + 32 + 16 * ((i - top) & 7)) : 3) << 2 * i;
    out[0] = 0xffff0000u | control;
    out[1] = 0xffff0000u | status;
    out[2] = 0xffff0000u | tags;
    out[3] = *(const u32 *)(fx + 8);
    out[4] = *(const uint16_t *)(fx + 12) | (u32)*(const uint16_t *)(fx + 6) << 16;
    out[5] = *(const u32 *)(fx + 16);
    out[6] = *(const uint16_t *)(fx + 20);
    for (u32 i = 0; i < 8; ++i)
        for (u32 k = 0; k < 10; ++k) ((u8 *)(out + 7))[10 * i + k] = fx[32 + 16 * i + k];
}
static void from_old_layout(u8 *fx, const u32 *in) {
    *(uint16_t *)fx = (uint16_t)in[0];
    *(uint16_t *)(fx + 2) = (uint16_t)in[1];
    fx[4] = 0;
    for (u32 i = 0; i < 8; ++i) fx[4] |= (u8)(((in[2] >> 2 * i & 3) != 3) << i);
    *(uint16_t *)(fx + 6) = (uint16_t)(in[4] >> 16 & 0x7ff);
    *(u32 *)(fx + 8) = in[3];
    *(uint16_t *)(fx + 12) = (uint16_t)in[4];
    *(u32 *)(fx + 16) = in[5];
    *(uint16_t *)(fx + 20) = (uint16_t)in[6];
    for (u32 i = 0; i < 8; ++i)
        for (u32 k = 0; k < 10; ++k) fx[32 + 16 * i + k] = ((const u8 *)(in + 7))[10 * i + k];
}

void wxe_read_fp(Context *out, const u8 *fx) {
    if (out->flags & FLOATING) {
        to_old_layout(out->fp, fx);
        out->fp[27] = 0;
    }
    if (out->flags & EXTENDED) __builtin_memcpy(out->extended, fx, sizeof out->extended);
}

void wxe_write_fp(u8 *fx, const Context *in) {
    if (in->flags & EXTENDED) {
        // Use the processor's mask, never the one supplied by the handler.
        u32 mask = *(u32 *)(fx + 28);
        __builtin_memcpy(fx, in->extended, sizeof in->extended);
        *(u32 *)(fx + 24) &= mask ? mask & 0xffff : 0xffbf;
    } else if (in->flags & FLOATING) {
        from_old_layout(fx, in->fp);
    }
}

int WIN(GetThreadContext, 8) GetThreadContext(u32 thread, Context *out) {
    if (!out) return fail(BAD_POINTER);
    const u32 flags = out->flags;
    if (!(flags & I386)) return fail(BAD_ARGUMENT);
    if (wxe_child_thread(thread)) return fail(NOT_SUPPORTED);
    KernelContext k;
    k.parts = 0, k.fpu = !!(flags & (FLOATING | EXTENDED));
    if (!wxe_call(SUSPEND, thread, READ_CONTEXT, U(&k), 0)) return 0;
    if (flags & CONTROL) {
        out->ebp = (u32)k.rbp, out->eip = (u32)k.rip, out->esp = (u32)k.rsp;
        out->eflags = (u32)k.rflags, out->cs = 0x23, out->ss = 0x2b;
    }
    if (flags & INTEGER) {
        out->eax = (u32)k.rax, out->ebx = (u32)k.rbx, out->ecx = (u32)k.rcx;
        out->edx = (u32)k.rdx, out->esi = (u32)k.rsi, out->edi = (u32)k.rdi;
    }
    if (flags & SEGMENTS) out->ds = out->es = out->gs = 0x2b, out->fs = 0x53;
    wxe_read_fp(out, k.fx);
    if (flags & DEBUGGING) __builtin_memset(out->debug, 0, sizeof out->debug);
    return 1;
}

int WIN(SetThreadContext, 8) SetThreadContext(u32 thread, const Context *in) {
    if (!in) return fail(BAD_POINTER);
    const u32 flags = in->flags;
    if (!(flags & I386)) return fail(BAD_ARGUMENT);
    // Hardware breakpoints of a program are not available.
    if (wxe_child_thread(thread) || (flags & DEBUGGING && in->debug[5] & 0xff)) return fail(NOT_SUPPORTED);
    KernelContext k;
    k.parts = 0, k.fpu = !!(flags & (FLOATING | EXTENDED));
    if (!wxe_call(SUSPEND, thread, READ_CONTEXT, U(&k), 0)) return 0;
    k.parts = flags & CONTROL;
    // The kernel replaces all general registers at once. EBP belongs to the
    // control part of this processor.
    if (flags & (CONTROL | INTEGER)) k.parts |= INTEGER;
    if (flags & CONTROL) {
        k.rbp = in->ebp, k.rip = in->eip, k.rsp = in->esp, k.rflags = in->eflags;
    }
    if (flags & INTEGER) {
        k.rax = in->eax, k.rbx = in->ebx, k.rcx = in->ecx;
        k.rdx = in->edx, k.rsi = in->esi, k.rdi = in->edi;
    }
    wxe_write_fp(k.fx, in);
    return !!wxe_call(SUSPEND, thread, WRITE_CONTEXT, U(&k), 0);
}

// ---- The same services of ntdll
static u32 status(int ok) {
    if (ok) return 0;
    switch (GetLastError()) {
    case 5: return 0xc0000022u;
    case 6: return 0xc0000008u;
    case BAD_ARGUMENT: return 0xc000000du;
    case BAD_POINTER: return 0xc0000005u;
    case NOT_SUPPORTED: return 0xc00000bbu;
    default: return 0xc0000001u;
    }
}
u32 WIN(NtGetContextThread, 8) NtGetContextThread(u32 thread, Context *out) { return status(GetThreadContext(thread, out)); }
u32 WIN(NtSetContextThread, 8) NtSetContextThread(u32 thread, const Context *in) { return status(SetThreadContext(thread, in)); }
