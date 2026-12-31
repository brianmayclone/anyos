// SPDX-License-Identifier: MIT
// Run on the desktop as administrator (uid 0). Sessions, the token of the
// logged on user and impersonation of the own identity. Exit 0 or the line.
typedef unsigned int u32;
typedef unsigned short u16;
typedef __UINTPTR_TYPE__ H;
#define API(type) __declspec(dllimport) type __stdcall
API(void) ExitProcess(u32);
API(u32) GetLastError(void);
API(u32) GetCurrentProcessId(void);
API(int) ProcessIdToSessionId(u32, u32 *);
API(u32) WTSGetActiveConsoleSessionId(void);
API(int) CloseHandle(H);
API(int) GetUserNameW(u16 *, u32 *);
API(int) GetComputerNameW(u16 *, u32 *);
API(int) OpenThreadToken(H, u32, int, H *);
API(int) GetTokenInformation(H, u32, void *, u32, u32 *);
API(int) DuplicateTokenEx(H, u32, const void *, u32, u32, H *);
API(int) ImpersonateLoggedOnUser(H);
API(int) SetThreadToken(const H *, H);
API(int) RevertToSelf(void);
API(H) OpenProcess(u32, int, u32);
API(int) OpenProcessToken(H, u32, H *);
API(u32) GetProcessId(H);
API(int) GetExitCodeProcess(H, u32 *);
API(u32) WaitForSingleObject(H, u32);
API(u32) GetModuleFileNameW(H, u16 *, u32);
API(const u16 *) GetCommandLineW(void);
API(int) CreateProcessW(const u16 *, u16 *, void *, void *, int, u32, void *, const u16 *, void *, void *);
API(void) Sleep(u32);
typedef struct { u32 id; const u16 *station; u32 state; } Session;
typedef struct { u32 session, pid; void *name; const unsigned char *user; } Listed;
API(int) WTSEnumerateProcessesW(H, u32, u32, Listed **, u32 *);
API(int) WTSEnumerateProcessesA(H, u32, u32, Listed **, u32 *);
API(int) WTSEnumerateSessionsW(H, u32, u32, Session **, u32 *);
API(int) WTSQuerySessionInformationW(H, u32, u32, void *, u32 *);
typedef struct { u32 id; const char *station; u32 state; } SessionA;
API(int) WTSEnumerateSessionsA(H, u32, u32, SessionA **, u32 *);
API(int) WTSQuerySessionInformationA(H, u32, u32, void *, u32 *);
API(int) WTSQueryUserToken(u32, H *);
API(void) WTSFreeMemory(void *);

#ifdef _WIN64
typedef struct { u32 size, flags; const u16 *user, *path[4]; H key; } Profile;
API(int) LoadUserProfileW(H, Profile *);
API(int) UnloadUserProfile(H, H);
API(int) CreateEnvironmentBlock(u16 **, H, int);
API(int) DestroyEnvironmentBlock(void *);
API(int) SetEnvironmentVariableW(const u16 *, const u16 *);
API(int) QueueUserWorkItem(u32 (__stdcall *)(void *), void *, u32);
static u32 __stdcall item(void *arg) {
    __atomic_store_n((u32 *)arg, 7, __ATOMIC_RELEASE);
    return 0;
}
#endif
typedef struct { unsigned char revision, zero; u16 control; void *owner, *group, *sacl, *dacl; } Descriptor;
API(int) InitializeSecurityDescriptor(Descriptor *, u32);
API(int) SetSecurityDescriptorOwner(Descriptor *, void *, int);
API(int) MakeSelfRelativeSD(Descriptor *, void *, u32 *);
API(int) MakeAbsoluteSD(void *, Descriptor *, u32 *, void *, u32 *, void *, u32 *, void *, u32 *, void *, u32 *);
API(void) MapGenericMask(u32 *, const u32 *);

#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static int same(const u16 *a, const u16 *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
static const H thread = (H)-2;

