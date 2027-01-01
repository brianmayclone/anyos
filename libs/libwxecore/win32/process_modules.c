// SPDX-License-Identifier: MIT
// PE32 PSAPI queries for the modules of a process, and its working set.
#include "runtime.h"
u32 __stdcall GetLastError(void);
u32 __stdcall GetProcessId(u32);
u32 __stdcall GetModuleHandleW(const u16 *);
u32 __stdcall GetCurrentProcess(void);
u32 __stdcall OpenProcess(u32, int, u32);
int __stdcall CloseHandle(u32);
u32 __stdcall K32GetModuleFileNameExW(uintptr_t, uintptr_t, u16 *, u32);
int __stdcall K32GetProcessMemoryInfo(uintptr_t, void *, u32);
int __stdcall K32EnumProcesses(u32 *, u32, u32 *);
int __stdcall GlobalMemoryStatusEx(void *);
int __stdcall ReadProcessMemory(u32, const void *, void *, u32, u32 *);
int __stdcall WriteProcessMemory(u32, void *, const void *, u32, u32 *);
int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);

static int fail(u32 error) {
    SetLastError(error);
    return 0;
}
static int known(u32 process) { return process == GetCurrentProcess() || GetProcessId(process); }

// The program comes first, then its libraries in the order of loading.
int WIN(K32EnumProcessModules, 16) K32EnumProcessModules(u32 process, u32 *out, u32 bytes, u32 *needed) {
    if (!needed || (bytes && !out)) return fail(998);
    u32 own = process, count = 0;
    // Handles from CreateProcess belong to the runtime, and so does the one of the process itself.
    if (process >> 24 == 0x51 || process == GetCurrentProcess()) own = OpenProcess(0x410, 0, GetProcessId(process));
    if (!own) return 0;
    for (;; ++count) {
        u32 base = wxe_call(0x311, own, 3 + 256 * count, 0, 0);
        if (!base) break;
        if (count < bytes / 4) out[count] = base;
    }
    u32 error = GetLastError();
    if (own != process) CloseHandle(own);
    if (!count || error != 259) return fail(error);
    *needed = count * 4;
    return 1;
}
int WIN(K32EnumProcessModulesEx, 20)
K32EnumProcessModulesEx(u32 process, u32 *out, u32 bytes, u32 *needed, u32 filter) {
    enum { BITS_64 = 2, ALL = 3 };
    if (filter > ALL) return fail(87);
    if (filter != BITS_64) return K32EnumProcessModules(process, out, bytes, needed);
    if (!needed) return fail(998);
    if (!known(process)) return fail(6);
    *needed = 0; // The other libraries of a program under WOW64 are not shown.
    return 1;
}
int WIN(EnumProcessModulesEx, 20)
EnumProcessModulesEx(u32 process, u32 *out, u32 bytes, u32 *needed, u32 filter) {
    return K32EnumProcessModulesEx(process, out, bytes, needed, filter);
}
int WIN(EnumProcessModules, 16) EnumProcessModules(u32 process, u32 *out, u32 bytes, u32 *needed) {
    return K32EnumProcessModules(process, out, bytes, needed);
}

u32 WIN(K32GetModuleBaseNameW, 16) K32GetModuleBaseNameW(u32 process, u32 module, u16 *out, u32 cap) {
    u16 path[1024];
    if (!out || !cap) return fail(87);
    u32 n = K32GetModuleFileNameExW(process, module, path, 1024), start = 0, i = 0;
    if (!n || n >= 1024) return n ? fail(122) : 0;
    for (u32 j = 0; j < n; ++j)
        if (path[j] == '\\') start = j + 1;
    for (; i + 1 < cap && start + i < n; ++i) out[i] = path[start + i];
    out[i] = 0;
    return i;
}
u32 WIN(K32GetModuleBaseNameA, 16) K32GetModuleBaseNameA(u32 process, u32 module, char *out, u32 cap) {
    u16 name[260];
    char text[520];
    if (!out || !cap) return fail(87);
    if (!K32GetModuleBaseNameW(process, module, name, 260)) return 0;
    int n = WideCharToMultiByte(0, 0, name, -1, text, sizeof text, NULL, NULL) - 1;
    if (n < 0) return 0;
    if ((u32)n >= cap) n = (int)cap - 1;
    __builtin_memcpy(out, text, (u32)n);
    out[n] = 0;
    return (u32)n;
}
u32 WIN(GetModuleBaseNameW, 16) GetModuleBaseNameW(u32 process, u32 module, u16 *out, u32 cap) {
    return K32GetModuleBaseNameW(process, module, out, cap);
}
u32 WIN(GetModuleBaseNameA, 16) GetModuleBaseNameA(u32 process, u32 module, char *out, u32 cap) {
    return K32GetModuleBaseNameA(process, module, out, cap);
}

