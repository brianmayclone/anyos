// SPDX-License-Identifier: MIT
// Native ARM64 adapters for Win32 calls that differ from the service ABI.
#include "start.h"
#define IMPORT __declspec(dllimport)
#define EXPORT __declspec(dllexport)
IMPORT U8 *RtlGetCurrentPeb(void);
IMPORT void *WxeLoadLibraryA(const void *, void *, U64, void *);
IMPORT void *WxeLoadLibraryW(const void *, void *, U64, void *);
IMPORT U64 WxePluginStarted(U64 base, U32 ok);
IMPORT U64 WxeEnvironmentBlock(U64, void *, U64);
IMPORT void *WxeRawAlloc(U64);
IMPORT int WxeRawFree(void *);
IMPORT U64 WxeRawSize(const void *);
IMPORT void *WxeRawRealloc(void *, U64);
IMPORT U32 NtAllocateVirtualMemory(void *, void **, U64, U64 *, U32, U32);
IMPORT U32 NtFreeVirtualMemory(void *, void **, U64 *, U32);
IMPORT U32 NtProtectVirtualMemory(void *, void **, U64 *, U32, U32 *);
IMPORT U32 NtQuerySystemTime(U64 *);
IMPORT U32 NtQueryPerformanceCounter(U64 *, U64 *);
void SetLastError(U32);
void ExitThread(U32);
int FreeLibrary(void *);

// RTL_USER_PROCESS_PARAMETERS holds real inherited object handles. A
// zero slot keeps the descriptor mapped by the loader at the same index.
static void **startup_streams(void) {
    U8 *params = *(U8 **)(RtlGetCurrentPeb() + 0x20);
    return (void **)(params + 0x20);
}
static void *initial_stream(void **streams, U32 i) {
    return streams[i] ? streams[i] : (void *)((U64)-10 - i);
}

static void *standard[3];
static U32 initialized;
static void init_standard(void) {
    if (__atomic_load_n(&initialized, __ATOMIC_ACQUIRE) == 2) return;
    U32 expected = 0;
    if (__atomic_compare_exchange_n(&initialized, &expected, 1, 0,
                                    __ATOMIC_ACQUIRE, __ATOMIC_RELAXED)) {
        void **streams = startup_streams();
        for (U32 i = 0; i < 3; ++i) standard[i] = initial_stream(streams, i);
        __atomic_store_n(&initialized, 2, __ATOMIC_RELEASE);
    } else {
        while (__atomic_load_n(&initialized, __ATOMIC_ACQUIRE) != 2) __asm__("yield");
    }
}
EXPORT int SetStdHandle(U32 id, void *handle) {
    U32 index = (U32)-10 - id;
    if (index >= 3) { SetLastError(6); return 0; }
    init_standard();
    __atomic_store_n(&standard[index], handle, __ATOMIC_RELEASE);
    return 1;
}
EXPORT void *GetStdHandle(U32 id) {
    U32 index = (U32)-10 - id;
    if (index < 3) {
        init_standard();
        return __atomic_load_n(&standard[index], __ATOMIC_ACQUIRE);
    }
    SetLastError(6);
    return (void *)-1;
}
EXPORT U16 *GetCommandLineW(void) {
    U8 *params = *(U8 **)(RtlGetCurrentPeb() + 0x20);
    return *(U16 **)(params + 0x78);
}
EXPORT char *GetCommandLineA(void) {
    // WXE loader's narrow argument block in the process-wide CRT scratch.
    return *(char **)(RtlGetCurrentPeb() + 0x6800);
}

typedef U16 u16;
typedef U32 u32;
#define NULL ((void *)0)
#define WIN(name, bytes) EXPORT
#define ENV_QUERY(block, bytes) WxeEnvironmentBlock(0, block, bytes)
#define ENV_ALLOC(bytes) WxeRawAlloc(bytes)
#define ENV_FREE(block) WxeRawFree(block)
#include "../win32/environment.h"
EXPORT char *GetEnvironmentStrings(void) { return copy_environment(1); }
EXPORT char *GetEnvironmentStringsA(void) { return GetEnvironmentStrings(); }

// Keep the kernel-provided window flags and add the original startup streams.
IMPORT void WxeGetStartupInfoW(void *);
EXPORT void GetStartupInfoW(void *out) {
    WxeGetStartupInfoW(out);
    if (!out) return;
    void **streams = startup_streams();
    if (!streams[0] && !streams[1] && !streams[2]) return;
    *(U32 *)((U8 *)out + 60) |= 0x100; // STARTF_USESTDHANDLES
    void **handles = (void **)((U8 *)out + 80);
    for (U32 i = 0; i < 3; ++i) handles[i] = initial_stream(streams, i);
}
EXPORT void GetStartupInfoA(void *out) { GetStartupInfoW(out); }
EXPORT int IsDebuggerPresent(void) { return RtlGetCurrentPeb()[2] != 0; }
EXPORT U32 GetACP(void) { return 1252; }
EXPORT U32 GetOEMCP(void) { return GetACP(); }

typedef struct { void *debug; int count, recursion; void *owner; U64 gate, spin; } Critical;
void EnterCriticalSection(Critical *);
void LeaveCriticalSection(Critical *);
static Critical loader = {.count = -1};

