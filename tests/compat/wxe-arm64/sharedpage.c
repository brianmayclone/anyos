// SPDX-License-Identifier: MIT
// Windows ARM64 KUSER_SHARED_DATA. Use only public Windows APIs and
// architectural loads so this also exercises real guest page permissions.
#include "../../../libs/libwxecore/arm64/seh.h"

#define API __declspec(dllimport)
API __declspec(noreturn) void ExitProcess(U32);
API U64 VirtualQuery(const void *, void *, U64);
API int VirtualProtect(void *, U64, U32, U32 *);
API int VirtualFree(void *, U64, U32);
API int WriteProcessMemory(void *, void *, const void *, U64, U64 *);
API U64 GetTickCount64(void);
API void GetSystemTimePreciseAsFileTime(U64 *);
API void Sleep(U32);
API int IsProcessorFeaturePresent(U32);

typedef void *H;
typedef struct {
    U32 size;
    void *reserved, *desktop, *title;
    U32 x, y, width, height, columns, rows, fill, flags;
    U16 show, reserved_size;
    void *reserved_bytes;
    H in, out, err;
} Startup;
typedef struct { H process, thread; U32 pid, tid; } Child;
_Static_assert(sizeof(Startup) == 104 && sizeof(Child) == 24, "Win64 ABI");

API int CreateProcessW(const U16 *, U16 *, H, H, int, U32, H, const U16 *, Startup *, Child *);
API int ReadProcessMemory(H, const void *, void *, U64, U64 *);
API U32 GetLastError(void);
API H GetStdHandle(U32);
API int WriteFile(H, const void *, U32, U32 *, void *);
API int TerminateProcess(H, U32);
API U32 WaitForSingleObject(H, U32);
API int CloseHandle(H);

#define SHARED ((volatile U8 *)0x7ffe0000)
enum { INTERRUPT_TIME = 8, SYSTEM_TIME = 0x14, FEATURES = 0x274 };

static void mapping(void) {
    struct {
        U64 base, allocation;
        U32 initial, partition;
        U64 size;
        U32 state, protect, type, pad;
    } region;
    if (VirtualQuery((void *)SHARED, &region, sizeof region) != sizeof region)
        ExitProcess(50);
    if (region.base != (U64)SHARED || region.allocation != region.base || region.size != 4096)
        ExitProcess(51);
    if (region.state != 0x1000 || region.protect != 2 || region.initial != 2 ||
        region.type != 0x20000) ExitProcess(52);
    // VirtualQuery rounds the address down and reports the remaining run.
    // Probe the last byte of every reserved page, including 0x7ffeffff.
    for (U32 offset = 0x1000; offset < 0x10000; offset += 0x1000) {
        if (VirtualQuery((void *)(SHARED + offset + 0xfff), &region, sizeof region) != sizeof region)
            ExitProcess(62);
        if (region.base != (U64)SHARED + offset || region.allocation != (U64)SHARED ||
            region.size != 0x10000 - offset) ExitProcess(63);
        if (region.state != 0x2000 || region.protect || region.initial != 2 ||
            region.type != 0x20000) ExitProcess(64);
    }
}

// Even if protection regresses, don't modify values consumed by other guests.
// Call a leaf from the protected region so the SEH scope covers the store.
__declspec(noinline) static void write_byte(volatile U8 *address, U8 byte) {
    *address = byte;
}
typedef struct { Record *record; Context *context; } ExceptionPointers;
static int denied(ExceptionPointers *p) {
    Record *r = p->record;
    return r->code == 0xc0000005 && r->count >= 2 &&
           r->info[0] == 1 && r->info[1] == (U64)SHARED + FEATURES;
}
__declspec(noinline) static void protection(void) {
    U32 old;
    if (VirtualProtect((void *)SHARED, 4096, 4, &old) || GetLastError() != 5) ExitProcess(53);
    if (VirtualFree((void *)SHARED, 0, 0x8000)) ExitProcess(54);
    mapping();
    U8 value = SHARED[FEATURES];
    U64 done = 0;
    if (WriteProcessMemory((void *)-1, (void *)(SHARED + FEATURES), &value, 1, &done) || done)
        ExitProcess(55);
    __try {
        write_byte(SHARED + FEATURES, value);
        ExitProcess(56);
    } __except (denied((ExceptionPointers *)_exception_info())) {
        mapping();
    }
}

