// SPDX-License-Identifier: MIT
// OpenProcess with MAXIMUM_ALLOWED, and the access list that PuTTY's Pageant
// makes with it. Exit code 0, or the line that failed.
#include <stdint.h>
#define API(type) __declspec(dllimport) type __stdcall
typedef uint32_t U;
typedef uintptr_t H;
typedef struct { void *many; int operation, form, type; void *name; } Trustee;
typedef struct { U rights; int mode; U inheritance; Trustee trustee; } Access; // EXPLICIT_ACCESS
API(__declspec(noreturn) void) ExitProcess(U);
API(U) GetLastError(void);
API(U) GetCurrentProcessId(void);
API(H) OpenProcess(U, int, U);
API(int) CloseHandle(H);
API(int) ReadProcessMemory(H, const void *, void *, uintptr_t, uintptr_t *);
API(int) GetExitCodeProcess(H, U *);
API(void *) LocalFree(void *);
API(int) OpenProcessToken(H, U, H *);
API(int) GetTokenInformation(H, int, void *, U, U *);
API(int) EqualSid(const void *, const void *);
API(U) SetEntriesInAclA(U, const Access *, const void *, void **);
API(int) GetAce(const void *, U, void **);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
enum { MAXIMUM_ALLOWED = 0x2000000, SYNCHRONIZE = 0x100000, STILL_ACTIVE = 259 };

void mainCRTStartup(void) {
    static uintptr_t user[32];
    static const int secret = 42;
    const U me = GetCurrentProcessId();
    int copy = 0;
    U code = 0, size;
    H token = 0;
    H process = OpenProcess(MAXIMUM_ALLOWED, 0, me);
    CHECK(process);
    CHECK(ReadProcessMemory(process, &secret, &copy, sizeof copy, 0) && copy == secret);
    CHECK(GetExitCodeProcess(process, &code) && code == STILL_ACTIVE);
    CHECK(OpenProcessToken(process, 8, &token) && GetTokenInformation(token, 1, user, sizeof user, &size));
    CHECK(CloseHandle(token) && CloseHandle(process));
    // Together with a right that is named, and without more than was asked for.
    CHECK((process = OpenProcess(MAXIMUM_ALLOWED | SYNCHRONIZE, 0, me)) && CloseHandle(process));
    CHECK((process = OpenProcess(SYNCHRONIZE, 0, me)));
    CHECK(!ReadProcessMemory(process, &secret, &copy, sizeof copy, 0) && GetLastError() == 5);
    CHECK(CloseHandle(process));
    // It opens nothing that is not there.
    CHECK(!OpenProcess(MAXIMUM_ALLOWED, 0, 0) && GetLastError() == 87);
    CHECK(!OpenProcess(MAXIMUM_ALLOWED, 0, 0x7ffffff0) && GetLastError() == 87);

    const Access all = {0x10000000, 2, 0, {0, 0, 0, 1, (void *)user[0]}}; // SET_ACCESS for a SID
    void *list = 0;
    struct { uint8_t type, flags; uint16_t size; U mask; U sid[1]; } *entry = 0;
    CHECK(!SetEntriesInAclA(1, &all, 0, &list) && list);
    CHECK(GetAce(list, 0, (void **)&entry) && !entry->type && entry->mask == 0x10000000 && EqualSid(entry->sid, (void *)user[0]));
    CHECK(!GetAce(list, 1, (void **)&entry) && !LocalFree(list));
    ExitProcess(0);
}
