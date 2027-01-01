// SPDX-License-Identifier: MIT
// PE32. Provide C:\enum\a.dat (1 byte) and b.dat (513 bytes), no other *.dat.
#include <stdint.h>
typedef unsigned short W;
typedef uintptr_t Module;
#define K __declspec(dllimport) __stdcall
Module K LoadLibraryW(const W *);
uintptr_t K GetProcAddress(Module, const char *);
unsigned K GetLastError(void);
void K SetLastError(unsigned);
void K ExitProcess(unsigned);
typedef intptr_t (*First)(const void *, void *);
typedef int (*Next)(intptr_t, void *);
typedef int (*Close)(intptr_t);
typedef int *(*Errno)(void);
static const W *dlls[] = {L"ucrtbase.dll", L"msvcrt.dll", L"api-ms-win-crt-filesystem-l1-1-0.dll"};
static const char *firsts[] = {"_findfirst64", "_wfindfirst64", "_findfirst64i32", "_wfindfirst64i32"};
static const char *nexts[] = {"_findnext64", "_wfindnext64", "_findnext64i32", "_wfindnext64i32"};
static unsigned char record[568];
static unsigned route;
#define CHECK(test) do { if (!(test)) ExitProcess(route * 200 + __LINE__); } while (0)

#ifdef CHECK_TIMES
uintptr_t K CreateFileW(const W *, unsigned, unsigned, void *, unsigned, unsigned, uintptr_t);
int K SetFileTime(uintptr_t, const uint64_t *, const uint64_t *, const uint64_t *);
int K CloseHandle(uintptr_t);
uintptr_t K FindFirstFileW(const W *, void *);
int K FindClose(uintptr_t);

static const int64_t seconds[] = {946684800, 1709251198};
static const int64_t accessed[] = {2208988800LL, 2208988802LL};

static void set_times(void) {
    for (unsigned i = 0; i < 2; ++i) {
        const W *path = i ? L"C:\\enum\\b.dat" : L"C:\\enum\\a.dat";
        uint64_t ticks = (seconds[i] + 11644473600LL) * 10000000ULL;
        uint64_t access = (accessed[i] + 11644473600LL) * 10000000ULL;
        uintptr_t h = CreateFileW(path, 0x40000000, 0, 0, 3, 0, 0);
        CHECK(h != UINTPTR_MAX);
        CHECK(SetFileTime(h, 0, &access, &ticks));
        CHECK(CloseHandle(h));
        // A wildcard reads directory entries, unlike stat on an exact path.
        unsigned data[148];
        h = FindFirstFileW(i ? L"C:\\enum\\b.*" : L"C:\\enum\\a.*", data);
        CHECK(h != UINTPTR_MAX);
        // The write time stands in for creation.
        CHECK((((uint64_t)data[2] << 32) | data[1]) == ticks);
        CHECK((((uint64_t)data[4] << 32) | data[3]) == access);
        CHECK((((uint64_t)data[6] << 32) | data[5]) == ticks);
        CHECK(FindClose(h));
    }
}
#endif

static void prepare(void) {
    for (unsigned i = 0; i < sizeof record; ++i) record[i] = 0xa5;
}

static unsigned inspect(int wide, int small) {
    unsigned offset = small ? 36 : 40;
    const unsigned char *name = record + offset;
    unsigned index = name[0] - 'a';
    CHECK(index < 2);
    const char *expected = index ? "b.dat" : "a.dat";
    for (unsigned i = 0; i < 6; ++i) {
        CHECK(name[i * (wide + 1)] == expected[i]);
        if (wide) CHECK(name[2 * i + 1] == 0);
    }
#ifdef CHECK_TIMES
    int64_t times[3];
    __builtin_memcpy(times, record + 8, sizeof times);
    CHECK(times[0] == seconds[index] && times[1] == accessed[index]);
    CHECK(times[2] == seconds[index]);
#endif
    uint64_t size = 0;
    if (small) __builtin_memcpy(&size, record + 32, 4);
    else __builtin_memcpy(&size, record + 32, 8);
    CHECK(size == (index ? 513 : 1));
    CHECK(!(record[0] & (0x80 | 0x10)));
    for (unsigned i = offset + 260 * (wide + 1); i < sizeof record; ++i)
        CHECK(record[i] == 0xa5);
    return 1u << index;
}