// KSYSTEM_TIME is not necessarily 8-byte aligned. Match the high words
// around the low word and pair the reads with the timer's release stores.
static U64 clock_value(U32 offset) {
    volatile U32 *t = (volatile U32 *)(SHARED + offset);
    for (U32 i = 0; i < 1000; ++i) {
        U32 high = __atomic_load_n(t + 1, __ATOMIC_ACQUIRE);
        U32 low = __atomic_load_n(t, __ATOMIC_ACQUIRE);
        if (high == __atomic_load_n(t + 2, __ATOMIC_ACQUIRE))
            return ((U64)high << 32) | low;
    }
    ExitProcess(57);
}

static void clocks(void) {
    U64 begin = clock_value(INTERRUPT_TIME);
    U64 wall = clock_value(SYSTEM_TIME);
    Sleep(80);
    U64 tick_before = GetTickCount64(), before, after;
    GetSystemTimePreciseAsFileTime(&before);
    U64 run = clock_value(INTERRUPT_TIME), now = clock_value(SYSTEM_TIME);
    GetSystemTimePreciseAsFileTime(&after);
    U64 tick_after = GetTickCount64();
    if (!begin || run <= begin) ExitProcess(58);
    if (wall < 116444736000000000ULL || now <= wall) ExitProcess(59);
    // Allow a delayed timer update under emulation, and bracket API calls
    // because this process can be descheduled between any two observations.
    if (run / 10000 + 50 < tick_before || run / 10000 > tick_after + 1) ExitProcess(60);
    if (now + 500000 < before || now > after + 10000) ExitProcess(61);
}

static void hex(char *text, U32 value) {
    for (U32 i = 0; i < 8; ++i)
        text[i] = "0123456789abcdef"[(value >> (28 - 4 * i)) & 15];
}

static void remote(void) {
    // The loader maps the page before the primary thread runs. Keep the
    // child suspended until we finish reading its page.
    static Startup si = {.size = sizeof(si)};
    static U16 line[] = L"wxe-child.exe";
    static U8 page[4096];
    Child child;
    if (!CreateProcessW(L"C:\\test\\wxe-child.exe", line, 0, 0, 0, 4,
                        0, L"C:\\test", &si, &child)) ExitProcess(65);
    U64 bytes = 0;
    int ok = ReadProcessMemory(child.process, (const void *)SHARED, page, sizeof page, &bytes);
    U32 error = ok ? 0 : GetLastError();
    if (!TerminateProcess(child.process, 0) || WaitForSingleObject(child.process, 10000) ||
        !CloseHandle(child.thread) || !CloseHandle(child.process)) ExitProcess(66);

    // Diagnostic only. Neither availability nor rejection of the remote
    // read determines whether this process's page passes its own checks.
    int matches = ok && bytes == sizeof page;
    for (U32 i = 0; matches && i < 64; ++i)
        matches = page[FEATURES+i] == SHARED[FEATURES+i];
    static char msg[] = "sharedpage ReadProcessMemory ok=? bytes=0x???????? error=0x???????? features_match=?\n";
    char *slot = msg;
    while (*slot != '?') ++slot;
    *slot++ = ok ? '1' : '0';
    while (*slot != '?') ++slot;
    hex(slot, (U32)bytes);
    slot += 8;
    while (*slot != '?') ++slot;
    hex(slot, error);
    msg[sizeof(msg)-3] = matches ? '1' : '0';
    U32 written;
    if (!WriteFile(GetStdHandle((U32)-11), msg, sizeof(msg)-1, &written, 0) ||
        written != sizeof(msg)-1) ExitProcess(67);
}

void mainCRTStartup(void) {
    mapping();
    protection();
    clocks();
    for (U32 i = 0; i < 64; ++i) {
        U8 value = SHARED[FEATURES + i];
        if (value != !!IsProcessorFeaturePresent(i) ||
            (!value && (i == 12 || i == 23 || i == 24 || i == 25 || i == 29)))
            ExitProcess(100 + i);
    }
    remote();
    ExitProcess(42);
}
