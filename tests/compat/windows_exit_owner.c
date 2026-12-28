// SPDX-License-Identifier: MIT
// What the end of a program leaves behind. First a debugger ends in the usual
// way and with a crash while its program sleeps: the program ends with it and
// loses its file. Then 800 programs start one after the other, and the free
// memory comes back. Exit code 0, or the number of the failed check.
#include "windows_debug_api.h"

typedef struct { DWORD dwLength, dwMemoryLoad; unsigned long long ullTotalPhys, ullAvailPhys, rest[5]; } MEMORYSTATUSEX;
__declspec(dllimport) DWORD GetFileAttributesW(const wchar_t *);
__declspec(dllimport) BOOL GlobalMemoryStatusEx(MEMORYSTATUSEX *);
__declspec(dllimport) HANDLE CreateFileW(const wchar_t *, DWORD, DWORD, void *, DWORD, DWORD, HANDLE);
enum { NONE = -1, FOR_WRITING = 0x40000000, ALL_SHARED = 7, ALWAYS = 2, DOOMED = 0x04000000 };

void *memset(void *out, int value, size_t bytes) {
    for (volatile char *p = out; bytes--;) *p++ = (char)value;
    return out;
}

#define CHECK(n, x) do { if (!(x)) { printf("OWNER check %d failed, error %u\n", n, (unsigned)GetLastError()); ExitProcess(n); } } while (0)
static const wchar_t held[] = L"C:\\Users\\Public\\exit-owner.tmp";
static wchar_t self[260];

static HANDLE start(wchar_t mode, DWORD flags) {
    wchar_t command[] = L"x ?#";
    STARTUPINFOW startup = {.cb = sizeof startup};
    PROCESS_INFORMATION child;
    command[2] = mode;
    CHECK(1, CreateProcessW(self, command, NULL, NULL, FALSE, flags, NULL, NULL, &startup, &child));
    CloseHandle(child.hThread);
    return child.hProcess;
}

static DWORD end_of(HANDLE process) {
    DWORD code = 0;
    CHECK(2, WaitForSingleObject(process, 30000) == 0 && GetExitCodeProcess(process, &code));
    CloseHandle(process);
    return code;
}

static int exists(void) { return GetFileAttributesW(held) != (DWORD)NONE; }

// Debug a program until it has its file, then end without letting go of it.
static void owner(int crash) {
    start('s', DEBUG_ONLY_THIS_PROCESS);
    for (int i = 0; i < 3000 && !exists(); ++i) {
        DEBUG_EVENT event;
        if (WaitForDebugEvent(&event, 10)) ContinueDebugEvent(event.dwProcessId, event.dwThreadId, DBG_CONTINUE);
    }
    CHECK(3, exists());
    if (crash) *(volatile int *)16 = 1;
    ExitProcess(7);
}

static unsigned long long available(void) {
    MEMORYSTATUSEX memory = {.dwLength = sizeof memory};
    Sleep(1500); // the memory of the last program is given back a moment later
    CHECK(4, GlobalMemoryStatusEx(&memory));
    return memory.ullAvailPhys >> 10;
}

void mainCRTStartup(void) {
    wchar_t *line = GetCommandLineW();
    int n = 0;
    while (line[n]) ++n;
    CHECK(5, GetModuleFileNameW(NULL, self, 260));
    if (n > 2 && line[n - 1] == '#') {
        switch (line[n - 2]) {
        case 's':
            CHECK(6, CreateFileW(held, FOR_WRITING, ALL_SHARED, NULL, ALWAYS, DOOMED, NULL) != (HANDLE)~(ULONG_PTR)0);
            Sleep(~0u);
            break;
        case 'o': owner(0); break;
        case 'c': owner(1); break;
        }
        ExitProcess(9);
    }
    for (int crash = 0; crash < 2; ++crash) {
        CHECK(10 + crash, end_of(start(crash ? 'c' : 'o', 0)) == (crash ? 0xc0000005u : 7));
        for (int i = 0; i < 1000 && exists(); ++i) Sleep(10);
        CHECK(12 + crash, !exists());
    }
    // Caches take and return some 100 MiB meanwhile, so the best of the later
    // values counts.
    unsigned long long before = 0, after = 0;
    for (int i = 1; i <= 800; ++i) {
        CHECK(14, end_of(start('q', 0)) == 9);
        if (i % 100) continue;
        unsigned long long now = available();
        printf("OWNER %u KiB free after %d programs\n", (unsigned)now, i);
        if (i == 100) before = now;
        if (i >= 500 && now > after) after = now;
    }
    CHECK(15, after + 700 * 128 > before); // less than 128 KiB for each program
    ExitProcess(0);
}
