// SPDX-License-Identifier: MIT
// PE32 overlapped files, user APCs, registered waits, timers and lookups.
typedef unsigned U;
typedef unsigned short W;
#define API __declspec(dllimport) __stdcall
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(U);
U API GetLastError(void);
U API CreateFileW(const W *, U, U, const U *, U, U, U);
int API WriteFile(U, const void *, U, U *, void *);
int API ReadFile(U, void *, U, U *, void *);
int API ReadFileEx(U, void *, U, void *, void *);
int API WriteFileEx(U, const void *, U, void *, void *);
int API GetOverlappedResult(U, void *, U *, int);
int API CancelIo(U);
int API CloseHandle(U);
U API CreateThread(void *, U, U (__stdcall *)(void *), void *, U, U *);
int API GetExitCodeThread(U, U *);
U API SleepEx(U, int);
U API CreateEventW(const U *, int, int, const W *);
int API SetEvent(U);
U API WaitForSingleObject(U, U);
U API WaitForSingleObjectEx(U, U, int);
U API WaitForMultipleObjectsEx(U, const U *, int, U, int);
U API SignalObjectAndWait(U, U, U, int);
U API QueueUserAPC(void *, U, U);
int API RegisterWaitForSingleObject(U *, U, void *, void *, U, U);
int API UnregisterWaitEx(U, U);
U API GetTickCount(void);
U API CreateToolhelp32Snapshot(U, U);
int API Process32First(U, void *);
int API Process32Next(U, void *);
U API GetCurrentProcessId(void);
U API GetCurrentThreadId(void);
int API GetThreadIOPendingFlag(U, int *);
U API timeSetEvent(U, U, U, U, U);
U API timeKillEvent(U);
int API EnumDisplaySettingsA(const char *, U, void *);
int API WSAStartup(U, void *);
int API gethostname(char *, int);
__declspec(dllimport) void *__stdcall gethostbyname(const char *);
__declspec(dllimport) char *__stdcall inet_ntoa(U);
U API inet_addr(const char *);

static void check(int ok, U code) {
    if (!ok) ExitProcess(code);
}
static volatile U calls, last_bytes, last_error, order, ticks, waited;
static void *volatile last_ov;
static void __stdcall io_done(U error, U bytes, void *ov) {
    ++calls;
    last_error = error;
    last_bytes = bytes;
    last_ov = ov;
}
static void __stdcall apc(U data) { order = order * 10 + data; }
static volatile U links, threads, seen[40];
static void __stdcall chain(U id, U msg, U user, U a, U b) {
    (void)id; (void)msg; (void)a; (void)b;
    U self = GetCurrentThreadId(), known = 0;
    for (U i = 0; i < threads; ++i) known |= seen[i] == self;
    if (!known) seen[threads++] = self;
    if (++links < 40) timeSetEvent(1, 0, (U)chain, user, 0);
}
static void __stdcall tick(U id, U msg, U user, U a, U b) {
    (void)id; (void)msg; (void)a; (void)b;
    ticks += user;
}
static void __stdcall signalled(void *context, unsigned char timeout) { waited += timeout ? 100 : *(U *)context; }

