// SPDX-License-Identifier: MIT
// BaseGetNamedObjectDirectory returns a borrowed object-manager directory.
// Deliberate misuse at the end checks recovery from a recycled slot in WXE.
#include <stdint.h>
typedef unsigned U;
typedef uint16_t W;
typedef uintptr_t H;
#define API __declspec(dllimport) __stdcall
#define SELF ((H)-1)
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
__declspec(noreturn) void API ExitProcess(U);
U API BaseGetNamedObjectDirectory(H *);
U API NtQueryObject(H, U, void *, U, U *);
U API NtClose(H);
int API CloseHandle(H);
U API GetLastError(void);
__declspec(dllimport) const W *__stdcall GetCommandLineW(void);
U API GetModuleFileNameW(H, W *, U);
int API CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, void *, void *);
H API OpenProcess(U, int, U);
int API SetEvent(H);
int API GetExitCodeProcess(H, U *);
int API GetHandleInformation(H, U *);
int API SetHandleInformation(H, U, U);
int API DuplicateHandle(H, H, H, H *, U, int, U);
U API WaitForSingleObject(H, U);
H API CreateEventW(void *, int, int, const W *);
U API GetCurrentProcessId(void);
int API ProcessIdToSessionId(U, U *);
H API CreateThread(void *, H, U (__stdcall *)(void *), void *, U, U *);
int API GetExitCodeThread(H, U *);

