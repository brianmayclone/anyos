// SPDX-License-Identifier: MIT
// Compare an exhausted search with an invalid handle in four CRT APIs.
// Default mode uses C:\enum\item.dat. SEARCH_TIMES uses a.dat and b.dat.
#include <stdint.h>
typedef intptr_t Handle;
typedef unsigned short W;
#define I __declspec(dllimport)
#define CHECK(x) do { if (!(x)) ExitProcess(256 + __LINE__); } while (0)
I void __stdcall ExitProcess(unsigned);
I void __stdcall SetLastError(unsigned);
I unsigned __stdcall GetLastError(void);
I int *_errno(void);
I int _findclose(Handle);
I Handle _wfindfirst64(const W *, void *);
I Handle _findfirst64(const char *, void *);
I Handle _wfindfirst64i32(const W *, void *);
I Handle _findfirst64i32(const char *, void *);
I int _wfindnext64(Handle, void *);
I int _findnext64(Handle, void *);
I int _wfindnext64i32(Handle, void *);
I int _findnext64i32(Handle, void *);

static unsigned long long record[96];
typedef int (*Next)(Handle, void *);

#ifdef SEARCH_TIMES
#include "windows_ucrt_search_times.h"
#else
// Each set bit identifies ENOENT on an invalid handle instead of EINVAL.
static unsigned invalid(Next next, Handle h, int *e) {
    *e = 71;
    SetLastError(701);
    CHECK(next(h, record) == -1);
    int err = *e;
    CHECK(GetLastError() == 6);
    CHECK(err == 22 || err == 2);
    return err == 2;
}

static unsigned probe(Handle h, Next next) {
    CHECK(h != -1);
    int *e = _errno();
    CHECK(e);
    *e = 71;
    SetLastError(701);
    CHECK(next(h, record) == -1 && *e == 2 && GetLastError() == 18);
    CHECK(!_findclose(h));
    unsigned closed = invalid(next, h, e);
    return closed | (invalid(next, -2, e) << 1);
}

void mainCRTStartup(void) {
    const char *path = "C:\\enum\\item.dat";
    const W *wide = L"C:\\enum\\item.dat";
    unsigned mask = probe(_wfindfirst64(wide, record), _wfindnext64);
    mask |= probe(_findfirst64(path, record), _findnext64) << 2;
    mask |= probe(_wfindfirst64i32(wide, record), _wfindnext64i32) << 4;
    mask |= probe(_findfirst64i32(path, record), _findnext64i32) << 6;
    ExitProcess(mask);
}
#endif
