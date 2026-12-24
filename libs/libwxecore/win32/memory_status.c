// SPDX-License-Identifier: MIT
// Shared PE32/PE32+ processor and memory queries. The kernel reports KiB.
#include "dispatcher.h"

DISPATCH_IMPORT void *__stdcall VirtualAlloc(void *, uintptr_t, u32, u32);

// StackBase is in NT_TIB, DeallocationStack further back in the TEB. The
// StackLimit of NT_TIB lies above the guard page and the overflow reserve.
void WIN(GetCurrentThreadStackLimits, 8) GetCurrentThreadStackLimits(uintptr_t *low, uintptr_t *high) {
    uintptr_t limit, base;
#ifdef _WIN64
    __asm__ volatile ("movq %%gs:0x1478, %0; movq %%gs:8, %1" : "=r"(limit), "=r"(base));
#else
    __asm__ volatile ("movl %%fs:0xe0c, %0; movl %%fs:4, %1" : "=r"(limit), "=r"(base));
#endif
    *low = limit;
    *high = base;
}

#ifdef _M_IX86
static u32 WxeStackGuard(u32 op, uintptr_t value) { return wxe_call(0x319, op, value, 0, 0); }
#else
DISPATCH_IMPORT u32 WxeStackGuard(u32, uintptr_t);
#endif

// Handlers of a stack overflow run on the pages below the guard page. The
// guarantee only grows, and the previous size is returned.
int WIN(SetThreadStackGuarantee, 4) SetThreadStackGuarantee(u32 *bytes) {
    if (!bytes) {
        SetLastError(87);
        return 0;
    }
    u32 previous = WxeStackGuard(0, *bytes);
    if (previous == UINT32_MAX) {
        SetLastError(87);
        return 0;
    }
    *bytes = previous;
    return 1;
}

// The CRT calls this after it has left the overflowed frames.
__declspec(dllexport) int __cdecl _resetstkoflw(void) { return WxeStackGuard(1, 0) == 1; }

#ifdef _WIN64
DISPATCH_IMPORT size_t VirtualQuery(const void *, void *, size_t);

// DiscardVirtualMemory accepts only complete writable private pages.
// MEM_RESET then checks the calling address space, reservation and commit
// range again while discarding frames. It never grants write permission.
u32 WIN(DiscardVirtualMemory, 8) DiscardVirtualMemory(void *address, size_t size) {
    uintptr_t base = (uintptr_t)address;
    if (!base || !size || ((base | size) & 4095) || size > UINTPTR_MAX - base)
        return 87;
    struct {
        uintptr_t base, allocation;
        u32 initial, partition;
        size_t size;
        u32 state, protect, type, pad;
    } region;
    if (VirtualQuery(address, &region, sizeof region) != sizeof region ||
        region.state != 0x1000 || region.protect != 4 || region.type != 0x20000 ||
        base < region.base || size > region.size || base - region.base > region.size - size)
        return 87;
    return VirtualAlloc(address, size, 0x80000, 4) == address ? 0 : 87;
}
#endif

#ifdef _M_IX86
// Only the current-process pseudo handle can reach this data allocator.
// Preserve the native reservation, ownership and page protection checks.
typedef void *DataPage;
DataPage WIN(VirtualAllocEx, 20) VirtualAllocEx(uintptr_t process, void *address, uintptr_t size,
                                          u32 type, u32 protection) {
    if (process != UINTPTR_MAX) {
        SetLastError(6);
        return NULL;
    }
    if (protection != 1 && protection != 2 && protection != 4) {
        SetLastError(50);
        return NULL;
    }
    return VirtualAlloc(address, size, type, protection);
}
#endif

