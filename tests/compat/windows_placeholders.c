// SPDX-License-Identifier: MIT
// PE64. The pagefile section is anonymous and never touches a disk file.
#include <stddef.h>
#include <stdint.h>

typedef uintptr_t H;
typedef unsigned U;
#define API __declspec(dllimport)
API _Noreturn void ExitProcess(U);
API H GetModuleHandleA(const char *);
API H LoadLibraryA(const char *);
API void *GetProcAddress(H, const char *);
API U GetLastError(void);
API int VirtualProtect(void *, size_t, U, U *);
API size_t VirtualQuery(void *, void *, size_t);
API int VirtualFree(void *, size_t, U);
API void *VirtualAlloc(void *, size_t, U, U);
API H CreateFileMappingW(H, void *, U, U, U, const uint16_t *);
API int CloseHandle(H);

enum {
    UNIT = 65536, BOTH = 2 * UNIT, NOACCESS = 1, RW = 4,
    COMMIT = 0x1000, RESERVE = 0x2000, REPLACE = 0x4000,
    RELEASE = 0x8000, RESET = 0x80000, PLACEHOLDER = 0x40000, PRESERVE = 2, COALESCE = 1
};
#define SELF UINTPTR_MAX
typedef struct { uintptr_t low, high, alignment; } Bounds;
typedef struct { uint64_t type; const Bounds *bounds; } Param;
typedef void *(*Alloc)(H, void *, size_t, U, U, const Param *, U);
typedef U (*NtAlloc)(H, void **, size_t *, U, U, const Param *, U);
typedef void *(*Map)(H, H, void *, uint64_t, size_t, U, U, const Param *, U);
typedef int (*Unmap)(H, void *, U);

static Alloc alloc, from_app;
static NtAlloc nt_alloc;
static U (*nt_free)(H, void **, size_t *, U);
static Map map;
static Unmap unmap;

static int within(const Bounds *b, void *p, size_t size) {
    uintptr_t a = (uintptr_t)p;
    return a >= b->low && a <= b->high && size - 1 <= b->high - a && a % b->alignment == 0;
}

static U bounds(void) {
    Bounds b = {0x200000000ULL, 0x23fffffffULL, 0x200000};
    Param param = {1, &b}; // MemExtendedParameterAddressRequirements
    void *base = NULL;
    size_t size = UNIT;
    if (nt_alloc(SELF, &base, &size, COMMIT | RESERVE, RW, &param, 1)) return 10;
    if (size != UNIT || !within(&b, base, size)) return 11;
    *(volatile uint8_t *)base = 0x51;
    if (!VirtualFree(base, 0, RELEASE)) return 12;

    // A one-unit window cannot accommodate two units. No fallback elsewhere.
    b.high = b.low + UNIT - 1;
    if (alloc(SELF, NULL, BOTH, RESERVE | PLACEHOLDER, NOACCESS, &param, 1)) return 13;
    b.high = 0x23fffffffULL;
    b.alignment = 3 * UNIT;
    if (from_app(SELF, NULL, UNIT, RESERVE, NOACCESS, &param, 1)) return 14;
    base = NULL;
    size = UNIT;
    if (!nt_alloc(SELF, &base, &size, RESERVE, NOACCESS, &param, 1) || base || size != UNIT)
        return 15;
    if (from_app(SELF, NULL, UNIT, RESERVE | COMMIT, 0x40, NULL, 0)) return 16;
    return 0;
}

