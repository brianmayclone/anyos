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
#define CHECK(test) do { if (!(test)) ExitProcess(route * 100 + __LINE__); } while (0)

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

void mainCRTStartup(void) {
    for (unsigned d = 0; d < 3; ++d) {
        route = 4 * d;
        Module dll = LoadLibraryW(dlls[d]);
        CHECK(dll);
        Errno get = (Errno)GetProcAddress(d == 2 ? LoadLibraryW(dlls[0]) : dll, "_errno");
        CHECK(get && get());
        for (unsigned v = 0; v < 4; ++v) {
            route = 4 * d + v;
            probe(dll, v, get());
        }
    }
    ExitProcess(0);
}