u32 WIN(GetModuleFileNameExW, 16) GetModuleFileNameExW(u32 process, u32 module, u16 *out, u32 cap) {
    return K32GetModuleFileNameExW(process, module, out, cap);
}
// Base, size and entry point as its headers in memory name them.
int WIN(K32GetModuleInformation, 16) K32GetModuleInformation(u32 process, u32 module, u32 *out, u32 bytes) {
    u8 dos[64], nt[84];
    if (!out || bytes < 12) return fail(out ? 122 : 87);
    if (!module && process == GetCurrentProcess()) module = GetModuleHandleW(NULL);
    if (!ReadProcessMemory(process, PTR(module), dos, sizeof dos, NULL)) return GetLastError() == 299 ? fail(6) : 0;
    u32 at;
    __builtin_memcpy(&at, dos + 60, 4);
    if (dos[0] != 'M' || dos[1] != 'Z' || !ReadProcessMemory(process, PTR(module + at), nt, sizeof nt, NULL) ||
        nt[0] != 'P' || nt[1] != 'E')
        return fail(6);
    u32 entry;
    __builtin_memcpy(&entry, nt + 40, 4);
    __builtin_memcpy(out + 1, nt + 80, 4);
    out[0] = module;
    out[2] = entry ? module + entry : 0;
    return 1;
}
int WIN(GetModuleInformation, 16) GetModuleInformation(u32 process, u32 module, void *out, u32 bytes) {
    return K32GetModuleInformation(process, module, out, bytes);
}

// ntdll names of the memory copies, with an NTSTATUS
static u32 copy_status(int copied) {
    if (copied) return 0;
    const u32 error = GetLastError();
    return error == 299 ? 0x8000000d : error == 5 ? 0xc0000022 : error == 6 ? 0xc0000008 : 0xc0000005;
}
u32 WIN(NtReadVirtualMemory, 20) NtReadVirtualMemory(u32 process, const void *from, void *out, u32 bytes, u32 *done) {
    return copy_status(ReadProcessMemory(process, from, out, bytes, done));
}
u32 WIN(NtWriteVirtualMemory, 20) NtWriteVirtualMemory(u32 process, void *to, const void *from, u32 bytes, u32 *done) {
    return copy_status(WriteProcessMemory(process, to, from, bytes, done));
}

// No process can debug another PE32 process yet.
int WIN(DebugActiveProcess, 4) DebugActiveProcess(u32 id) { return fail(id ? 50 : 87); }
int WIN(DebugActiveProcessStop, 4) DebugActiveProcessStop(u32 id) { return fail(id ? 50 : 87); }

// anyOS has no page file, so no page can leave the working set.
int WIN(K32EmptyWorkingSet, 4) K32EmptyWorkingSet(u32 process) { return known(process) ? 1 : fail(6); }
int WIN(EmptyWorkingSet, 4) EmptyWorkingSet(u32 process) { return K32EmptyWorkingSet(process); }
int WIN(VirtualLock, 8) VirtualLock(void *address, u32 size) {
    // Touch every page: none of them is paged out again.
    if (!address || !size || U(address) + size < U(address)) return fail(87);
    for (u32 at = U(address) & ~4095u, end = U(address) + size - 1;; at += 4096) {
        (void)*(volatile u8 *)PTR(at < U(address) ? U(address) : at);
        if (end - at < 4096) return 1;
    }
}

int WIN(GetProcessMemoryInfo, 12) GetProcessMemoryInfo(u32 process, void *out, u32 bytes) {
    return K32GetProcessMemoryInfo(process, out, bytes);
}
int WIN(K32GetPerformanceInfo, 8) K32GetPerformanceInfo(void *out, u32 bytes) {
    struct {
        u32 size, load;
        uint64_t total, available, commit, commit_free, space, space_free, extended;
    } memory = {.size = sizeof memory};
    struct {
        u32 size, committed, limit, peak, total, available, cache, kernel, paged, nonpaged, page, handles, processes, threads;
    } info = {.size = sizeof info, .page = 4096};
    u32 ids[640], used = 0;
    if (!out || bytes < sizeof info) return fail(24);
    if (!GlobalMemoryStatusEx(&memory) || !K32EnumProcesses(ids, sizeof ids, &used)) return 0;
    info.total = (u32)(memory.total / 4096);
    info.available = (u32)(memory.available / 4096);
    info.limit = (u32)(memory.commit / 4096);
    info.committed = info.peak = (u32)((memory.commit - memory.commit_free) / 4096);
    info.processes = info.threads = used / 4; // no process without a thread
    __builtin_memcpy(out, &info, sizeof info);
    return 1;
}
int WIN(GetPerformanceInfo, 8) GetPerformanceInfo(void *out, u32 bytes) { return K32GetPerformanceInfo(out, bytes); }

// Which pages are in memory is not told to programs.
int WIN(K32QueryWorkingSet, 12) K32QueryWorkingSet(u32 process, void *out, u32 bytes) {
    (void)process, (void)out, (void)bytes;
    SetLastError(50);
    return 0;
}
int WIN(K32QueryWorkingSetEx, 12) K32QueryWorkingSetEx(u32 process, void *out, u32 bytes) {
    return K32QueryWorkingSet(process, out, bytes);
}
