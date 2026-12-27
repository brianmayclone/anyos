// SPDX-License-Identifier: MIT
// Processor groups, NUMA, jobs and locale versions that language runtimes ask
// for while they start. Shared by PE32 and PE32+.
#include "dispatcher.h"
#ifdef _M_IX86
#include "../processor_caches.h"
#endif
#ifdef _M_IX86
#define API __stdcall
#else
#define API
typedef uint8_t u8;
DISPATCH_IMPORT void *VirtualAlloc(void *, size_t, u32, u32);
DISPATCH_IMPORT int VirtualProtect(void *, size_t, u32, u32 *);
DISPATCH_IMPORT void AcquireSRWLockExclusive(void *);
DISPATCH_IMPORT void ReleaseSRWLockExclusive(void *);
u32 GetActiveProcessorCount(u16);
#endif
void *API VirtualAllocEx(uintptr_t, void *, size_t, u32, u32);
uintptr_t API SetThreadAffinityMask(uintptr_t, uintptr_t);
u32 API GetThreadId(uintptr_t);
u32 API GetCurrentProcessorNumber(void);
int API GetProcessAffinityMask(uintptr_t, uintptr_t *, uintptr_t *);
int API GetLocaleInfoEx(const u16 *, u32, u16 *, int);
int API GetCalendarInfoEx(const u16 *, u32, const u16 *, u32, u16 *, int, u32 *);
u32 API LocaleNameToLCID(const u16 *, u32);

static int fail(u32 error) {
    SetLastError(error);
    return 0;
}

#ifdef _M_IX86
void *__stdcall VirtualAlloc(void *, u32, u32, u32);
int __stdcall VirtualProtect(void *, u32, u32, u32 *);
void __stdcall AcquireSRWLockExclusive(void *);
void __stdcall ReleaseSRWLockExclusive(void *);
u32 WIN(GetActiveProcessorCount, 4) GetActiveProcessorCount(u16 group) {
    uintptr_t allowed, active;
    if (group && group != 0xffff) return fail(87);
    return GetProcessAffinityMask(UINTPTR_MAX, &allowed, &active) ? (u32)__builtin_popcount(active) : 0;
}
#endif

#ifdef _M_IX86
// SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX, see process.c for PE32+. Every
// processor is a core of its own, in one package, node and group.
typedef struct {
    u32 relationship, size;
    uint8_t attributes[22];
    u16 groups;
    u32 mask;
    u16 group, reserved[3];
} ProcessorEx;
typedef struct {
    u32 relationship, size;
    u16 maximum, active;
    uint8_t reserved[20], maximum_cpus, active_cpus, padding[38];
    u32 mask;
} GroupEx;
typedef struct {
    u32 relationship, size;
    CacheDescriptor is;
    uint8_t reserved[18];
    u16 groups;
    u32 mask;
    u16 group, more[3];
} CacheEx;
_Static_assert(sizeof(CacheEx) == 52 && offsetof(CacheEx, groups) == 38 && offsetof(CacheEx, mask) == 40, "cache ABI");
_Static_assert(sizeof(ProcessorEx) == 44 && offsetof(ProcessorEx, mask) == 32, "processor ABI");
_Static_assert(sizeof(GroupEx) == 76 && offsetof(GroupEx, mask) == 72, "group ABI");
int WIN(GetLogicalProcessorInformationEx, 12) GetLogicalProcessorInformationEx(u32 relation, void *buffer, u32 *length) {
    enum { CORE = 0, NUMA = 1, CACHE = 2, PACKAGE = 3, GROUP = 4, ALL = 0xffff };
    uintptr_t allowed, active;
    if (!length || (relation > GROUP && relation != ALL)) return fail(87);
    ProcessorCache caches[CACHE_LIMIT];
    const unsigned kinds = relation == CACHE || relation == ALL ? processor_caches(caches) : 0;
    if (relation == CACHE && !kinds) return fail(50); // the processor does not tell
    if (!GetProcessAffinityMask(UINTPTR_MAX, &allowed, &active)) return 0;
    const u32 count = (u32)__builtin_popcount(active), room = *length;
    const u32 rows = relation == ALL ? count + 2 : relation == CORE ? count : relation != GROUP && relation != CACHE;
    *length = rows * sizeof(ProcessorEx) + cache_rows(caches, kinds, count) * sizeof(CacheEx) + (relation == ALL || relation == GROUP ? sizeof(GroupEx) : 0);
    if (room < *length) return fail(122);
    if (!buffer) return fail(87);
    ProcessorEx *out = buffer;
    if (relation == ALL || relation == CORE)
        for (u32 bits = active; bits; bits &= bits - 1)
            *out++ = (ProcessorEx){CORE, sizeof *out, {0}, 1, bits & -bits, 0, {0}};
    if (relation == ALL || relation == NUMA) *out++ = (ProcessorEx){NUMA, sizeof *out, {0}, 1, active, 0, {0}};
    if (relation == ALL || relation == PACKAGE) *out++ = (ProcessorEx){PACKAGE, sizeof *out, {0}, 1, active, 0, {0}};
    CacheEx *cache = (CacheEx *)out;
    for (u32 i = 0; i < kinds; ++i)
        for (uintptr_t rest = active; rest;)
            *cache++ = (CacheEx){CACHE, sizeof *cache, caches[i].is, {0}, 1,
                                 next_processors(&rest, cache_width(caches + i, count)), 0, {0}};
    if (relation == ALL || relation == GROUP)
        *(GroupEx *)cache = (GroupEx){GROUP, sizeof(GroupEx), 1, 1, {0}, count, count, {0}, active};
    return 1;
}
#endif

