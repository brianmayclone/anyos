// SPDX-License-Identifier: MIT
// ntdll services for the memory and the state of a process on PE32, and their
// Win32 names. Launchers and copy protections look them up by name.
#include "runtime.h"
u32 __stdcall GetLastError(void);
u32 __stdcall GetCurrentProcess(void);
u32 __stdcall GetCurrentProcessId(void);
u32 __stdcall GetProcessId(u32);
u32 __stdcall OpenProcess(u32, int, u32);
int __stdcall GetExitCodeProcess(u32, u32 *);
int __stdcall IsWow64Process(u32, int *);
int __stdcall GetProcessAffinityMask(u32, u32 *, u32 *);
int __stdcall TerminateProcess(u32, u32);
u32 __stdcall CreateToolhelp32Snapshot(u32, u32);
int __stdcall Process32FirstW(u32, void *);
int __stdcall Process32NextW(u32, void *);
int __stdcall CloseHandle(u32);
int __stdcall VirtualFree(void *, u32, u32);
int __stdcall VirtualProtect(void *, u32, u32, u32 *);
u32 __stdcall VirtualQuery(const void *, u32 *, u32);
u32 __stdcall K32GetModuleFileNameExA(u32, u32, char *, u32);
u32 __stdcall K32GetMappedFileNameW(uintptr_t, const void *, u16 *, u32);
void __stdcall Sleep(u32);

enum {
    NT_NOT_IMPLEMENTED = 0xc0000002u,
    NT_BAD_CLASS = 0xc0000003u,
    NT_SIZE_MISMATCH = 0xc0000004u,
    NT_FAULT = 0xc0000005u,
    NT_BAD_HANDLE = 0xc0000008u,
    NT_NO_CLIENT = 0xc000000bu,
    NT_BAD_ARG = 0xc000000du,
    NT_DENIED = 0xc0000022u,
    NT_NOT_COMMITTED = 0xc000002du,
    NT_BAD_PROTECTION = 0xc0000045u,
    NT_NO_FILE = 0xc0000098u,
    NT_NOT_SUPPORTED = 0xc00000bbu,
    NT_BAD_ADDRESS = 0xc0000141u,
    NT_NO_DEBUG_PORT = 0xc0000353u,
};
static int own(u32 process) { return process == UINT32_MAX || GetProcessId(process) == GetCurrentProcessId(); }

// ---- Memory of the calling process
u32 WIN(NtAllocateVirtualMemory, 24) NtAllocateVirtualMemory(u32 process, void **base, u32 zero_bits, u32 *size, u32 kind,
                                                             u32 protection) {
    if (!base || !size) return NT_FAULT;
    if (!own(process) || zero_bits) return NT_NOT_SUPPORTED;
    uint64_t at = U(*base), bytes = *size;
    u32 status = wxe_call8(9, 0, U(&at), 0, U(&bytes), kind, protection, 0, 0);
    if (!status) *base = PTR((u32)at), *size = (u32)bytes;
    return status;
}
u32 WIN(NtFreeVirtualMemory, 16) NtFreeVirtualMemory(u32 process, void **base, u32 *size, u32 kind) {
    if (!base || !size) return NT_FAULT;
    if (!own(process)) return NT_NOT_SUPPORTED;
    uint64_t at = U(*base), bytes = *size;
    u32 status = wxe_call(10, 0, U(&at), U(&bytes), kind);
    if (!status) *base = PTR((u32)at), *size = (u32)bytes;
    return status;
}
int WIN(VirtualFreeEx, 16) VirtualFreeEx(u32 process, void *address, u32 size, u32 kind) {
    if (own(process)) return VirtualFree(address, size, kind);
    SetLastError(5);
    return 0;
}
u32 WIN(NtProtectVirtualMemory, 20) NtProtectVirtualMemory(u32 process, void **base, u32 *size, u32 protection, u32 *old) {
    if (!base || !size || !old) return NT_FAULT;
    if (!own(process)) return NT_NOT_SUPPORTED;
    const u32 first = U(*base) & ~4095u, end = (U(*base) + *size + 4095) & ~4095u;
    if (!VirtualProtect(*base, *size, protection, old)) return GetLastError() == 87 ? NT_BAD_PROTECTION : NT_NOT_COMMITTED;
    *base = PTR(first), *size = end - first;
    return 0;
}
u32 WIN(NtQueryVirtualMemory, 24) NtQueryVirtualMemory(u32 process, const void *at, u32 class, void *out, u32 size, u32 *used) {
    enum { MEMORY_BASIC = 0, MEMORY_MAPPED_NAME = 2, BASIC_BYTES = 28, NAME_UNITS = 520 };
    if (class == MEMORY_BASIC) {
        if (size < BASIC_BYTES) return NT_SIZE_MISMATCH;
        if (!own(process)) return NT_NOT_SUPPORTED;
        if (!VirtualQuery(at, out, size)) return NT_BAD_ARG;
        if (used) *used = BASIC_BYTES;
        return 0;
    }
    if (class != MEMORY_MAPPED_NAME) return NT_BAD_CLASS;
    // A UNICODE_STRING, followed by its text
    u16 name[NAME_UNITS];
    u32 units = K32GetMappedFileNameW(process, at, name, NAME_UNITS);
    if (!units) return GetLastError() == 6 ? NT_BAD_HANDLE : own(process) ? NT_NO_FILE : NT_BAD_ADDRESS;
    const u32 bytes = 8 + 2 * units + 2;
    if (used) *used = bytes;
    if (size < bytes) return 0x80000005; // STATUS_BUFFER_OVERFLOW
    struct { u16 length, capacity; u16 *text; } *string = out;
    string->text = (u16 *)(string + 1);
    __builtin_memcpy(string->text, name, 2 * units);
    string->text[units] = 0;
    string->length = (u16)(2 * units), string->capacity = (u16)(2 * units + 2);
    return 0;
}

