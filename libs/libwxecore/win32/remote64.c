// SPDX-License-Identifier: MIT
// Memory and first thread of another process on PE32+. The kernel checks the
// rights of the handle. CreateProcess handles stand for a record of this
// process and are exchanged for the kernel handle behind it.
#include "dispatcher.h"
#define EXPORT __declspec(dllexport)

DISPATCH_IMPORT uintptr_t WxeRemoteMemory(uintptr_t, u32, const uint64_t *);
DISPATCH_IMPORT u32 WxeSuspend(uintptr_t, u32, void *);
DISPATCH_IMPORT u32 WxeResumeThread(uintptr_t);
DISPATCH_IMPORT u32 GetLastError(void);
DISPATCH_IMPORT void *VirtualAlloc(void *, size_t, u32, u32);
DISPATCH_IMPORT int VirtualFree(void *, size_t, u32);
DISPATCH_IMPORT int VirtualProtect(void *, size_t, u32, u32 *);
DISPATCH_IMPORT size_t VirtualQuery(const void *, void *, size_t);
uintptr_t wxe_child_process(uintptr_t, u32, int);

enum { READ, WRITE, QUERY, PROTECT, ALLOCATE, FREE };
enum { VM_OPERATION = 8, VM_READ = 0x10, VM_WRITE = 0x20, SUSPEND_RESUME = 0x800, LIMITED_QUERY = 0x1000 };
static const uintptr_t SELF = UINTPTR_MAX;

static int is_child(uintptr_t h) { return (h & ~DISPATCH_ID_MASK) == DISPATCH_CHILD; }

static uintptr_t remote(uintptr_t process, u32 op, u32 rights, const void *address, uint64_t second,
                        uint64_t third, uint64_t fourth) {
    const uint64_t args[4] = {(uintptr_t)address, second, third, fourth};
    if (!process) {
        SetLastError(6);
        return 0;
    }
    if (!is_child(process)) return WxeRemoteMemory(process, op, args);
    uintptr_t own = wxe_child_process(process, rights, 0);
    if (!own) return 0;
    uintptr_t result = WxeRemoteMemory(own, op, args);
    u32 error = result ? 0 : GetLastError();
    dispatch_close(own);
    if (error) SetLastError(error);
    return result;
}

EXPORT int ReadProcessMemory(uintptr_t process, const void *address, void *out, size_t bytes, size_t *done) {
    return !!remote(process, READ, VM_READ, address, (uintptr_t)out, bytes, (uintptr_t)done);
}
EXPORT int WriteProcessMemory(uintptr_t process, void *address, const void *data, size_t bytes, size_t *done) {
    return !!remote(process, WRITE, VM_WRITE | VM_OPERATION, address, (uintptr_t)data, bytes, (uintptr_t)done);
}
EXPORT size_t VirtualQueryEx(uintptr_t process, const void *address, void *out, size_t bytes) {
    if (process == SELF) return VirtualQuery(address, out, bytes);
    return remote(process, QUERY, LIMITED_QUERY, address, (uintptr_t)out, bytes, 0);
}
EXPORT int VirtualProtectEx(uintptr_t process, void *address, size_t bytes, u32 protection, u32 *old) {
    if (process == SELF) return VirtualProtect(address, bytes, protection, old);
    return !!remote(process, PROTECT, VM_OPERATION, address, bytes, protection, (uintptr_t)old);
}
EXPORT void *VirtualAllocEx(uintptr_t process, void *address, size_t bytes, u32 kind, u32 protection) {
    if (process == SELF) return VirtualAlloc(address, bytes, kind, protection);
    return (void *)remote(process, ALLOCATE, VM_OPERATION, address, bytes, kind, protection);
}
EXPORT int VirtualFreeEx(uintptr_t process, void *address, size_t bytes, u32 kind) {
    if (process == SELF) return VirtualFree(address, bytes, kind);
    return !!remote(process, FREE, VM_OPERATION, address, bytes, kind, 0);
}