// The kernel maps one library after the other and names its initializers in
// *X3. The result 1 asks for another call after a dependency has started.
static void *load(void *(*service)(const void *, void *, U64, void *), const void *name, U32 flags) {
    EnterCriticalSection(&loader);
    U64 base;
    do {
        const StartCall *list = 0;
        base = (U64)service(name, 0, flags, &list);
        if (!base || !list) continue;
        U64 refused;
        const StartCall *end = wxe_attach(list, &refused);
        WxePluginStarted(end ? end->base : refused, end != 0);
        if (!end) base = 0;
    } while (base == 1);
    LeaveCriticalSection(&loader);
    return (void *)base;
}

EXPORT void *LoadLibraryExW(const U16 *name, void *file, U32 flags) {
    if (!name || file) { SetLastError(87); return 0; }
    return load(WxeLoadLibraryW, name, flags);
}
EXPORT void *LoadLibraryExA(const char *name, void *file, U32 flags) {
    if (!name || file) { SetLastError(87); return 0; }
    return load(WxeLoadLibraryA, name, flags);
}
EXPORT void *LoadLibraryW(const U16 *name) { return LoadLibraryExW(name, 0, 0); }
EXPORT void *LoadLibraryA(const char *name) { return LoadLibraryExA(name, 0, 0); }
EXPORT void FreeLibraryAndExitThread(void *module, U32 code) {
    FreeLibrary(module);
    ExitThread(code);
}

static int success(U32 status) {
    if (!status) return 1;
    switch (status) {
    case 0xc0000008: SetLastError(6); break;
    case 0xc0000017: SetLastError(8); break;
    case 0xc0000018: case 0xc00000a0: SetLastError(487); break;
    case 0xc0000022: SetLastError(5); break;
    case 0xc0000005: SetLastError(998); break;
    default: SetLastError(87);
    }
    return 0;
}
EXPORT void *VirtualAllocEx(void *process, void *base, U64 bytes, U32 type, U32 protect) {
    return success(NtAllocateVirtualMemory(process, &base, 0, &bytes, type, protect)) ? base : 0;
}
EXPORT void *VirtualAlloc(void *base, U64 bytes, U32 type, U32 protect) {
    return VirtualAllocEx((void *)-1, base, bytes, type, protect);
}
EXPORT int VirtualFreeEx(void *process, void *base, U64 bytes, U32 type) {
    return success(NtFreeVirtualMemory(process, &base, &bytes, type));
}
EXPORT int VirtualFree(void *base, U64 bytes, U32 type) {
    return VirtualFreeEx((void *)-1, base, bytes, type);
}
EXPORT int VirtualProtectEx(void *process, void *base, U64 bytes, U32 protect, U32 *old) {
    return success(NtProtectVirtualMemory(process, &base, &bytes, protect, old));
}
EXPORT int VirtualProtect(void *base, U64 bytes, U32 protect, U32 *old) {
    return VirtualProtectEx((void *)-1, base, bytes, protect, old);
}

#include "heap.h"

EXPORT int QueryPerformanceCounter(U64 *value) {
    return success(NtQueryPerformanceCounter(value, 0));
}
EXPORT int QueryPerformanceFrequency(U64 *value) {
    U64 counter;
    return value && success(NtQueryPerformanceCounter(&counter, value));
}
EXPORT U64 GetTickCount64(void) {
    U64 ticks, hz;
    return !NtQueryPerformanceCounter(&ticks, &hz) && hz >= 1000 ? ticks / (hz / 1000) : 0;
}
EXPORT U32 GetTickCount(void) { return (U32)GetTickCount64(); }
EXPORT void GetSystemTimeAsFileTime(U64 *time) { NtQuerySystemTime(time); }
EXPORT void GetSystemTimePreciseAsFileTime(U64 *time) { NtQuerySystemTime(time); }

// Older WXE service 0x229 reports Intel CPU fields on every host.
IMPORT int WxeGetSystemInfo(U32 *);
EXPORT void GetSystemInfo(U32 *info) {
    if (WxeGetSystemInfo(info) && info[0] == 9) {
        info[0] = 12;  // PROCESSOR_ARCHITECTURE_ARM64
        info[9] = 0;   // No legacy processor type
    }
}
EXPORT void GetNativeSystemInfo(U32 *info) { GetSystemInfo(info); }

// Prefer the processor features published by the kernel on this machine.
EXPORT int IsProcessorFeaturePresent(U32 feature) {
    if (feature >= 64) return 0;
    // Older WXE kernels do not map KUSER_SHARED_DATA.
    extern U64 VirtualQuery(const void *, void *, U64);
    U64 region[6];
    const volatile U8 *shared = (const volatile U8 *)0x7ffe0000;
    if (VirtualQuery((const void *)shared, region, sizeof region) == sizeof region &&
        (U32)region[4] == 0x1000 && (region[4] >> 32) == 2)
        return shared[0x274 + feature] != 0;
    switch (feature) {
    case 12: // PF_NX_ENABLED
    case 18: // PF_ARM_VFP_32_REGISTERS_AVAILABLE
    case 19: // PF_ARM_NEON_INSTRUCTIONS_AVAILABLE
    case 23: // PF_FASTFAIL_AVAILABLE
    case 24: // PF_ARM_DIVIDE_INSTRUCTION_AVAILABLE
    case 25: // PF_ARM_64BIT_LOADSTORE_ATOMIC
    case 29: // PF_ARM_V8_INSTRUCTIONS_AVAILABLE
        return 1;
    default:
        return 0;
    }
}