// ---- State of a process
static u32 parent_of(u32 id) {
    struct { u32 size, usage, id, heap, module, threads, parent; int priority; u32 flags; u16 name[260]; } entry;
    u32 found = 0, list = CreateToolhelp32Snapshot(2, 0); // TH32CS_SNAPPROCESS
    if (list == UINT32_MAX) return 0;
    entry.size = sizeof entry;
    for (int more = Process32FirstW(list, &entry); more && !found; more = Process32NextW(list, &entry))
        if (entry.id == id) found = entry.parent;
    CloseHandle(list);
    return found;
}
u32 WIN(NtQueryInformationProcess, 20) NtQueryInformationProcess(u32 process, u32 class, u32 *out, u32 size, u32 *used) {
    enum { BASIC = 0, DEBUG_PORT = 7, WOW64 = 26, DEBUG_OBJECT = 30, DEBUG_FLAGS = 31, HANDLE_TABLE = 58 };
    if (class == HANDLE_TABLE && process == UINT32_MAX) return wxe_call8(12, process, class, U(out), size, U(used), 0, 0, 0);
    if (class != BASIC && class != DEBUG_PORT && class != WOW64 && class != DEBUG_OBJECT && class != DEBUG_FLAGS)
        return NT_BAD_CLASS;
    const u32 bytes = class == BASIC ? 24 : 4, id = process == UINT32_MAX ? GetCurrentProcessId() : GetProcessId(process);
    if (size != bytes) return NT_SIZE_MISMATCH;
    if (!out) return NT_FAULT;
    if (!id) return NT_BAD_HANDLE;
    // The process block has the same place in every program with 32 bits. Of
    // the others, such a program does not learn it.
    int narrow = own(process);
    if (!narrow && !IsWow64Process(process, &narrow)) narrow = 0;
    const u32 peb = narrow ? *(u32 *)PTR(U(teb()) + 0x30) : 0;
    if (used) *used = bytes;
    switch (class) {
    case DEBUG_PORT: *out = 0; return 0; // No debugger can attach to a PE32 process yet.
    case DEBUG_FLAGS: *out = 1; return 0;
    case DEBUG_OBJECT: *out = 0; return NT_NO_DEBUG_PORT;
    case WOW64: *out = peb; return 0;
    }
    u32 code = 259, mask = 1, system;
    GetExitCodeProcess(process, &code);
    GetProcessAffinityMask(process, &mask, &system);
    out[0] = code, out[1] = peb, out[2] = mask, out[3] = 8, out[4] = id, out[5] = parent_of(id);
    return 0;
}
typedef struct { u32 length, root; const void *name; u32 flags; void *security, *quality; } NtAttributes;
typedef struct { u32 process, thread; } ClientId;
u32 WIN(NtOpenProcess, 16) NtOpenProcess(u32 *out, u32 access, const NtAttributes *a, const ClientId *id) {
    enum { INHERIT = 2 };
    if (!out || !a) return NT_FAULT;
    if (a->length != sizeof *a || a->name || !id) return NT_BAD_ARG;
    u32 h = OpenProcess(access, !!(a->flags & INHERIT), id->process);
    if (!h) return GetLastError() == 87 ? NT_NO_CLIENT : NT_DENIED;
    *out = h;
    return 0;
}
int WIN(CheckRemoteDebuggerPresent, 8) CheckRemoteDebuggerPresent(u32 process, int *present) {
    if (!present || (process != UINT32_MAX && !GetProcessId(process))) {
        SetLastError(present ? 6 : 87);
        return 0;
    }
    *present = 0;
    return 1;
}
u32 WIN(NtTerminateProcess, 8) NtTerminateProcess(u32 process, u32 status) {
    return TerminateProcess(process ? process : GetCurrentProcess(), status) ? 0 : NT_BAD_HANDLE;
}
u32 WIN(NtDelayExecution, 8) NtDelayExecution(int alertable, const int64_t *time) {
    (void)alertable;
    if (!time) return NT_FAULT;
    if (*time > 0) return NT_NOT_IMPLEMENTED; // a moment of the clock
    uint64_t left = 0u - (uint64_t)*time; // units of 100 ns
    u32 low = (u32)left, rest = (u32)(left >> 32), ms;
    if (rest >= 10000) return Sleep(UINT32_MAX - 1), 0;
    __asm__("divl %4" : "=a"(ms), "=d"(rest) : "0"(low), "1"(rest), "r"(10000));
    Sleep(ms + !!rest);
    return 0;
}

u32 WIN(GetModuleFileNameExA, 16) GetModuleFileNameExA(u32 process, u32 module, char *out, u32 room) {
    return K32GetModuleFileNameExA(process, module, out, room);
}

#define ZW(name, bytes) __pragma(comment(linker, "/export:Zw" #name "=_Nt" #name "@" #bytes))
ZW(AllocateVirtualMemory, 24)
ZW(FreeVirtualMemory, 16)
ZW(ProtectVirtualMemory, 20)
ZW(QueryVirtualMemory, 24)
ZW(ReadVirtualMemory, 20)
ZW(WriteVirtualMemory, 20)
ZW(QueryInformationProcess, 20)
ZW(SetInformationThread, 16)
ZW(TerminateProcess, 8)
ZW(OpenProcess, 16)
ZW(DelayExecution, 8)
