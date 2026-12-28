// SPDX-License-Identifier: MIT
// Win64 CRT and Win32 directory searches in two threads. The caller provides
// C:\enum\dN with exactly N *.dat files for N = 0, 1, 2, 80 and 900.
#include <stdint.h>
typedef uintptr_t Handle;
typedef unsigned short W;
#define API __declspec(dllimport)
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
API void ExitProcess(unsigned);
API Handle CreateThread(void *, uintptr_t, unsigned (*)(void *), void *, unsigned, unsigned *);
API unsigned WaitForSingleObject(Handle, unsigned);
API int CloseHandle(Handle);
API void SetLastError(unsigned);
API unsigned GetLastError(void);
API Handle FindFirstFileW(const W *, void *);
API int FindNextFileW(Handle, void *);
API int FindClose(Handle);
API int *_errno(void);
API int *_o__errno(void);
API int *__p__commode(void);
API int *_o___p__commode(void);
API int _configure_narrow_argv(int);
API int _configure_wide_argv(int);
API int _get_stream_buffer_pointers(void *, void *, void *, void *);
API void _lock(int);
API void _unlock(int);
API Handle _wfindfirst64(const W *, void *);
API int _wfindnext64(Handle, void *);
API int _findclose(Handle);

static int *main_error;
static int *errors[2];
static int *commode;
static unsigned ready;
static unsigned completed[2];
static const struct { const W *pattern; unsigned count; } cases[] = {
    {L"C:\\enum\\d0\\*.dat", 0}, {L"C:\\enum\\d1\\*.dat", 1},
    {L"C:\\enum\\d2\\*.dat", 2}, {L"C:\\enum\\d80\\*.dat", 80},
    {L"C:\\enum\\d900\\*.dat", 900},
};

static void search(const W *path, unsigned count, int seed, unsigned last) {
    uint64_t data[80];
    int *e = _errno();
    *e = seed;
    SetLastError(last);
    Handle h = _wfindfirst64(path, data);
    if (!count) {
        CHECK(h == (Handle)-1 && *e == 2 && GetLastError() == 2);
    } else {
        CHECK(h != (Handle)-1 && *e == seed);
        for (unsigned i = 1; i < count; ++i)
            CHECK(!_wfindnext64(h, data) && *e == seed);
        SetLastError(last);
        CHECK(_wfindnext64(h, data) == -1 && *e == 2 && GetLastError() == 18);
        *e = seed;
        CHECK(!_findclose(h) && *e == seed && GetLastError() == 18);
    }
    *e = seed;
    h = FindFirstFileW(path, data);
    if (!count) {
        CHECK(h == (Handle)-1 && GetLastError() == 2);
    } else {
        CHECK(h != (Handle)-1);
        for (unsigned i = 1; i < count; ++i) CHECK(FindNextFileW(h, data));
        CHECK(!FindNextFileW(h, data) && GetLastError() == 18);
        CHECK(FindClose(h));
    }
    CHECK(*e == seed);
}

static unsigned run(void *arg) {
    unsigned id = (unsigned)(uintptr_t)arg;
    int *e = errors[id] = _errno();
    CHECK(e && *e == 0);
    CHECK(e != main_error && _o__errno() == e);
    CHECK(__p__commode() == commode && _o___p__commode() == commode);
    int seed = 71 + id;
    unsigned last = 701 + id;
    *e = seed;
    SetLastError(last);
    __atomic_add_fetch(&ready, 1, __ATOMIC_ACQ_REL);
    while (__atomic_load_n(&ready, __ATOMIC_ACQUIRE) != 2) __builtin_ia32_pause();
    CHECK(e != errors[1 - id] && *e == seed && GetLastError() == last);
    for (unsigned j = 0; j < sizeof cases / sizeof *cases; ++j)
        search(cases[j].pattern, cases[j].count, seed, last);
    uint64_t data[80];
    CHECK(_wfindfirst64(L"C:\\enum\\missing\\*.dat", data) == (Handle)-1);
    CHECK(GetLastError() == 3 && *e == 2);
    CHECK(_wfindnext64((Handle)-2, data) == -1 && GetLastError() == 6 && *e == 22);
    *e = seed;
    CHECK(_findclose((Handle)-2) == -1 && GetLastError() == 6 && *e == 22);
    *e = seed;
    CHECK(_get_stream_buffer_pointers(0, 0, 0, 0) == 22 && *e == 22);
    CHECK(_configure_narrow_argv(2) == 40 && *e == 40);
    CHECK(_configure_wide_argv(3) == 22 && *e == 22);
    *e = seed;
    _lock(-1);
    CHECK(*e == 22);
    *e = seed;
    _unlock(-1);
    CHECK(*e == 22);
    __atomic_store_n(&completed[id], 1, __ATOMIC_RELEASE);
    return 0;
}

void mainCRTStartup(void) {
    main_error = _errno();
    commode = __p__commode();
    CHECK(main_error && commode && main_error != commode);
    *main_error = 79;
    Handle threads[2];
    for (uintptr_t i = 0; i < 2; ++i) {
        threads[i] = CreateThread(0, 0, run, (void *)i, 0, 0);
        CHECK(threads[i]);
    }
    for (unsigned i = 0; i < 2; ++i) {
        CHECK(!WaitForSingleObject(threads[i], 60000));
        CHECK(__atomic_load_n(&completed[i], __ATOMIC_ACQUIRE));
        CHECK(CloseHandle(threads[i]));
    }
    CHECK(*main_error == 79 && _o__errno() == main_error);
    ExitProcess(0);
}
