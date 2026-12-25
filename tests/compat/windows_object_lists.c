// SPDX-License-Identifier: MIT
// Access lists of named objects through a handle, and FlushFileBuffers on a pipe.
#include <stdint.h>
#define API __declspec(dllimport) __stdcall
typedef uint32_t U;
typedef uint16_t W;
typedef uint8_t B;
API void ExitProcess(U);
API U GetLastError(void);
API void Sleep(U);
API U GetTickCount(void);
API int CloseHandle(uintptr_t);
API void *LocalFree(void *);
API uintptr_t CreateSemaphoreW(const void *, int, int, const W *);
API uintptr_t OpenSemaphoreW(U, int, const W *);
API uintptr_t CreateMutexW(const void *, int, const W *);
API uintptr_t CreateEventW(const void *, int, int, const W *);
API uintptr_t CreateNamedPipeW(const W *, U, U, U, U, U, U, const void *);
API uintptr_t CreateFileW(const W *, U, U, const void *, U, U, uintptr_t);
API int ReadFile(uintptr_t, void *, U, U *, void *);
API int WriteFile(uintptr_t, const void *, U, U *, void *);
API int FlushFileBuffers(uintptr_t);
API uintptr_t CreateThread(const void *, uintptr_t, U(__stdcall *)(void *), void *, U, U *);
API U SetSecurityInfo(uintptr_t, U, U, const void *, const void *, const void *, const void *);
API U GetSecurityInfo(uintptr_t, U, U, void **, void **, void **, void **, void **);
API int SetKernelObjectSecurity(uintptr_t, U, const void *);
#define CHECK(x) do { if (!(x)) return __LINE__; } while (0)
enum { OBJECT = 6, DACL = 4, SYNCHRONIZE = 0x100000, ALL = 0x1f0003 };

static uintptr_t client;
static U __stdcall late(void *unused) {
    (void)unused;
    char b[4];
    U n;
    Sleep(150);
    return ReadFile(client, b, 4, &n, 0) ? n : 0;
}
// Everyone gets `mask`.
static void list(U *acl, U mask) {
    acl[0] = 2 | 28 << 16;
    acl[1] = 1;
    acl[2] = 20 << 16;
    acl[3] = mask;
    acl[4] = 0x101;
    acl[5] = 1u << 24;
    acl[6] = 0;
}
static U run(void) {
    static const W name[] = u"anyos-list-semaphore";
    U acl[7];
    void *found, *sd, *owner;
    uintptr_t h = CreateSemaphoreW(0, 1, 1, name), again;
    CHECK(h);
    CHECK(!GetSecurityInfo(h, OBJECT, DACL | 1, &owner, 0, &found, 0, &sd) && owner && found && ((W *)found)[2] == 1);
    LocalFree(sd);
    list(acl, SYNCHRONIZE);
    CHECK(!SetSecurityInfo(h, OBJECT, DACL, 0, 0, acl, 0));
    CHECK(!OpenSemaphoreW(ALL, 0, name) && GetLastError() == 5);
    CHECK((again = OpenSemaphoreW(SYNCHRONIZE, 0, name)));
    CHECK(SetSecurityInfo(again, OBJECT, DACL, 0, 0, acl, 0) == 5);
    CHECK(GetSecurityInfo(again, OBJECT, DACL, 0, 0, &found, 0, &sd) == 5);
    CHECK(CloseHandle(again));
    CHECK(!GetSecurityInfo(h, OBJECT, DACL, 0, 0, &found, 0, &sd));
    for (U i = 0; i < 7; ++i) CHECK(((U *)found)[i] == acl[i]);
    LocalFree(sd);
    list(acl, ALL);
    U whole[12] = {0x80040001, 0, 0, 0, 20};
    for (U i = 0; i < 7; ++i) whole[5 + i] = acl[i];
    CHECK(SetKernelObjectSecurity(h, DACL, whole));
    CHECK((again = OpenSemaphoreW(ALL, 0, name)) && CloseHandle(again));
    CHECK(SetSecurityInfo(h, OBJECT, 1, acl + 4, 0, 0, 0) == 50);
    acl[0] = 9;
    CHECK(SetSecurityInfo(h, OBJECT, DACL, 0, 0, acl, 0) == 1336);
    CHECK(CloseHandle(h));
    list(acl, 0x1f0003);
    CHECK((h = CreateEventW(0, 0, 0, u"anyos-list-event")) && !SetSecurityInfo(h, OBJECT, DACL, 0, 0, acl, 0) && CloseHandle(h));
    list(acl, 0x1f0001);
    CHECK((h = CreateMutexW(0, 0, u"anyos-list-mutex")) && !SetSecurityInfo(h, OBJECT, DACL, 0, 0, acl, 0) && CloseHandle(h));

    // Flushing waits for the reader and ends with it.
    static const W path[] = u"\\\\.\\pipe\\anyos-flush";
    U n;
    CHECK((h = CreateNamedPipeW(path, 3, 0, 1, 4096, 4096, 0, 0)) != ~(uintptr_t)0);
    CHECK((client = CreateFileW(path, 0xc0000000, 0, 0, 3, 0, 0)) != ~(uintptr_t)0);
    CHECK(FlushFileBuffers(h));
    CHECK(WriteFile(h, "data", 4, &n, 0) && n == 4);
    U start = GetTickCount();
    CHECK((again = CreateThread(0, 0, late, 0, 0, &n)));
    CHECK(FlushFileBuffers(h) && GetTickCount() - start >= 100);
    CHECK(FlushFileBuffers(client) && CloseHandle(again));
    CHECK(WriteFile(h, "data", 4, &n, 0) && CloseHandle(client));
    CHECK(!FlushFileBuffers(h) && GetLastError() == 109);
    CHECK(CloseHandle(h));
    return 0;
}
void mainCRTStartup(void) { ExitProcess(run()); }
