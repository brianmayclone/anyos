// SPDX-License-Identifier: MIT
// Kernel queries behind the shared names of processes
u32 WIN(GetProcessId, 4) GetProcessId(u32);
u32 __stdcall OpenProcess(u32, int, u32);
static int refuse(u32 error) {
    SetLastError(error);
    return 0;
}
static int names_own_process(uintptr_t process) {
    return process == GetCurrentProcess() || (process && GetProcessId(process) == GetCurrentProcessId());
}
static u32 WxeProcessQuery(uintptr_t process, u32 mode, void *out) { return wxe_call(0x2dd, process, mode, U(out), 0); }
// Handles from CreateProcess belong to the runtime.
static uintptr_t kernel_process(uintptr_t process) {
    if (process >> 24 != 0x51) return process;
    u32 pid = GetProcessId(process);
    return pid ? OpenProcess(0x1000, 0, pid) : 0;
}
static void close_process(uintptr_t process) { wxe_call(3, process, 0, 0, 0); }
#define NAMES_API(name, bytes) WIN(name, bytes)
#include "../process_names.h"
WIN(GetProcessImageFileNameW, 12) u32 GetProcessImageFileNameW(uintptr_t process, u16 *out, u32 cap) {
    return K32GetProcessImageFileNameW(process, out, cap);
}
WIN(GetProcessImageFileNameA, 12) u32 GetProcessImageFileNameA(uintptr_t process, char *out, u32 cap) {
    return K32GetProcessImageFileNameA(process, out, cap);
}