#ifdef _M_IX86
// The graphics queue has no priority classes.
u32 WIN(D3DKMTSetProcessSchedulingPriorityClass, 8) D3DKMTSetProcessSchedulingPriorityClass(u32 process, u32 class) {
    (void)process, (void)class;
    return 0xc00000bb; // STATUS_NOT_SUPPORTED
}
#endif
// One processor group and one NUMA node cover the whole computer.
typedef struct {
    uintptr_t mask;
    u16 group, reserved[3];
} GroupAffinity;
typedef struct {
    u16 group;
    u8 number, reserved;
} ProcessorNumber;

int WIN(GetProcessGroupAffinity, 12) GetProcessGroupAffinity(uintptr_t process, u16 *count, u16 *groups) {
    if (!process || !count) return fail(87);
    u16 room = *count;
    *count = 1;
    if (!room || !groups) return fail(122);
    groups[0] = 0;
    return 1;
}
// The kernel returns the previous mask only when it takes a new one. Setting
// the process mask and back gives the current value without a lasting change.
int WIN(GetThreadGroupAffinity, 8) GetThreadGroupAffinity(uintptr_t thread, GroupAffinity *out) {
    if (!out) return fail(87);
    uintptr_t allowed, active;
    if (!GetProcessAffinityMask(UINTPTR_MAX, &allowed, &active)) return 0;
    uintptr_t mask = SetThreadAffinityMask(thread, allowed);
    if (!mask) return 0;
    if (mask != allowed) SetThreadAffinityMask(thread, mask);
    *out = (GroupAffinity){mask, 0, {0}};
    return 1;
}
int WIN(SetThreadGroupAffinity, 12) SetThreadGroupAffinity(uintptr_t thread, const GroupAffinity *next, GroupAffinity *old) {
    if (!next || next->group || !next->mask) return fail(87);
    uintptr_t mask = SetThreadAffinityMask(thread, next->mask);
    if (!mask) return 0;
    if (old) *old = (GroupAffinity){mask, 0, {0}};
    return 1;
}
void WIN(GetCurrentProcessorNumberEx, 4) GetCurrentProcessorNumberEx(ProcessorNumber *out) {
    *out = (ProcessorNumber){0, (u8)GetCurrentProcessorNumber(), 0};
}

