// SPDX-License-Identifier: MIT
// The process services of the kernel under the names that kernel32.dll of
// WXE has for them, for PE32.
#pragma once
#include "runtime.h"
extern uint64_t wxe_call_wide(u32, u32, uint64_t, uint64_t, u32); // see gate.asm
extern u32 __stdcall OpenProcess(u32, int, u32);
#define WxeSpawnChild(app, args, wide, fds) wxe_call_wide(0x29f, U(app), U(args), wide, U(fds))
#define WxePollIdle(handle, code, by_handle) wxe_call(0x2db, handle, U(code), by_handle, 0)
#define WxePollChild(tid, code, detach) wxe_call(0x2a0, tid, U(code), detach, 0)
static inline uint64_t WxeRestrict(u32 op, uint64_t handle, uint64_t bits) {
    if (!op && handle == UINTPTR_MAX) handle = UINT64_MAX; // this process
    return wxe_call_wide(0x31d, op, handle, bits, 0);
}
static inline int WxeNativeDuplicate(uintptr_t from, uintptr_t handle, uintptr_t to, uintptr_t *out, u32 access,
                                     int inherit, u32 flags) {
    uint64_t value = 0;
    if (!wxe_call8(0x273, from, handle, to, U(&value), access, inherit, flags, 0)) return 0;
    if (out) *out = (uintptr_t)value;
    return 1;
}
extern u32 __stdcall GetCurrentProcessId(void);
static inline u32 WxeNativeProcessId(uintptr_t process) {
    // The kernel knows the pseudo handle in 64 bits only.
    return process == UINTPTR_MAX ? GetCurrentProcessId() : wxe_call(0x2dd, process, 0, 0, 0);
}
static inline int WxeNativeExitCode(uintptr_t process, u32 *code) { return wxe_call(0x2dd, process, 2, U(code), 0); }
static inline int WxeTerminateChild(uintptr_t tid, u32 code) { return (int)wxe_call(0x30c, tid, code, 0, 0); }
static inline u32 WxePriorityClass(uintptr_t process, uintptr_t wanted, u32 op) {
    return wxe_call(0x31f, process, wanted, op, 0);
}
