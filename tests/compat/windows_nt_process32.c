// SPDX-License-Identifier: MIT
// ntdll services of a PE32 program for its own memory and state. The exit code
// names the first failed check.
typedef unsigned U;
typedef unsigned short W;
#define API __declspec(dllimport)
API U __stdcall NtAllocateVirtualMemory(U, void **, U, U *, U, U);
API U __stdcall NtProtectVirtualMemory(U, void **, U *, U, U *);
API U __stdcall NtFreeVirtualMemory(U, void **, U *, U);
API U __stdcall NtQueryVirtualMemory(U, const void *, U, void *, U, U *);
API U __stdcall ZwReadVirtualMemory(U, const void *, void *, U, U *);
API U __stdcall NtWriteVirtualMemory(U, void *, const void *, U, U *);
API U __stdcall NtQueryInformationProcess(U, U, void *, U, U *);
API U __stdcall NtSetInformationThread(U, U, const void *, U);
API U __stdcall NtCreateSection(U *, U, const void *, const long long *, U, U, U);
API U __stdcall NtMapViewOfSection(U, U, void **, U, U, long long *, U *, U, U, U);
API U __stdcall NtUnmapViewOfSection(U, void *);
API U __stdcall NtQuerySection(U, U, void *, U, U *);
API U __stdcall K32GetMappedFileNameA(U, void *, char *, U);
API U __stdcall NtDelayExecution(int, const long long *);
API U __stdcall GetCurrentProcessId(void);
API U __stdcall OpenProcess(U, int, U);
API U __stdcall GetModuleHandleA(const char *);
API U __stdcall VirtualQueryEx(U, const void *, U *, U);
API int __stdcall K32GetModuleInformation(U, U, U *, U);
API U __stdcall GetTickCount(void);
API int __stdcall CheckRemoteDebuggerPresent(U, int *);
API __declspec(noreturn) void __stdcall ExitProcess(U);
#define CHECK(n, x) do { if (!(x)) ExitProcess(n); } while (0)
enum { SELF = 0xffffffffu, READ_WRITE = 4, READ_ONLY = 2 };

void mainCRTStartup(void) {
    void *at = 0;
    U size = 5000, old = 0, info[7], used = 0, state[6];
    CHECK(1, !NtAllocateVirtualMemory(SELF, &at, 0, &size, 0x3000, READ_WRITE) && at && size == 8192);
    char text[4] = "abc", back[4] = "";
    CHECK(2, !NtWriteVirtualMemory(SELF, at, text, 4, &used) && used == 4);
    CHECK(3, !ZwReadVirtualMemory(SELF, at, back, 4, &used) && used == 4 && back[2] == 'c');
    void *part = (char *)at + 4100;
    U length = 10;
    CHECK(4, !NtProtectVirtualMemory(SELF, &part, &length, READ_ONLY, &old) && old == READ_WRITE);
    CHECK(5, part == (char *)at + 4096 && length == 4096);
    CHECK(6, !NtQueryVirtualMemory(SELF, part, 0, info, sizeof info, &used) && used == 28 && info[5] == READ_ONLY);
    U own = OpenProcess(0x1fffff, 0, GetCurrentProcessId());
    CHECK(7, own && VirtualQueryEx(own, at, info, sizeof info) == 28);
    CHECK(20, info[5] == READ_WRITE);
    CHECK(21, info[3] == 4096);
    CHECK(8, NtQueryVirtualMemory(SELF, at, 0, info, 27, 0) == 0xc0000004);
    void *whole = at;
    length = 0;
    CHECK(9, !NtFreeVirtualMemory(SELF, &whole, &length, 0x8000));
    CHECK(10, ZwReadVirtualMemory(SELF, at, back, 4, 0));
    CHECK(11, !NtQueryInformationProcess(SELF, 0, state, sizeof state, &used) && used == 24);
    CHECK(12, state[0] == 259 && state[4] == GetCurrentProcessId() && *(U *)(state[1] + 8) == GetModuleHandleA(0));
    CHECK(13, NtQueryInformationProcess(SELF, 0, state, 20, 0) == 0xc0000004);
    int seen = 1;
    CHECK(14, CheckRemoteDebuggerPresent(SELF, &seen) && !seen);
    CHECK(15, NtSetInformationThread((U)-2, 17, 0, 0) == 0 && NtSetInformationThread((U)-2, 17, &seen, 4) == 0xc0000004);
    CHECK(16, NtSetInformationThread(0x1234, 17, 0, 0) == 0xc0000008);
    CHECK(17, K32GetModuleInformation(SELF, 0, info, 12) && info[0] == GetModuleHandleA(0) && info[1] >= 0x2000);
    CHECK(18, info[2] == (U)mainCRTStartup);
    const long long wait = -300000; // 30 ms
    U start = GetTickCount();
    CHECK(19, !NtDelayExecution(0, &wait) && GetTickCount() - start >= 20);

    U section = 0;
    const long long room = 65536;
    CHECK(22, !NtCreateSection(&section, 0xf001f, 0, &room, READ_WRITE, 0x8000000, 0) && section);
    void *one = 0, *two = 0;
    length = 0;
    struct { U base, attributes; long long size; } basic = {1, 1, 1};
    U told = 0;
    CHECK(29, !NtQuerySection(section, 0, &basic, sizeof basic, &told) && told == 16 && sizeof basic == 16);
    CHECK(30, !basic.base && basic.attributes == 0x8000000 && basic.size == room);
    CHECK(31, NtQuerySection(section, 0, &basic, 15, 0) == 0xc0000004 && NtQuerySection(0x1234, 0, &basic, 16, 0) == 0xc0000008);
    CHECK(23, !NtMapViewOfSection(section, SELF, &one, 0, 0, 0, &length, 2, 0, READ_WRITE) && one && length >= 65536);
    length = 4096;
    CHECK(24, !NtMapViewOfSection(section, SELF, &two, 0, 0, 0, &length, 2, 0, READ_ONLY) && two != one);
    *(volatile U *)one = 77;
    CHECK(25, *(volatile U *)two == 77);
    CHECK(26, !NtUnmapViewOfSection(SELF, one) && !NtUnmapViewOfSection(SELF, two));
    CHECK(27, NtUnmapViewOfSection(SELF, one) == 0xc0000019);
    char path[300];
    U n = K32GetMappedFileNameA(SELF, (void *)GetModuleHandleA(0), path, sizeof path);
    CHECK(28, n > 8 && path[0] == '\\' && path[n - 4] == '.' && !path[n]);
    ExitProcess(0);
}