// The ideal processor is a wish. The scheduler keeps threads near their
// caches on its own, so it is only remembered for the caller.
static struct { u32 thread; u8 number; } ideal[256];
static int ideal_processor(uintptr_t handle, const ProcessorNumber *next, ProcessorNumber *old) {
    u32 thread = GetThreadId(handle);
    if (!thread) return 0;
    if (next && (next->group || next->number >= GetActiveProcessorCount(0))) return fail(87);
    static void *lock;
    AcquireSRWLockExclusive(&lock);
    unsigned at = thread % 256;
    u8 current = ideal[at].thread == thread ? ideal[at].number : (u8)(thread % GetActiveProcessorCount(0));
    if (next) {
        ideal[at].thread = thread;
        ideal[at].number = next->number;
    }
    ReleaseSRWLockExclusive(&lock);
    if (old) *old = (ProcessorNumber){0, current, 0};
    return 1;
}
int WIN(SetThreadIdealProcessorEx, 12) SetThreadIdealProcessorEx(uintptr_t thread, const ProcessorNumber *next, ProcessorNumber *old) {
    return next ? ideal_processor(thread, next, old) : fail(87);
}
int WIN(GetThreadIdealProcessorEx, 8) GetThreadIdealProcessorEx(uintptr_t thread, ProcessorNumber *out) {
    return out ? ideal_processor(thread, 0, out) : fail(87);
}

int WIN(GetNumaHighestNodeNumber, 4) GetNumaHighestNodeNumber(u32 *node) {
    if (!node) return fail(87);
    *node = 0;
    return 1;
}
int WIN(GetNumaProcessorNodeEx, 8) GetNumaProcessorNodeEx(const ProcessorNumber *processor, u16 *node) {
    if (!processor || !node) return fail(87);
    int valid = !processor->group && processor->number < GetActiveProcessorCount(0);
    *node = valid ? 0 : 0xffff;
    return valid || fail(87);
}
int WIN(GetNumaNodeProcessorMaskEx, 8) GetNumaNodeProcessorMaskEx(u16 node, GroupAffinity *out) {
    uintptr_t allowed, active;
    if (!out || node) return fail(87);
    if (!GetProcessAffinityMask(UINTPTR_MAX, &allowed, &active)) return 0;
    *out = (GroupAffinity){active, 0, {0}};
    return 1;
}
// The node is a preference on Windows as well.
WIN(VirtualAllocExNuma, 24) void *VirtualAllocExNuma(uintptr_t process, void *address, size_t size, u32 kind, u32 protect, u32 node) {
    if (node && node != UINT32_MAX) {
        SetLastError(87);
        return 0;
    }
    return VirtualAllocEx(process, address, size, kind, protect);
}
size_t WIN(GetLargePageMinimum, 0) GetLargePageMinimum(void) { return 0; } // not supported
int WIN(VirtualUnlock, 8) VirtualUnlock(void *address, size_t size) {
    (void)address;
    return fail(size ? 158 : 87); // ERROR_NOT_LOCKED, nothing can be locked
}

// Taking write access from a page that every processor may have cached makes
// the kernel interrupt all processors that run this process and wait for them.
// The interrupt also empties their write buffers.
void WIN(FlushProcessWriteBuffers, 0) FlushProcessWriteBuffers(void) {
    static void *lock;
    static volatile u32 *page;
    AcquireSRWLockExclusive(&lock);
    if (!page) page = VirtualAlloc(0, 4096, 0x3000, 4);
    u32 old;
    if (page && VirtualProtect((void *)page, 4096, 4, &old)) {
        ++*page;
        VirtualProtect((void *)page, 4096, 2, &old);
    }
    ReleaseSRWLockExclusive(&lock);
}

// Error boxes do not exist, but a runtime sets and restores its own mode.
static u32 *thread_mode(void) {
#ifdef _M_IX86
    return (u32 *)((u8 *)teb() + 0xf28); // HardErrorMode
#else
    u8 *teb;
    __asm__ volatile("movq %%gs:0x30, %0" : "=r"(teb));
    return (u32 *)(teb + 0x16b0); // HardErrorMode
#endif
}
u32 WIN(GetThreadErrorMode, 0) GetThreadErrorMode(void) { return *thread_mode(); }
int WIN(SetThreadErrorMode, 8) SetThreadErrorMode(u32 mode, u32 *old) {
    if (mode & ~0x8003u) return fail(87);
    if (old) *old = *thread_mode();
    *thread_mode() = mode;
    return 1;
}

