// SPDX-License-Identifier: MIT
// Win64. Provide one file C:\enum\item.dat. Never read errno concurrently
// with the other thread, including on a CRT that has only one errno slot.
#include <stdint.h>
int _fltused;
typedef uintptr_t Handle;
#define API __declspec(dllimport)
#define CHECK(x) do { if (!(x)) ExitProcess(100 + __LINE__); } while (0)
API void ExitProcess(unsigned);
API Handle CreateThread(void *, uintptr_t, unsigned (*)(void *), void *, unsigned, unsigned *);
API Handle CreateEventW(void *, int, int, const unsigned short *);
API int SetEvent(Handle);
API unsigned WaitForSingleObject(Handle, unsigned);
API int CloseHandle(Handle);
API void SetLastError(unsigned);
API unsigned GetLastError(void);
API int *_errno(void);
API double sqrt(double);
API Handle _wfindfirst64(const unsigned short *, void *);
API int _wfindnext64(Handle, void *);
API int _findclose(Handle);

static Handle request, done;
static int *worker_error;

static unsigned worker(void *arg) {
    (void)arg;
    worker_error = _errno();
    CHECK(worker_error);
    for (unsigned i = 0; i < 2; ++i) {
        CHECK(!WaitForSingleObject(request, 30000));
        volatile double result = sqrt(-1.0);
        CHECK(result != result && *worker_error == 33);
        CHECK(SetEvent(done));
    }
    return 0;
}

static void domain_error(void) {
    CHECK(SetEvent(request));
    CHECK(!WaitForSingleObject(done, 30000));
}

void mainCRTStartup(void) {
    request = CreateEventW(0, 0, 0, 0);
    done = CreateEventW(0, 0, 0, 0);
    CHECK(request && done);
    Handle thread = CreateThread(0, 0, worker, 0, 0, 0);
    CHECK(thread);
    uint64_t data[80];
    Handle search = _wfindfirst64(L"C:\\enum\\item.dat", data);
    CHECK(search != (Handle)-1);
    int *e = _errno();
    CHECK(e);
    *e = 71;
    SetLastError(701);
    domain_error();
    int shared = e == worker_error;
    int before = *e;
    CHECK(GetLastError() == 701);
    CHECK(_wfindnext64(search, data) == -1);
    int end = *e;
    unsigned last = GetLastError();
    domain_error();
    int after = *e;
    CHECK(GetLastError() == last);
    CHECK(!_findclose(search));
    CHECK(!WaitForSingleObject(thread, 30000));
    CHECK(CloseHandle(thread) && CloseHandle(request) && CloseHandle(done));
    // Distinguish the complete old signature from other failures.
    if (shared && before == 33 && end == 33 && last == 701 && after == 33)
        ExitProcess(33);
    CHECK(!shared && before == 71 && end == 2 && last == 18 && after == 2);
    ExitProcess(0);
}
