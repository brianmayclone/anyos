// SPDX-License-Identifier: MIT
// Memory and first thread of another process on PE32+. The kernel checks the
// rights of the handle. CreateProcess handles stand for a record of this
// process and are exchanged for the kernel handle behind it.
#include "dispatcher.h"
#define EXPORT __declspec(dllexport)

DISPATCH_IMPORT uintptr_t WxeRemoteMemory(uintptr_t, u32, const uint64_t *);
DISPATCH_IMPORT u32 WxeSuspend(uintptr_t, u32);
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
    u32 count = WxeSuspend(own, mode), error = count == UINT32_MAX ? GetLastError() : 0;
    dispatch_close(own);
    if (error) SetLastError(error);
    return count;
}
EXPORT u32 SuspendThread(uintptr_t thread) {
    return is_child(thread) ? first_thread(thread, SUSPEND_FIRST) : WxeSuspend(thread, 0);
}
EXPORT u32 ResumeThread(uintptr_t thread) {
    return is_child(thread) ? first_thread(thread, RESUME_FIRST) : WxeResumeThread(thread);
}
