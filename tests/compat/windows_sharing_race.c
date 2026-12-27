// SPDX-License-Identifier: MIT
// One thread creates, closes and deletes a file while another one keeps
// looking for it. Whoever looks can only get the file while it exists, and
// then the deletion fails. So the next creation meets no open handle and
// must never end with ERROR_SHARING_VIOLATION.
// Exit code: 0, 1 for a refused creation, 2 for another error, 3 if the
// searching thread never met a missing file, 4 if a real conflict passed.
typedef unsigned short u16;
typedef unsigned int u32;
typedef __UINTPTR_TYPE__ uptr;
#define API __declspec(dllimport)
#define STD __stdcall
API void STD ExitProcess(u32);
API uptr STD CreateFileW(const u16 *, u32, u32, void *, u32, u32, uptr);
API int STD CloseHandle(uptr);
API int STD DeleteFileW(const u16 *);
API u32 STD GetLastError(void);
API u32 STD GetTickCount(void);
API uptr STD CreateThread(void *, uptr, u32(STD *)(void *), void *, u32, u32 *);
API u32 STD WaitForSingleObject(uptr, u32);

#define NONE (~(uptr)0)
enum { READ = 0x80000000u, WRITE = 0x40000000, SHARE_READ = 1, NEW = 1, EXISTING = 3, ROUNDS = 4000, LIMIT = 15000 };
static const u16 name[] = L"C:\\Windows\\Temp\\sharing-race.tmp";
static volatile int done;
static u32 missing;

static u32 STD look(void *unused) {
    (void)unused;
    while (!done) {
        uptr file = CreateFileW(name, READ, SHARE_READ, 0, EXISTING, 0, 0);
        if (file != NONE)
            CloseHandle(file);
        else if (GetLastError() == 2)
            ++missing;
    }
    return 0;
}

void start(void) {
    u32 result = 0, begin = GetTickCount();
    DeleteFileW(name);
    uptr thread = CreateThread(0, 0, look, 0, 0, 0);
    for (u32 i = 0; i < ROUNDS && !result && GetTickCount() - begin < LIMIT; ++i) {
        uptr file = CreateFileW(name, WRITE, 0, 0, NEW, 0, 0);
        if (file == NONE) {
            result = GetLastError() == 32 ? 1 : 2;
            break;
        }
        CloseHandle(file);
        while (!DeleteFileW(name))
            if (GetLastError() != 32) {
                result = 2;
                break;
            }
    }
    done = 1;
    WaitForSingleObject(thread, 10000);
    if (!result && !missing) result = 3;
    if (!result) { // A handle that is really open still refuses, and at once
        uptr file = CreateFileW(name, WRITE, 0, 0, NEW, 0, 0);
        begin = GetTickCount();
        if (CreateFileW(name, READ, SHARE_READ, 0, EXISTING, 0, 0) != NONE || GetLastError() != 32 ||
            GetTickCount() - begin > 1000)
            result = 4;
        CloseHandle(file);
        DeleteFileW(name);
    }
    ExitProcess(result);
}