static u32 memory_status(void) {
    switch (GetLastError()) {
    case 5: return 0xc0000022u;
    case 6: return 0xc0000008u;
    case 299: return 0x8000000du; // STATUS_PARTIAL_COPY
    default: return 0xc0000005u;
    }
}
EXPORT u32 NtReadVirtualMemory(uintptr_t process, const void *address, void *out, size_t bytes, size_t *done) {
    return ReadProcessMemory(process, address, out, bytes, done) ? 0 : memory_status();
}
EXPORT u32 NtWriteVirtualMemory(uintptr_t process, void *address, const void *data, size_t bytes, size_t *done) {
    return WriteProcessMemory(process, address, data, bytes, done) ? 0 : memory_status();
}

DISPATCH_IMPORT u32 WxeNtQueryInformationProcess(uintptr_t, u32, void *, u32, u32 *);
EXPORT u32 NtQueryInformationProcess(uintptr_t process, u32 class, void *out, u32 bytes, u32 *used) {
    if (!is_child(process)) return WxeNtQueryInformationProcess(process, class, out, bytes, used);
    uintptr_t own = wxe_child_process(process, LIMITED_QUERY, 0);
    if (!own) return 0xc0000008u;
    u32 status = WxeNtQueryInformationProcess(own, class, out, bytes, used);
    dispatch_close(own);
    return status;
}

// The first thread of a child shares its number with the process.
enum { SUSPEND_FIRST = 3, RESUME_FIRST = 4 };
static u32 first_thread(uintptr_t thread, u32 mode) {
    if (!(thread & 1)) {
        SetLastError(6);
        return UINT32_MAX;
    }
    // Reach the record through the process number, not through its other handle.
    uintptr_t wxe_child_owner(uintptr_t, u32);
    uintptr_t own = wxe_child_owner(thread, SUSPEND_RESUME);
    if (!own) return UINT32_MAX;
    u32 count = WxeSuspend(own, mode, NULL), error = count == UINT32_MAX ? GetLastError() : 0;
    dispatch_close(own);
    if (error) SetLastError(error);
    return count;
}
EXPORT u32 SuspendThread(uintptr_t thread) {
    return is_child(thread) ? first_thread(thread, SUSPEND_FIRST) : WxeSuspend(thread, 0, NULL);
}
EXPORT u32 ResumeThread(uintptr_t thread) {
    return is_child(thread) ? first_thread(thread, RESUME_FIRST) : WxeResumeThread(thread);
}

// ---- Registers of a thread. The kernel waits until a suspended thread
// stands still. One inside a system call is reported as such on request, as
// changes to it take effect only when the call returns.
typedef struct {
    uint64_t home[6];
    u32 flags, mxcsr;
    uint16_t cs, ds, es, fs, gs, ss;
    u32 eflags;
    uint64_t debug[6];
    uint64_t rax, rcx, rdx, rbx, rsp, rbp, rsi, rdi, r8, r9, r10, r11, r12, r13, r14, r15, rip;
    uint8_t fx[512];
    uint8_t vector[464];
} ThreadContext;
_Static_assert(sizeof(ThreadContext) == 1232 && __builtin_offsetof(ThreadContext, rip) == 248, "CONTEXT");
typedef struct {
    uint64_t rax, rbx, rcx, rdx, rsi, rdi, rbp, r8, r9, r10, r11, r12, r13, r14, r15, rsp, rip, rflags, cs, ss, fs, gs;
    u32 call, fpu; // To write: CONTROL and INTEGER in place of `call`
    uint8_t fx[512];
} KernelContext;
_Static_assert(sizeof(KernelContext) == 696, "kernel context");
enum {
    READ_CONTEXT = 5, WRITE_CONTEXT = 6,
    AMD64 = 0x100000, CONTROL = 1, INTEGER = 2, SEGMENTS = 4, FLOATING = 8, DEBUGGING = 16,
    SERVICE_ACTIVE = 0x10000000, EXCEPTION_REQUEST = 0x40000000
};
#define EXCEPTION_REPORTING 0x80000000u