static U lifecycle(void) {
    const U create = RESERVE | PLACEHOLDER;
    const U replace = RESERVE | COMMIT | REPLACE;
    Bounds b = {0x200000000ULL, 0x23fffffffULL, 0x200000};
    Param param = {1, &b};
    if (alloc(SELF, NULL, BOTH, create, RW, NULL, 0)) return 20;
    uint8_t *left = alloc(SELF, NULL, BOTH, create, NOACCESS, &param, 1);
    if (!within(&b, left, BOTH)) return 21;
    uint8_t *right = left + UNIT;
    if (VirtualAlloc(left, UNIT, COMMIT, RW)) return 22;
    if (alloc(SELF, left, UNIT, replace, RW, NULL, 0)) return 23;
    // A read-only in/out argument must fail before the split. The valid
    // request that follows would otherwise try to split the same half twice.
    size_t *bad = VirtualAlloc(NULL, 4096, RESERVE | COMMIT, RW);
    if (!bad) return 51;
    *bad = UNIT;
    U previous;
    if (!VirtualProtect(bad, 4096, 2, &previous)) return 52;
    void *at = NULL;
    if (nt_alloc(SELF, &at, bad, create, NOACCESS, NULL, 0) != 0xc0000005 || at) return 53;
    at = left;
    if (nt_free(SELF, &at, bad, RELEASE | PRESERVE) != 0xc0000005 || at != left) return 54;
    if (!VirtualFree(bad, 0, RELEASE)) return 55;
    if (!VirtualFree(left, UNIT, RELEASE | PRESERVE)) return 24;
    if (alloc(SELF, left, BOTH, replace, RW, NULL, 0)) return 25;

    if (from_app(SELF, right, UNIT, replace, RW, NULL, 0) != right) return 26;
    volatile uint8_t *data = right;
    data[UNIT - 1] = 37;
    if (VirtualFree(left, BOTH, RELEASE | COALESCE)) return 27;
    if (alloc(SELF, right, UNIT, replace, RW, NULL, 0) || data[UNIT - 1] != 37) return 28;
    if (!VirtualFree(right, 0, RELEASE | PRESERVE)) return 29;

    H section = CreateFileMappingW(UINTPTR_MAX, NULL, RW, 0, UNIT, NULL);
    if (!section) return 30;
    if (map(section, SELF, left, 0, UNIT, REPLACE, 8, NULL, 0) || GetLastError() != 50) return 56;
    if (map(section, SELF, left, 0, UNIT / 2, REPLACE, RW, NULL, 0)) return 31;
    if (map(section, SELF, left, UNIT, UNIT, REPLACE, RW, NULL, 0)) return 32;
    if (map(section, SELF, left, 0, UNIT, REPLACE, RW, NULL, 0) != left) return 33;
    if (map(section, SELF, right, 0, UNIT, REPLACE, RW, NULL, 0) != right) return 34;
    if (!unmap(SELF, right, PRESERVE)) return 45;
    if (map(section, SELF, right, 0, UNIT, REPLACE, 2, NULL, 0) != right) return 46;
    U old = 0, info[12];
    if (!VirtualProtect(right, UNIT, 2, &old) || old != 2) return 57;
    if (!VirtualProtect(left, UNIT, RW, &old) || old != RW) return 58;
    if (VirtualProtect(left, BOTH, RW, &old)) return 59;
    if (VirtualProtect(right, UNIT, RW, &old) || GetLastError() != 5) return 47;
    if (VirtualQuery(right, info, sizeof info) != sizeof info || info[9] != 2) return 48;
    if (!unmap(SELF, right, PRESERVE)) return 49;
    if (map(section, SELF, right, 0, UNIT, REPLACE, RW, NULL, 0) != right) return 50;
    if (!CloseHandle(section)) return 35;
    volatile uint8_t *alias = left;
    if (data[UNIT - 1] != 0) return 36;
    alias[UNIT - 1] = 0xa5;
    data[0] = 0x63;
    if (alias[0] != 0x63 || data[UNIT - 1] != 0xa5) return 37;
    if (!unmap(SELF, left, PRESERVE)) return 38;
    if (unmap(SELF, left, PRESERVE) || data[UNIT - 1] != 0xa5) return 39;
    if (!unmap(SELF, right, PRESERVE)) return 40;
    if (!VirtualFree(left, BOTH, RELEASE | COALESCE)) return 41;
    if (alloc(SELF, left, BOTH, replace, RW, NULL, 0) != left) return 42;
    if (alias[0] || data[UNIT - 1]) return 43;
    if (!VirtualFree(left, 0, RELEASE)) return 44;
    return 0;
}

static U ordinary_sections(void) {
    const U large = 129 * 1024 * 1024;
    U old = 0;
    H h = CreateFileMappingW(SELF, NULL, RW, 0, large, NULL);
    if (!h) return 60;
    void *view = map(h, SELF, NULL, 0, large, 0, RW, NULL, 0);
    if (!view || !CloseHandle(h)) return 61;
    if (!VirtualProtect(view, large, RW, &old) || old != RW) return 62;
    if (VirtualProtect(view, large, 2, &old) || GetLastError() != 5) return 63;
    if (!unmap(SELF, view, 0)) return 64;

    h = CreateFileMappingW(SELF, NULL, RW | 0x04000000, 0, BOTH, NULL); // SEC_RESERVE
    if (!h) return 65;
    view = map(h, SELF, NULL, 0, BOTH, 0, RW, NULL, 0);
    if (!view || !CloseHandle(h)) return 66;
    if (VirtualAlloc(view, UNIT, COMMIT, RW) != view) return 67;
    if (VirtualProtect(view, BOTH, RW, &old) || GetLastError() != 5) return 68;
    if (!VirtualProtect(view, UNIT, RW, &old) || old != RW) return 69;
    return unmap(SELF, view, 0) ? 0 : 70;
}

// Pages inside a reservation: commit, reset and use them again.
static U pages(void) {
    uint8_t *base = alloc(SELF, NULL, BOTH, RESERVE, NOACCESS, NULL, 0);
    if (!base) return 80;
    uint8_t *page = base + 4096;
    if (alloc(SELF, page, 8192, COMMIT, RW, NULL, 0) != page) return 81;
    page[0] = page[8191] = 0x37;
    if (alloc(SELF, page + 4096, 4096, RESET, RW, NULL, 0) != page + 4096) return 82;
    if (page[0] != 0x37) return 83; // the page in front keeps its content
    page[8191] = 0x38;              // still committed and writable
    if (page[8191] != 0x38) return 84;
    // Chromium resets a whole area of which only a part is committed.
    if (alloc(SELF, base, BOTH, RESET, RW, NULL, 0) != base) return 85;
    if (alloc(SELF, NULL, 4096, RESET, RW, NULL, 0)) return 86;
    return VirtualFree(base, 0, RELEASE) ? 0 : 87;
}

void mainCRTStartup(void) {
    H kernel = GetModuleHandleA("kernel32.dll"), nt = LoadLibraryA("ntdll.dll");
    if (!kernel || !nt) ExitProcess(1);
    nt_free = GetProcAddress(nt, "NtFreeVirtualMemory");
    if (!nt_free) ExitProcess(2);
    alloc = GetProcAddress(kernel, "VirtualAlloc2");
    from_app = GetProcAddress(kernel, "VirtualAlloc2FromApp");
    nt_alloc = GetProcAddress(nt, "NtAllocateVirtualMemoryEx");
    map = GetProcAddress(kernel, "MapViewOfFile3");
    unmap = GetProcAddress(kernel, "UnmapViewOfFile2");
    U missing = !alloc | (!from_app << 1) | (!nt_alloc << 2) | (!map << 3) | (!unmap << 4);
    if (missing) ExitProcess(64 + missing);
    U result = bounds();
    if (!result) result = lifecycle();
    if (!result) result = pages();
    ExitProcess(result ? result : ordinary_sections());
}