typedef struct {
    uint64_t installed, managed, free, used, load;
} Stats;
#ifdef _M_IX86
static u32 WxeMemoryStats(Stats *s, u32 size) { return wxe_call(0x2b0, U(s), size, 0, 0); }
static u32 WxeSmbios(void *out, u32 size) { return wxe_call(0x314, U(out), size, 0, 0); }
#else
DISPATCH_IMPORT u32 WxeMemoryStats(void *, u32);
DISPATCH_IMPORT u32 WxeSmbios(void *, u32);
DISPATCH_IMPORT u32 WxeCurrentProcessQuery(uintptr_t);
#endif

// PROCESS_MEMORY_COUNTERS and PROCESS_MEMORY_COUNTERS_EX share a prefix: two
// DWORDs and eight SIZE_T. The kernel always answers with 64-bit fields.
// Validate the handle before querying the caller's address space.
int WIN(K32GetProcessMemoryInfo, 12) K32GetProcessMemoryInfo(uintptr_t process, void *out, u32 bytes) {
    enum { BASE = 8 + 8 * sizeof(uintptr_t), EXTENDED = BASE + sizeof(uintptr_t) };
#ifdef _M_IX86
    if (process != UINTPTR_MAX && !wxe_call(0x2dd, process, 1, 0, 0))
        return 0;
#else
    if (process != UINTPTR_MAX && !WxeCurrentProcessQuery(process))
        return 0;
#endif
    if (!out || bytes < BASE) {
        SetLastError(87);
        return 0;
    }
    struct {
        u32 size, faults;
        uint64_t fields[9];
    } counters = {0};
    if (!WxeMemoryStats((void *)&counters, sizeof counters) || counters.size != sizeof counters) {
        // Older kernels only know the two-field capacity query.
        SetLastError(50);
        return 0;
    }
    u32 size = bytes >= EXTENDED ? EXTENDED : BASE;
    ((u32 *)out)[0] = size;
    ((u32 *)out)[1] = counters.faults;
    uintptr_t *fields = (uintptr_t *)((u32 *)out + 2);
    for (u32 i = 0; i < (size - 8) / sizeof *fields; i++)
        fields[i] = counters.fields[i] > UINTPTR_MAX ? UINTPTR_MAX : (uintptr_t)counters.fields[i];
    return 1;
}

// The limits of the working set. Windows takes them as a wish unless a flag
// makes them hard. Pages never leave memory here, so a wish is kept for
// queries, and a hard limit is refused.
static uintptr_t working_set[2] = {50 * 4096, 345 * 4096};
static int own_process(uintptr_t process) {
#ifdef _M_IX86
    return process == UINTPTR_MAX || wxe_call(0x2dd, process, 1, 0, 0);
#else
    return process == UINTPTR_MAX || WxeCurrentProcessQuery(process);
#endif
}
int WIN(SetProcessWorkingSetSizeEx, 16)
    SetProcessWorkingSetSizeEx(uintptr_t process, uintptr_t least, uintptr_t most, u32 flags) {
    if (!own_process(process)) return 0;
    const int empty = least == UINTPTR_MAX && most == UINTPTR_MAX; // nothing can be paged out
    const int both = (flags & 3) == 3 || (flags & 12) == 12;
    if (flags & ~15u || both || (!empty && (least > most || most < 13 * 4096))) {
        SetLastError(87);
        return 0;
    }
    if (flags & 5) { // QUOTA_LIMITS_HARDWS_MIN_ENABLE, _MAX_ENABLE
        SetLastError(50);
        return 0;
    }
    if (!empty) {
        working_set[0] = least;
        working_set[1] = most;
    }
    return 1;
}
int WIN(SetProcessWorkingSetSize, 12) SetProcessWorkingSetSize(uintptr_t process, uintptr_t least, uintptr_t most) {
    return SetProcessWorkingSetSizeEx(process, least, most, 0);
}
int WIN(GetProcessWorkingSetSizeEx, 16)
    GetProcessWorkingSetSizeEx(uintptr_t process, uintptr_t *least, uintptr_t *most, u32 *flags) {
    if (!own_process(process)) return 0;
    if (!least || !most) {
        SetLastError(87);
        return 0;
    }
    *least = working_set[0];
    *most = working_set[1];
    if (flags) *flags = 2 | 8; // both limits are soft
    return 1;
}
int WIN(GetProcessWorkingSetSize, 12) GetProcessWorkingSetSize(uintptr_t process, uintptr_t *least, uintptr_t *most) {
    return GetProcessWorkingSetSizeEx(process, least, most, NULL);
}