static void descriptors(void) {
    static u32 packed[64], owner[16];
    u32 sid[] = {0x201, 5u << 24, 32, 544}, size = sizeof packed, abs = 0;
    u32 d = 0, s = 0, o = 0, g = 0, mask = 0x90000001u;
    const u32 map[4] = {2, 4, 8, 16};
    Descriptor in, out;
    CHECK(InitializeSecurityDescriptor(&in, 1) && SetSecurityDescriptorOwner(&in, sid, 0));
    CHECK(!MakeAbsoluteSD(&in, 0, &abs, 0, &d, 0, &s, 0, &o, 0, &g) && GetLastError() == 1361);
    CHECK(MakeSelfRelativeSD(&in, packed, &size));
    CHECK(!MakeAbsoluteSD(packed, 0, &abs, 0, &d, 0, &s, 0, &o, 0, &g) && GetLastError() == 122);
    CHECK(abs == sizeof out && o == 16 && !d && !s && !g);
    CHECK(MakeAbsoluteSD(packed, &out, &abs, 0, &d, 0, &s, owner, &o, 0, &g));
    CHECK(out.owner == owner && !out.group && !out.dacl && !(out.control & 0x8000) && owner[3] == 544);
    MapGenericMask(&mask, map);
    CHECK(mask == 19);
}
#ifdef _WIN64
static int defined(const u16 *block, const u16 *name) {
    for (; *block; ++block) {
        u32 i = 0;
        while (name[i] && block[i] == name[i]) ++i;
        if (!name[i] && block[i] == '=') return 1;
        while (*block) ++block;
    }
    return 0;
}
static void profile(H user) {
    static u32 done;
    Profile p = {.size = sizeof p};
    u16 *block;
    CHECK(!LoadUserProfileW(user, &p) && GetLastError() == 87);
    p.user = L"user";
    CHECK(LoadUserProfileW(user, &p) && p.key && UnloadUserProfile(user, p.key));
    CHECK(SetEnvironmentVariableW(L"WXE_ONLY_HERE", L"1"));
    CHECK(CreateEnvironmentBlock(&block, user, 1));
    CHECK(defined(block, L"WXE_ONLY_HERE") && DestroyEnvironmentBlock(block));
    CHECK(CreateEnvironmentBlock(&block, user, 0));
    CHECK(!defined(block, L"WXE_ONLY_HERE") && *block && DestroyEnvironmentBlock(block));
    CHECK(!QueueUserWorkItem(0, 0, 0) && GetLastError() == 87);
    CHECK(QueueUserWorkItem(item, &done, 0x10));
    for (u32 i = 0; i < 500 && !__atomic_load_n(&done, __ATOMIC_ACQUIRE); ++i) Sleep(10);
    CHECK(done == 7);
}
#endif

// The own process is listed once, with its name, session and user.
static void processes(u32 mine) {
    for (int wide = 0; wide < 2; ++wide) {
        Listed *list = 0;
        u32 n = 0, own = 0;
        CHECK(!(wide ? WTSEnumerateProcessesW : WTSEnumerateProcessesA)(0, 1, 1, &list, &n) && GetLastError() == 87);
        CHECK((wide ? WTSEnumerateProcessesW : WTSEnumerateProcessesA)(0, 0, 1, &list, &n) && n && list);
        for (u32 i = 0; i < n; ++i) {
            if (list[i].pid != GetCurrentProcessId()) continue;
            ++own;
            CHECK(list[i].session == mine && list[i].user && list[i].user[0] == 1);
            u32 length = 0;
            while (wide ? ((const u16 *)list[i].name)[length] : ((const char *)list[i].name)[length]) ++length;
            CHECK(length > 4);
            u32 dot = wide ? ((const u16 *)list[i].name)[length - 4] : (u32)((const char *)list[i].name)[length - 4];
            CHECK(dot == '.');
        }
        CHECK(own == 1);
        WTSFreeMemory(list);
    }
}

// Another process of the same user: open it by number, take its token and
// wait for its end, all without the handle from CreateProcess.
static void other_process(u32 mine) {
    static u16 path[261], line[] = L"session child";
    static H startup[13];
    struct { H process, thread; u32 pid, tid; } child;
    H process, token, copy;
    u32 value, size;
    CHECK(GetModuleFileNameW(0, path, 260));
    *(u32 *)startup = sizeof(H) == 8 ? 104 : 68;
    CHECK(CreateProcessW(path, line, 0, 0, 0, 0, 0, 0, startup, &child));
    CHECK(!OpenProcess(0x400, 0, 0x7ffffffc) && GetLastError() == 87);
    CHECK(process = OpenProcess(0x100400, 0, child.pid));
    CHECK(CloseHandle(child.process) && CloseHandle(child.thread));
    CHECK(GetProcessId(process) == child.pid);
    CHECK(GetExitCodeProcess(process, &value) && value == 259);
    CHECK(!OpenProcessToken(process, 0x200, &token) && GetLastError() == 5);
    CHECK(OpenProcessToken(process, 15, &token));
    CHECK(GetTokenInformation(token, 8, &value, 4, &size) && value == 1);
    CHECK(GetTokenInformation(token, 12, &value, 4, &size) && value == mine);
    CHECK(DuplicateTokenEx(token, 0, 0, 2, 2, &copy));
    CHECK(SetThreadToken(0, copy) && RevertToSelf());
    CHECK(CloseHandle(copy) && CloseHandle(token));
    CHECK(!WaitForSingleObject(process, 10000));
    CHECK(GetExitCodeProcess(process, &value) && value == 9);
    CHECK(CloseHandle(process));
}