static void files(void) {
    static char text[] = "0123456789abcdef", in[32];
    const W *name = L"wxe-async32.bin";
    U n = 0, event = CreateEventW(0, 1, 0, 0);
    // FILE_FLAG_OVERLAPPED | FILE_FLAG_DELETE_ON_CLOSE
    U h = CreateFileW(name, 0xc0000000, 0, 0, 2, 0x44000000, 0);
    check(h != ~0u && event, 1);
    U ov[5] = {0, 0, 0, 0, event};
    int ok = WriteFile(h, text, 16, &n, ov);
    check(ok || GetLastError() == 997, 2);
    check(GetOverlappedResult(h, ov, &n, 1) && n == 16, 3);
    check(!WaitForSingleObject(event, 0), 4);
    ov[2] = 10; // Offset
    ok = ReadFile(h, in, 4, 0, ov);
    check(ok || GetLastError() == 997, 5);
    check(GetOverlappedResult(h, ov, &n, 1) && n == 4 && in[0] == 'a' && in[3] == 'd', 6);

    // The routine runs in an alertable wait only.
    U ex[5] = {0, 0, 4, 0, 0x1234};
    check(ReadFileEx(h, in, 8, ex, io_done), 8);
    check(!calls && SleepEx(1, 0) == 0 && !calls, 9);
    check(SleepEx(1000, 1) == 0xc0 && calls == 1 && last_bytes == 8 && !last_error && last_ov == ex, 10);
    check(in[0] == '4' && in[7] == 'b' && ex[4] == 0x1234, 11);
    check(SleepEx(1, 1) == 0, 12);
    ex[2] = 16;
    check(!ReadFileEx(h, in, 8, ex, io_done) && GetLastError() == 38, 13); // End of file
    ex[2] = 1;
    check(WriteFileEx(h, "XY", 2, ex, io_done), 14);
    check(WaitForSingleObjectEx(event, 0, 1) == 0xc0 && calls == 2 && last_bytes == 2, 15);
    ex[2] = 0;
    check(ReadFileEx(h, in, 4, ex, io_done), 16);
    check(WaitForMultipleObjectsEx(1, &event, 0, 0, 1) == 0xc0 && in[1] == 'X' && in[2] == 'Y' && in[3] == '3', 17);
    check(CancelIo(h) && CloseHandle(h) && CloseHandle(event), 18);
}
// Routines from another thread end each kind of alertable wait.
static volatile U woken, stage;
static void __stdcall wake(U value) { woken += value; }
static U __stdcall sleeper(void *arg) {
    U never[2] = {CreateEventW(0, 1, 0, 0), CreateEventW(0, 1, 0, 0)};
    (void)arg;
    U a = SleepEx(~0u, 1);
    stage = 1;
    U b = WaitForSingleObjectEx(never[0], ~0u, 1);
    stage = 2;
    U c = WaitForMultipleObjectsEx(2, never, 0, 5000, 1);
    stage = 3;
    U d = WaitForMultipleObjectsEx(2, never, 1, 5000, 1);
    return a == 0xc0 && b == 0xc0 && c == 0xc0 && d == 0xc0 && CloseHandle(never[0]) && CloseHandle(never[1]) ? 5 : 6;
}
static void other_thread(void) {
    U code = 0, thread = CreateThread(0, 0, sleeper, 0, 0, 0);
    int pending = 7;
    check(GetThreadIOPendingFlag(thread, &pending) && !pending, 26);
    pending = 7;
    check(GetThreadIOPendingFlag((U)-2, &pending) && !pending, 26);
    check(!GetThreadIOPendingFlag(thread, 0) && GetLastError() == 87, 26);
    pending = 7;
    check(!GetThreadIOPendingFlag(0, &pending) && GetLastError() == 6 && pending == 7, 26);
    for (U i = 0; i < 4; ++i) {
        for (U k = 0; k < 400 && stage != i; ++k) SleepEx(5, 0);
        SleepEx(20, 0);
        check(woken == i && QueueUserAPC(wake, thread, 1), 28);
    }
    check(!WaitForSingleObject(thread, 5000) && GetExitCodeThread(thread, &code) && code == 5 && woken == 4, 29);
    check(!QueueUserAPC(wake, thread, 1) && GetLastError() == 31 && CloseHandle(thread), 29);
}
static void waits(void) {
    U a = CreateEventW(0, 0, 0, 0), b = CreateEventW(0, 0, 1, 0), handle, value = 7;
    check(QueueUserAPC(apc, ~0u - 1, 1) && QueueUserAPC(apc, ~0u - 1, 2) && !order, 20);
    check(SleepEx(0, 1) == 0xc0 && order == 12, 21);
    check(SignalObjectAndWait(a, b, 1000, 0) == 0 && WaitForSingleObject(a, 0) == 0, 22);
    check(RegisterWaitForSingleObject(&handle, a, signalled, &value, ~0u, 8), 23); // Once
    SetEvent(a);
    for (U i = 0; i < 200 && !waited; ++i) SleepEx(5, 0);
    check(waited == 7 && UnregisterWaitEx(handle, ~0u), 24);
    check(RegisterWaitForSingleObject(&handle, a, signalled, &value, 20, 0), 25);
    for (U i = 0; i < 200 && waited < 207; ++i) SleepEx(5, 0);
    check(waited >= 207 && UnregisterWaitEx(handle, ~0u), 26);
    U after = waited;
    SleepEx(60, 0);
    check(waited == after, 27);

    other_thread();
    U id = timeSetEvent(5, 1, (U)tick, 1, 1 | 0x100);
    check(id != 0, 30);
    for (U i = 0; i < 200 && ticks < 5; ++i) SleepEx(5, 0);
    check(ticks >= 5 && !timeKillEvent(id) && timeKillEvent(id) == 97, 31);
    after = ticks;
    SleepEx(40, 0);
    check(ticks == after, 32);
    check(timeSetEvent(5, 0, a, 0, 0x10) && !WaitForSingleObject(a, 2000), 33);
    // Each one-shot timer sets the next from its callback, as sound libraries
    // do. The timers alternate between few threads instead of creating new ones.
    check(timeSetEvent(1, 0, (U)chain, 1, 0) != 0, 34);
    for (U i = 0; i < 400 && links < 40; ++i) SleepEx(5, 0);
    check(links == 40 && threads <= 3, 35);
}
static void lookups(void) {
    static struct { U size, usage, pid; U rest[6]; char name[260]; } p = {.size = 296};
    U h = CreateToolhelp32Snapshot(2, 0), found = 0;
    for (int ok = Process32First(h, &p); ok; ok = Process32Next(h, &p))
        found |= p.pid == GetCurrentProcessId() && p.name[0] && p.name[1];
    check(found && GetLastError() == 18 && CloseHandle(h), 40);
    static U mode[55];
    for (U i = 0; i < 55; ++i) mode[i] = 0xcccccccc;
    check(EnumDisplaySettingsA(0, ~0u, mode), 41);
    check(mode[104 / 4] == 32 && mode[108 / 4] >= 640 && mode[112 / 4] >= 480 && mode[31] == 0xcccccccc, 42);
    static U data[128];
    static char host[256];
    check(!WSAStartup(0x202, data) && !gethostname(host, 256) && host[0], 43);
    const char *ip = inet_ntoa(0x0100007f);
    check(ip && ip[0] == '1' && ip[3] == '.' && ip[8] == '1' && !ip[9], 44);
    check(inet_addr("127.0.0.1") == 0x0100007f, 46);
    U **entry = gethostbyname("127.0.0.1");
    check(entry && *(U *)(*(U **)(entry[3])) == 0x0100007f, 45);
}
void mainCRTStartup(void) {
    files();
    waits();
    lookups();
    ExitProcess(0);
}