static W *put(W *dst, const W *s) {
    while (*s) *dst++ = *s++;
    *dst = 0;
    return dst;
}
static void expected(W *name, U session) {
    if (session) {
        W digits[10];
        U n = 0;
        name = put(name, L"\\Sessions\\");
        do { digits[n++] = '0' + session % 10; } while ((session /= 10));
        while (n) *name++ = digits[--n];
    }
    put(name, L"\\BaseNamedObjects");
}
static int matches(H h, U kind, const W *value) {
    union {
        struct { W bytes, capacity; const W *text; } s;
        H room[80];
    } info;
    U needed, n = 0;
    while (value[n]) ++n;
    if (NtQueryObject(h, kind, &info, sizeof info, &needed) || needed > sizeof info ||
        info.s.bytes != n * 2 || info.s.capacity != 2 * n + 2 || !info.s.text) return 0;
    for (U i = 0; i <= n; ++i) if (info.s.text[i] != value[i]) return 0;
    return 1;
}
static U __stdcall repeatedly(void *arg) {
    for (U i = 0; i < 128; ++i) {
        H got = 0;
        if (BaseGetNamedObjectDirectory(&got) || got != (H)arg) return 1;
    }
    return 0;
}
// Keep a real second process alive while the parent attempts a
// cross-process duplicate. The pseudo process handle takes the local path.
static H rendezvous(U pid, W stage) {
    W name[48];
    W *at = put(name, L"Local\\WXEDirectory");
    *at++ = stage;
    do { *at++ = '0' + pid % 10; } while ((pid /= 10));
    *at = 0;
    H event = CreateEventW(0, 0, 0, name);
    CHECK(event);
    return event;
}
static void remote_refusal(H directory) {
    struct { H process, thread; U pid, tid; } child;
    W path[260], command[] = L"x +";
    static U startup[26] = {sizeof(H) == 8 ? 104 : 68};
    U code;
    U n = GetModuleFileNameW(0, path, 260);
    CHECK(n && n < 260 && CreateProcessW(path, command, 0, 0, 0, 0, 0, 0, startup, &child));
    H ready = rendezvous(child.pid, 'R'), done = rendezvous(child.pid, 'D');
    CHECK(!WaitForSingleObject(ready, 10000));
    H other = OpenProcess(0x40, 0, child.pid); // PROCESS_DUP_HANDLE
    H copy = 0, refused = 0;
    CHECK(other && DuplicateHandle(SELF, directory, SELF, &copy, 0, 0, 2));
    CHECK(!DuplicateHandle(SELF, copy, other, &refused, 0, 0, 2) && GetLastError() == 50);
    CHECK(matches(copy, 2, L"Directory"));
    CHECK(!DuplicateHandle(SELF, copy, other, &refused, 0, 0, 3) && GetLastError() == 50);
    CHECK(NtClose(copy) == 0xc0000008); // STATUS_INVALID_HANDLE
    CHECK(matches(directory, 2, L"Directory"));
    CHECK(SetEvent(done) && !WaitForSingleObject(child.process, 10000));
    CHECK(GetExitCodeProcess(child.process, &code) && !code);
    CHECK(CloseHandle(other) && CloseHandle(ready) && CloseHandle(done));
    CHECK(CloseHandle(child.thread) && CloseHandle(child.process));
}
void mainCRTStartup(void) {
    const W *line = GetCommandLineW(), *end = line;
    while (*end) ++end;
    if (end - line >= 2 && end[-2] == ' ' && end[-1] == '+') {
        U pid = GetCurrentProcessId();
        H ready = rendezvous(pid, 'R'), done = rendezvous(pid, 'D');
        CHECK(SetEvent(ready) && !WaitForSingleObject(done, 10000));
        CHECK(CloseHandle(ready) && CloseHandle(done));
        ExitProcess(0);
    }
    H h = 0, copy = 0, refused = 0;
    U session, flags, needed, basic[14];
    W name[48];
    CHECK(BaseGetNamedObjectDirectory(0) == 0xc000000d);
    CHECK(!BaseGetNamedObjectDirectory(&h) && h);
    CHECK(ProcessIdToSessionId(GetCurrentProcessId(), &session));
    expected(name, session);
    CHECK(matches(h, 2, L"Directory"));
    CHECK(matches(h, 1, name));
    CHECK(NtQueryObject(h, 1, 0, 0, &needed) == 0xc0000004 && needed > sizeof(H) * 2);
    CHECK(!NtQueryObject(h, 0, basic, sizeof basic, &needed) && basic[1] == 3 && basic[2]);
    CHECK(NtQueryObject(h, 1, 0, 0, &needed) == 0xc0000004 && needed == basic[9]);
    CHECK(NtQueryObject(h, 2, 0, 0, &needed) == 0xc0000004 && needed == basic[10]);
    CHECK(GetHandleInformation(h, &flags) && !flags);
    CHECK(!SetHandleInformation(h, 1, 1));
    CHECK(WaitForSingleObject(h, 0) == UINT32_MAX);
    H thread = CreateThread(0, 0, repeatedly, (void *)h, 0, 0);
    CHECK(thread && !repeatedly((void *)h));
    U code;
    CHECK(!WaitForSingleObject(thread, 10000) && GetExitCodeThread(thread, &code) && !code);
    CHECK(CloseHandle(thread));
    CHECK(!DuplicateHandle(SELF, h, SELF, &refused, 0, 1, 2));
    CHECK(!DuplicateHandle(SELF, h, SELF, &refused, 0x100000, 0, 0));
    CHECK(DuplicateHandle(SELF, h, SELF, &copy, 0, 0, 2) && copy && copy != h);
    CHECK(matches(copy, 1, name) && !repeatedly((void *)h));
    CHECK(!NtClose(h));
    H event = CreateEventW(0, 0, 0, 0);
    CHECK(event && event == h && matches(event, 2, L"Event"));
    H fresh = 0;
    CHECK(!BaseGetNamedObjectDirectory(&fresh) && fresh && fresh != event && fresh != copy);
    CHECK(matches(fresh, 1, name) && matches(copy, 2, L"Directory"));
    CHECK(CloseHandle(copy) && CloseHandle(event));
    CHECK(CloseHandle(fresh));
    CHECK(!BaseGetNamedObjectDirectory(&h) && matches(h, 1, name));
    remote_refusal(h);
    ExitProcess(0);
}