typedef struct {
    u32 length, load;
    uint64_t total, available, commit_limit, commit_free, space, unallocated, extended;
} MemoryStatus;
_Static_assert(sizeof(MemoryStatus) == 64, "MEMORYSTATUSEX");

int WIN(GlobalMemoryStatusEx, 4) GlobalMemoryStatusEx(MemoryStatus *out) {
    if (!out || out->length != sizeof *out) {
        SetLastError(87);
        return 0;
    }
    Stats s = {0};
    if (!WxeMemoryStats(&s, sizeof s) || !s.managed) {
        SetLastError(5);
        return 0;
    }
    // Same bounds as GetSystemInfo. Page accounting is an estimate for
    // virtual space, since it excludes reservations without physical pages.
    uint64_t space = (sizeof(void *) == 4 ? 0x80000000ULL : 0x800000000000ULL) - 0x20000;
    uint64_t used = s.used << 10;
    uint64_t available = s.free << 10, total = s.managed << 10;
    *out = (MemoryStatus){sizeof *out, (u32)s.load, total, available, total, available,
                          space, used < space ? space - used : 0, 0};
    return 1;
}

typedef struct {
    u32 length, load;
    uintptr_t total, available, commit_limit, commit_free, space, unallocated;
} LegacyMemoryStatus;
_Static_assert(sizeof(LegacyMemoryStatus) == 8 + 6 * sizeof(void *), "MEMORYSTATUS");

#ifdef _M_IX86
u32 __stdcall GetModuleHandleA(const char *);
#endif

void WIN(GlobalMemoryStatus, 4) GlobalMemoryStatus(LegacyMemoryStatus *out) {
    if (!out) { SetLastError(87); return; }
    MemoryStatus s = {.length = sizeof s};
    *out = (LegacyMemoryStatus){.length = sizeof *out};
    if (!GlobalMemoryStatusEx(&s)) return;
#ifdef _M_IX86
    // Older x86 clients treat the physical totals as signed values unless
    // the executable opted into IMAGE_FILE_LARGE_ADDRESS_AWARE.
    u32 image = GetModuleHandleA(NULL);
    u32 pe = DWORD(image + 0x3c);
    u32 limit = INT32_MAX;
    if (pe <= 4096 - 24 && DWORD(image + pe) == 0x4550 &&
        (*(u16 *)PTR(image + pe + 22) & 0x20)) limit = UINT32_MAX;
    if (s.total > limit) s.total = limit;
    if (s.available > limit) s.available = limit;
    if (s.commit_limit > UINT32_MAX) s.commit_limit = UINT32_MAX;
    if (s.commit_free > UINT32_MAX) s.commit_free = UINT32_MAX;
#endif
    *out = (LegacyMemoryStatus){sizeof *out, s.load, s.total, s.available,
                                s.commit_limit, s.commit_free, s.space, s.unallocated};
}

int WIN(GetPhysicallyInstalledSystemMemory, 4) GetPhysicallyInstalledSystemMemory(uint64_t *kib) {
    if (!kib) {
        SetLastError(87);
        return 0;
    }
    Stats memory = {0};
    if (!WxeMemoryStats(&memory, sizeof memory) || !memory.installed || memory.installed < memory.managed) {
        SetLastError(13); // missing or inconsistent firmware data
        return 0;
    }
    *kib = memory.installed;
    return 1;
}

