// SPDX-License-Identifier: MIT
// Win64 WXE uses UTC for both conversions and one calendar per thread.
#include <stdint.h>
typedef void *Handle;
typedef struct { int field[9]; } Calendar;
#define API __declspec(dllimport)
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
API void ExitProcess(unsigned);
API Handle CreateEventW(void *, int, int, const unsigned short *);
API int SetEvent(Handle);
API Handle CreateThread(void *, uintptr_t, unsigned (*)(void *), void *, unsigned, unsigned *);
API unsigned WaitForSingleObject(Handle, unsigned);
API int GetExitCodeThread(Handle, unsigned *);
API int CloseHandle(Handle);
API Calendar *_gmtime64(const int64_t *);
API Calendar *_localtime64(const int64_t *);

static const int64_t epoch = 0, leap = 951827696, last = 32535215999LL;
static const Calendar first = {{0, 0, 0, 1, 0, 70, 4, 0, 0}};
static const Calendar february = {{56, 34, 12, 29, 1, 100, 2, 59, 0}};
static const Calendar limit = {{59, 59, 23, 31, 11, 1100, 3, 364, 0}};
static Handle ready, resume;

static void verify(const Calendar *actual, const Calendar *expected) {
    CHECK(actual);
    for (unsigned i = 0; i < 9; ++i)
        CHECK(actual->field[i] == expected->field[i]);
}

static unsigned worker(void *parent) {
    Calendar *own = _gmtime64(&leap);
    CHECK(own != parent);
    verify(own, &february);
    CHECK(SetEvent(ready));
    CHECK(WaitForSingleObject(resume, 10000) == 0);
    verify(own, &february);
    CHECK(_localtime64(&epoch) == own);
    verify(own, &first);
    return 37;
}

void mainCRTStartup(void) {
    ready = CreateEventW(0, 0, 0, 0);
    resume = CreateEventW(0, 0, 0, 0);
    CHECK(ready && resume);
    Calendar *own = _localtime64(&epoch);
    verify(own, &first);
    Handle thread = CreateThread(0, 0, worker, own, 0, 0);
    CHECK(thread && WaitForSingleObject(ready, 10000) == 0);
    verify(own, &first);
    CHECK(_gmtime64(&last) == own);
    verify(own, &limit);
    CHECK(SetEvent(resume));
    CHECK(WaitForSingleObject(thread, 10000) == 0);
    unsigned status;
    CHECK(GetExitCodeThread(thread, &status) && status == 37);
    verify(own, &limit);
    CHECK(CloseHandle(thread) && CloseHandle(ready) && CloseHandle(resume));
    ExitProcess(0);
}