// Jobs are known to the process that created them, never to a member.
int WIN(IsProcessInJob, 12) IsProcessInJob(uintptr_t process, uintptr_t job, int *result) {
    if (!process || !result) return fail(87);
    if (job) return fail(50);
    *result = 0;
    return 1;
}
uintptr_t WIN(CreateMemoryResourceNotification, 4) CreateMemoryResourceNotification(u32 kind) { return (uintptr_t)fail(kind > 1 ? 87 : 50); }
typedef struct {
    u32 size, version, defined, effective;
    uint8_t custom[16];
} NlsVersion;
int WIN(GetNLSVersionEx, 12) GetNLSVersionEx(u32 function, const u16 *locale, NlsVersion *out) {
    if (function != 1 || !out || (out->size != 12 && out->size != 32)) return fail(87);
    u32 id = locale && *locale ? LocaleNameToLCID(locale, 0x08000000) : 0x7f;
    if (!id) return fail(87);
    out->version = out->defined = 1;
    if (out->size == 32) {
        out->effective = id;
        for (int i = 0; i < 16; ++i) out->custom[i] = 0;
    }
    return 1;
}
typedef int (API *TimeFormat)(const u16 *, intptr_t);
int WIN(EnumTimeFormatsEx, 16) EnumTimeFormatsEx(TimeFormat each, const u16 *locale, u32 flags, intptr_t param) {
    u16 format[80];
    if (!each) return fail(87);
    if (flags & ~0x80000002u) return fail(1004);
    if (!GetLocaleInfoEx(locale, flags & 2 ? 0x79 : 0x1003, format, 80)) return 0;
    each(format, param);
    return 1;
}
typedef int (API *CalendarInfo)(const u16 *, u32, const u16 *, intptr_t);
int WIN(EnumCalendarInfoExEx, 24) EnumCalendarInfoExEx(CalendarInfo each, const u16 *locale, u32 calendar, const u16 *reserved, u32 type,
                                intptr_t param) {
    u16 text[256];
    if (!each || reserved) return fail(87);
    if (calendar == UINT32_MAX) calendar = 1; // only the Gregorian calendar exists
    if (type & 0x20000000) return fail(1004);
    if (!GetCalendarInfoEx(locale, calendar, 0, type, text, 256, 0)) return 0;
    each(text, calendar, 0, param);
    return 1;
}

u32 WIN(SetThreadIdealProcessor, 8) SetThreadIdealProcessor(uintptr_t thread, u32 number) {
    ProcessorNumber next = {0, (u8)number, 0}, old;
    // 64 only asks for the current one.
    int done = number == 64 ? GetThreadIdealProcessorEx(thread, &old)
             : number < 64 ? SetThreadIdealProcessorEx(thread, &next, &old) : fail(87);
    return done ? old.number : UINT32_MAX;
}

#ifdef _M_IX86
// ---- Services of the kernel that PE32+ reaches through its own stubs
WIN(MapViewOfFileEx, 24) void *MapViewOfFileEx(u32 section, u32 access, u32 high, u32 low, u32 bytes, void *base) {
    return PTR(wxe_call8(0x315, section, access, high, low, bytes, U(base), 0, 0));
}
int WIN(CreateHardLinkW, 12) CreateHardLinkW(const u16 *link, const u16 *file, const void *security) {
    return (int)wxe_call(0x2d3, U(link), U(file), U(security), 0);
}
int WIN(GetVolumeInformationW, 32)
GetVolumeInformationW(const u16 *root, u16 *name, u32 room, u32 *serial, u32 *longest, u32 *flags, u16 *system,
                      u32 system_room) {
    return (int)wxe_call8(0x2d4, U(root), U(name), room, U(serial), U(longest), U(flags), U(system), system_room);
}
// No job object can be opened from here, and this process is in none.
int WIN(QueryInformationJobObject, 20)
QueryInformationJobObject(u32 job, u32 kind, void *out, u32 bytes, u32 *used) {
    (void)kind, (void)out, (void)bytes;
    if (used) *used = 0;
    return fail(job ? 6 : 5);
}
#endif

// Besides programs for its own processor, WXE runs the ones for 32-bit x86.
u32 WIN(IsWow64GuestMachineSupported, 8) IsWow64GuestMachineSupported(u16 machine, int *supported) {
    if (!supported) return 0x80070057;
    *supported = machine == 0x14c;
    return 0;
}