// Firmware tables: 'RSMB' is the SMBIOS data of the machine. ACPI tables and
// firmware ROM ranges are not exposed.
u32 WIN(GetSystemFirmwareTable, 16) GetSystemFirmwareTable(u32 provider, u32 id, void *out, u32 size) {
    (void)id;
    u32 length = provider == 0x52534d42 ? WxeSmbios(out, out ? size : 0) : 0;
    if (!length) {
        SetLastError(1); // ERROR_INVALID_FUNCTION: no such provider or table
        return 0;
    }
    if (length == UINT32_MAX) {
        SetLastError(998);
        return 0;
    }
    if (!out || size < length) SetLastError(122);
    return length;
}
u32 WIN(EnumSystemFirmwareTables, 12) EnumSystemFirmwareTables(u32 provider, void *out, u32 size) {
    if (provider != 0x52534d42 || !WxeSmbios(NULL, 0)) {
        SetLastError(1);
        return 0;
    }
    if (!out || size < 4) {
        SetLastError(122);
        return 4;
    }
    *(u32 *)out = 0; // the single SMBIOS table
    return 4;
}

int WIN(GetSystemPowerStatus, 4) GetSystemPowerStatus(u32 *out) {
    if (!out) {
        SetLastError(87);
        return 0;
    }
    // No battery telemetry or battery-saver policy is available yet.
    out[0] = 0x00ffffff; // AC, battery flags and percentage unknown
    out[1] = out[2] = UINT32_MAX;
    return 1;
}

int WIN(IsProcessorFeaturePresent, 4) IsProcessorFeaturePresent(u32 id) {
    u32 a, b, c, d;
    __asm__ volatile("cpuid" : "=a"(a), "=b"(b), "=c"(c), "=d"(d) : "a"(1));
    switch (id) {
    case 2:
        return (d >> 8) & 1; // CMPXCHG8B
    case 3:
        return (d >> 23) & 1; // MMX
    case 6:
        return (d >> 25) & 1; // SSE
    case 8:
        return (d >> 4) & 1; // TSC
    case 9:
        return 1; // PAE is required by long mode
    case 10:
        return (d >> 26) & 1; // SSE2
    case 13:
        return c & 1; // SSE3
    case 17:
        return (c >> 27) & 1; // OSXSAVE
    case 28:
        return (c >> 30) & 1; // RDRAND
    case 36:
        return (c >> 9) & 1; // SSSE3
    case 37:
        return (c >> 19) & 1; // SSE4.1
    case 38:
        return (c >> 20) & 1; // SSE4.2
    default:
        return 0;
    }
}

int __stdcall GetProcessAffinityMask(uintptr_t, uintptr_t *, uintptr_t *);

#ifdef _M_IX86
static uintptr_t WxeCpuAffinity(u32 op, uintptr_t mask, uintptr_t thread) {
    return wxe_call(0x2ef, op, mask, thread, 0);
}
#else
DISPATCH_IMPORT uintptr_t WxeCpuAffinity(u32, uintptr_t, uintptr_t);
#endif
static uintptr_t check_affinity(uintptr_t handle, uintptr_t current, uintptr_t mask) {
    // A real thread handle needs kernel-side object and access checks.
    if (current == UINTPTR_MAX - 1 && handle != current)
        return WxeCpuAffinity(3, mask, handle);
    if (handle != current) {
        SetLastError(6);
        return 0;
    }
    uintptr_t previous = mask ? WxeCpuAffinity(current == UINTPTR_MAX ? 1 : 2, mask, 0) : 0;
    if (!previous) SetLastError(87);
    return previous;
}

uintptr_t WIN(SetThreadAffinityMask, 8) SetThreadAffinityMask(uintptr_t thread, uintptr_t mask) {
    return check_affinity(thread, UINTPTR_MAX - 1, mask);
}

int WIN(SetProcessAffinityMask, 8) SetProcessAffinityMask(uintptr_t process, uintptr_t mask) {
    return check_affinity(process, UINTPTR_MAX, mask) != 0;
}