EXPORT int GetThreadContext(uintptr_t thread, ThreadContext *out) {
    if (!out || !(out->flags & AMD64)) {
        SetLastError(out ? 87 : 998);
        return 0;
    }
    u32 flags = out->flags;
    KernelContext k = {.fpu = !!(flags & FLOATING)};
    if (is_child(thread)) {
        SetLastError(50);
        return 0;
    }
    if (!WxeSuspend(thread, READ_CONTEXT, &k)) return 0;
    if (flags & CONTROL) {
        out->rip = k.rip, out->rsp = k.rsp, out->eflags = (u32)k.rflags;
        out->cs = 0x33, out->ss = 0x2b;
    }
    if (flags & INTEGER) {
        out->rax = k.rax, out->rbx = k.rbx, out->rcx = k.rcx, out->rdx = k.rdx;
        out->rsi = k.rsi, out->rdi = k.rdi, out->rbp = k.rbp;
        out->r8 = k.r8, out->r9 = k.r9, out->r10 = k.r10, out->r11 = k.r11;
        out->r12 = k.r12, out->r13 = k.r13, out->r14 = k.r14, out->r15 = k.r15;
    }
    if (flags & SEGMENTS) out->ds = out->es = out->gs = 0x2b, out->fs = 0x53;
    if (flags & FLOATING) {
        __builtin_memcpy(out->fx, k.fx, sizeof k.fx);
        __builtin_memcpy(&out->mxcsr, k.fx + 24, 4);
    }
    if (flags & DEBUGGING) __builtin_memset(out->debug, 0, sizeof out->debug);
    // Only what was filled in stays named.
    out->flags = AMD64 | (flags & (CONTROL | INTEGER | SEGMENTS | FLOATING | DEBUGGING | EXCEPTION_REQUEST));
    if (flags & EXCEPTION_REQUEST) out->flags |= EXCEPTION_REPORTING | (k.call ? SERVICE_ACTIVE : 0);
    return 1;
}

EXPORT int SetThreadContext(uintptr_t thread, const ThreadContext *in) {
    if (!in || !(in->flags & AMD64)) {
        SetLastError(in ? 87 : 998);
        return 0;
    }
    // Hardware breakpoints of a program are not available.
    if (is_child(thread) || (in->flags & DEBUGGING && in->debug[5] & 0xff)) {
        SetLastError(50);
        return 0;
    }
    KernelContext k = {.call = in->flags & (CONTROL | INTEGER), .fpu = !!(in->flags & FLOATING)};
    if (in->flags & CONTROL) k.rip = in->rip, k.rsp = in->rsp, k.rflags = in->eflags;
    if (in->flags & INTEGER) {
        k.rax = in->rax, k.rbx = in->rbx, k.rcx = in->rcx, k.rdx = in->rdx;
        k.rsi = in->rsi, k.rdi = in->rdi, k.rbp = in->rbp;
        k.r8 = in->r8, k.r9 = in->r9, k.r10 = in->r10, k.r11 = in->r11;
        k.r12 = in->r12, k.r13 = in->r13, k.r14 = in->r14, k.r15 = in->r15;
    }
    if (k.fpu) {
        __builtin_memcpy(k.fx, in->fx, sizeof k.fx);
        __builtin_memcpy(k.fx + 24, &in->mxcsr, 4);
    }
    return !!WxeSuspend(thread, WRITE_CONTEXT, &k);
}
static u32 context_status(int ok) {
    if (ok) return 0;
    switch (GetLastError()) {
    case 5: return 0xc0000022u;
    case 6: return 0xc0000008u;
    case 87: return 0xc000000du;
    case 998: return 0xc0000005u;
    case 50: return 0xc00000bbu;
    default: return 0xc0000001u;
    }
}
EXPORT u32 NtGetContextThread(uintptr_t thread, ThreadContext *out) { return context_status(GetThreadContext(thread, out)); }
EXPORT u32 NtSetContextThread(uintptr_t thread, const ThreadContext *in) { return context_status(SetThreadContext(thread, in)); }