static void probe(Module dll, unsigned variant, int *err) {
    int wide = variant & 1, small = variant >> 1;
    First first = (First)GetProcAddress(dll, firsts[variant]);
    Next next = (Next)GetProcAddress(dll, nexts[variant]);
    Close close = (Close)GetProcAddress(dll, "_findclose");
    CHECK(first && next && close);
    const void *pattern = wide ? (const void *)L"C:\\enum\\*.dat" : (const void *)"C:\\enum\\*.dat";
    const void *missing = wide ? (const void *)L"C:\\enum\\*.none" : (const void *)"C:\\enum\\*.none";
    CHECK(first(0, record) == -1 && *err == 22 && GetLastError() == 87);
    CHECK(first(pattern, 0) == -1 && *err == 22 && GetLastError() == 87);
    CHECK(first(missing, record) == -1 && *err == 2 && GetLastError() == 2);
    *err = 71;
    prepare();
    intptr_t h = first(pattern, record);
    CHECK(h != -1 && *err == 71);
    unsigned seen = inspect(wide, small);
    CHECK(next(h, 0) == -1 && *err == 22 && GetLastError() == 87);
    *err = 72;
    prepare();
    CHECK(next(h, record) == 0 && *err == 72);
    CHECK((seen | inspect(wide, small)) == 3);
    SetLastError(701);
    CHECK(next(h, record) == -1 && *err == 2 && GetLastError() == 18);
    *err = 73;
    CHECK(!close(h) && *err == 73);
    CHECK(next(h, record) == -1 && *err == 22 && GetLastError() == 6);
    CHECK(close(h) == -1 && *err == 22 && GetLastError() == 6);
    CHECK(next(-2, record) == -1 && *err == 22 && GetLastError() == 6);
}

// WXE shares 64 Win32 cursors across the three PE32 import routes.
// Exhaust them twice, checking that a single close releases just one slot.
static void capacity(Module *modules, int *err) {
    First first[3];
    Next next[3];
    Close close[3];
    intptr_t handles[64];
    unsigned seen[64];
    const W *pattern = L"C:\\enum\\*.dat";
    for (unsigned d = 0; d < 3; ++d) {
        first[d] = (First)GetProcAddress(modules[d], "_wfindfirst64");
        next[d] = (Next)GetProcAddress(modules[d], "_wfindnext64");
        close[d] = (Close)GetProcAddress(modules[d], "_findclose");
        CHECK(first[d] && next[d] && close[d]);
    }
    for (unsigned i = 0; i < 64; ++i) {
        prepare();
        handles[i] = first[i % 3](pattern, record);
        CHECK(handles[i] != -1);
        seen[i] = inspect(1, 0);
    }
    for (unsigned d = 0; d < 3; ++d) {
        *err = 71;
        SetLastError(701);
        CHECK(first[d](pattern, record) == -1 && *err == 24 && GetLastError() == 4);
    }
    CHECK(close[1](handles[31]) == 0);
    prepare();
    *err = 72;
    handles[31] = first[1](pattern, record);
    CHECK(handles[31] != -1 && *err == 72);
    seen[31] = inspect(1, 0);
    SetLastError(702);
    CHECK(first[0](pattern, record) == -1 && *err == 24 && GetLastError() == 4);
    for (unsigned i = 0; i < 64; ++i) {
        prepare();
        CHECK(next[i % 3](handles[i], record) == 0);
        CHECK((seen[i] | inspect(1, 0)) == 3);
        CHECK(close[i % 3](handles[i]) == 0);
    }
}

void mainCRTStartup(void) {
    Module modules[3];
#ifdef CHECK_TIMES
    set_times();
#endif
    for (unsigned d = 0; d < 3; ++d) {
        route = 4 * d;
        Module dll = LoadLibraryW(dlls[d]);
        CHECK(dll);
        modules[d] = dll;
        Errno get = (Errno)GetProcAddress(d == 2 ? LoadLibraryW(dlls[0]) : dll, "_errno");
        CHECK(get && get());
        for (unsigned v = 0; v < 4; ++v) {
            route = 4 * d + v;
            probe(dll, v, get());
        }
    }
    Errno get = (Errno)GetProcAddress(modules[0], "_errno");
    CHECK(get && get());
    for (route = 12; route < 14; ++route) capacity(modules, get());
    ExitProcess(0);
}