void start(void) {
    const u16 *args = GetCommandLineW();
    while (*args && !same(args, L"child")) ++args;
    if (*args) {
        Sleep(1500);
        ExitProcess(9);
    }
    static u16 local[257];
    Session *list = 0;
    u32 n = 0, mine = 0, size, value, *state;
    u16 *text;
    H user, copy, primary, seen;

    CHECK(ProcessIdToSessionId(GetCurrentProcessId(), &mine) && mine);
    CHECK(WTSGetActiveConsoleSessionId() == mine);
    CHECK(!WTSEnumerateSessionsW(0, 1, 1, &list, &n) && GetLastError() == 87);
    CHECK(!WTSEnumerateSessionsW(0, 0, 2, &list, &n) && GetLastError() == 87);
    CHECK(WTSEnumerateSessionsW(0, 0, 1, &list, &n) && n == 2);
    CHECK(!list[0].id && list[0].state == 4 && same(list[0].station, L"Services"));
    CHECK(list[1].id == mine && !list[1].state && same(list[1].station, L"Console"));
    WTSFreeMemory(list);

    SessionA *ansi;
    CHECK(!WTSEnumerateSessionsA(0, 0, 1, 0, &n) && GetLastError() == 87);
    CHECK(WTSEnumerateSessionsA(0, 0, 1, &ansi, &n) && n == 2);
    CHECK(!ansi[0].id && ansi[0].state == 4 && ansi[1].id == mine && !ansi[1].state);
    CHECK(ansi[0].station[0] == 'S' && ansi[0].station[7] == 's' && !ansi[0].station[8]);
    CHECK(ansi[1].station[0] == 'C' && ansi[1].station[6] == 'e' && !ansi[1].station[7]);
    WTSFreeMemory(ansi);
    char *letters;
    CHECK(WTSQuerySessionInformationA(0, mine, 6, &letters, &size) && size == 8 && letters[6] == 'e' && !letters[7]);
    WTSFreeMemory(letters);
    CHECK(WTSQuerySessionInformationA(0, mine, 4, &state, &size) && size == 4 && *state == mine);
    WTSFreeMemory(state);

    CHECK(WTSQuerySessionInformationW(0, mine, 8, &state, &size) && size == 4 && !*state);
    WTSFreeMemory(state);
    CHECK(WTSQuerySessionInformationW(0, ~0u, 4, &state, &size) && size == 4 && *state == mine);
    WTSFreeMemory(state);
    size = 257;
    CHECK(GetUserNameW(local, &size));
    CHECK(WTSQuerySessionInformationW(0, mine, 5, &text, &value));
    CHECK(value == 2 * size && same(text, local));
    WTSFreeMemory(text);
    CHECK(WTSQuerySessionInformationW(0, 0, 5, &text, &value) && value == 2 && !*text);
    WTSFreeMemory(text);
    size = 257;
    CHECK(GetComputerNameW(local, &size));
    CHECK(WTSQuerySessionInformationW(0, mine, 7, &text, &value) && same(text, local));
    WTSFreeMemory(text);
    CHECK(!WTSQuerySessionInformationW(0, 65535, 8, &text, &value) && GetLastError() == 2);

    CHECK(!WTSQueryUserToken(0, &user) && GetLastError() == 1008 && !user);
    CHECK(WTSQueryUserToken(mine, &user));
    CHECK(GetTokenInformation(user, 8, &value, 4, &size) && value == 1);
    CHECK(GetTokenInformation(user, 12, &value, 4, &size) && size == 4 && value == mine);
    CHECK(DuplicateTokenEx(user, 14, 0, 2, 2, &copy));
    CHECK(GetTokenInformation(copy, 8, &value, 4, &size) && value == 2);
    CHECK(GetTokenInformation(copy, 9, &value, 4, &size) && value == 2);
    CHECK(DuplicateTokenEx(copy, 0x2000000, 0, 0, 1, &primary));
    CHECK(!SetThreadToken(0, primary) && GetLastError() == 1349);
    CHECK(CloseHandle(primary));
    CHECK(!DuplicateTokenEx(user, 14, 0, 3, 2, &primary) && GetLastError() == 1346);

    CHECK(!OpenThreadToken(thread, 4, 1, &seen) && GetLastError() == 1008);
    CHECK(SetThreadToken(0, copy));
    CHECK(OpenThreadToken(thread, 12, 1, &seen));
    CHECK(GetTokenInformation(seen, 9, &value, 4, &size) && value == 2);
    CHECK(GetTokenInformation(seen, 12, &value, 4, &size) && value == mine);
    CHECK(CloseHandle(seen) && SetThreadToken(0, 0));
    CHECK(!OpenThreadToken(thread, 12, 1, &seen) && GetLastError() == 1008);
    CHECK(ImpersonateLoggedOnUser(user) && OpenThreadToken(thread, 8, 1, &seen));
    CHECK(CloseHandle(seen) && RevertToSelf());
    CHECK(!OpenThreadToken(thread, 8, 1, &seen) && GetLastError() == 1008);
    descriptors();
    processes(mine);
    other_process(mine);
#ifdef _WIN64
    profile(user);
#endif
    CHECK(CloseHandle(copy) && CloseHandle(user));
    CHECK(!ImpersonateLoggedOnUser(user) && GetLastError() == 6);
    ExitProcess(0);
}
