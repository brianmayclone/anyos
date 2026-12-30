// SPDX-License-Identifier: MIT
// services.exe. Starts the automatic services of the WXE prefix once per
// boot, as Windows does. Each service keeps running on its own afterwards.
// Then it stays and acts when a service fails. With `/moves` it only carries
// out what programs left for this start, see pending_moves.c.
#include <stdint.h>
typedef uint16_t W;
typedef unsigned U;
typedef uintptr_t H;
#define API __declspec(dllimport)
API long RegOpenKeyExW(H, const W *, U, U, H *);
API long RegEnumKeyExW(H, U, W *, U *, U *, W *, U *, void *);
API long RegQueryValueExW(H, const W *, U *, U *, void *, U *);
API long RegCloseKey(H);
API H OpenSCManagerW(const W *, const W *, U);
API H OpenServiceW(H, const W *, U);
API int StartServiceW(H, U, const W **);
API int CloseServiceHandle(H);
API int QueryServiceConfig2W(H, U, void *, U, U *);
API U WxeService(U, H, H, H);
API U GetLastError(void);
API uint64_t GetTickCount64(void);
API void Sleep(U);
API int CreateProcessW(const W *, W *, void *, void *, int, U, void *, const W *, const void *, H *);
API int CloseHandle(H);
API H CreateMutexW(void *, int, const W *);
API const W *GetCommandLineW(void);
API __declspec(noreturn) void ExitProcess(U);
void pending_moves(void);

static U number(H key, const W *name) {
    U type, value = 0, bytes = sizeof value;
    return !RegQueryValueExW(key, name, 0, &type, &value, &bytes) && type == 4 && bytes == 4 ? value : 0;
}

// ---- after the start ----
enum { ACTIONS = 2, FLAG = 4, FETCH_FAILURE = 10, RESTART = 1, COMMAND = 3, PENDING = 997, RUNNING = 1056, WATCHED = 64 };
typedef struct { U crashed, code; W name[257]; } Failure;
typedef struct {
    W name[257];
    U count, kind, tries; // failures since the last reset, action that is due
    uint64_t last, due;
} Watched;
typedef struct {
    U reset;
    const W *reboot, *command;
    U count;
    const struct { U kind, delay; } *actions;
} Recovery;
static Watched watched[WATCHED];
static union { Recovery r; char room[8192]; } recovery;

static int same(const W *a, const W *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}
// The kernel gives names in one case.
static Watched *watch(const W *name) {
    Watched *oldest = 0;
    for (U i = 0; i < WATCHED; ++i) {
        Watched *w = watched + i;
        if (same(w->name, name)) return w;
        if (!w->kind && (!oldest || w->last < oldest->last)) oldest = w;
    }
    if (oldest) {
        oldest->count = 0;
        for (U i = 0; i < 257; ++i) oldest->name[i] = name[i];
    }
    return oldest;
}
static int read_recovery(H service) {
    U need;
    return QueryServiceConfig2W(service, ACTIONS, &recovery, sizeof recovery, &need);
}
static void failed_service(H manager, const Failure *f) {
    U flag = 0, need;
    H service = OpenServiceW(manager, f->name, 1);
    if (!service) return;
    Watched *w = watch(f->name);
    // A service that reports its own end is only restarted if it says so.
    int due = w && read_recovery(service) && recovery.r.count && recovery.r.actions &&
              (f->crashed || (QueryServiceConfig2W(service, FLAG, &flag, 4, &need) && flag));
    CloseServiceHandle(service);
    if (!due) return;
    const uint64_t now = GetTickCount64();
    if (recovery.r.reset != 0xffffffff && now - w->last >= (uint64_t)recovery.r.reset * 1000) w->count = 0;
    // The last action stands for all further failures.
    const U at = w->count < recovery.r.count ? w->count : recovery.r.count - 1;
    ++w->count;
    w->last = now;
    w->due = now + recovery.r.actions[at].delay;
    w->tries = 0;
    // A service must not restart the computer of a user who is working.
    const U kind = recovery.r.actions[at].kind;
    w->kind = kind == RESTART || kind == COMMAND ? kind : 0;
}
static void run_command(H manager, const Watched *w) {
    static W line[1024];
    U n = 0;
    H service = OpenServiceW(manager, w->name, 1);
    const W *s = service && read_recovery(service) ? recovery.r.command : 0;
    while (s && *s && n < 1000) {
        if (s[0] != '%' || s[1] != '1' || s[2] != '%') {
            line[n++] = *s++;
            continue;
        }
        W digits[10];
        U m = 0;
        for (U v = w->count; v || !m; v /= 10) digits[m++] = (W)('0' + v % 10);
        while (m) line[n++] = digits[--m];
        s += 3;
    }
    line[n] = 0;
    if (service) CloseServiceHandle(service);
    struct { U bytes; H rest[12]; } start = {sizeof start, {0}};
    _Static_assert(sizeof start == 104, "STARTUPINFOW");
    H made[3];
    if (n && CreateProcessW(0, line, 0, 0, 0, 0, 0, 0, &start, made)) CloseHandle(made[0]), CloseHandle(made[1]);
}
static void act(H manager, Watched *w) {
    if (w->kind == COMMAND) {
        w->kind = 0;
        run_command(manager, w);
        return;
    }
    H service = OpenServiceW(manager, w->name, 0x10);
    // The old process may still be on its way out.
    int again = service && !StartServiceW(service, 0, 0) && GetLastError() == RUNNING && ++w->tries < 20;
    if (service) CloseServiceHandle(service);
    if (again) w->due = GetTickCount64() + 500;
    else w->kind = 0;
}
static __declspec(noreturn) void stay(H manager) {
    for (;;) {
        Failure f;
        U error;
        while (!(error = WxeService(FETCH_FAILURE, (H)&f, 0, 0))) failed_service(manager, &f);
        if (error != PENDING) ExitProcess(error);
        for (U i = 0; i < WATCHED; ++i)
            if (watched[i].kind && watched[i].due <= GetTickCount64()) act(manager, watched + i);
        Sleep(500);
    }
}

static int only_moves(void) {
    const W *line = GetCommandLineW(), *end = line;
    while (*end) ++end;
    return end - line > 6 && same(end - 6, L"/moves");
}

void mainCRTStartup(void) {
    if (only_moves()) {
        pending_moves();
        ExitProcess(0);
    }
    // Only one may count the failures. The system ends the lock with the process.
    if (!CreateMutexW(0, 1, L"Global\\WxeServices") || GetLastError() == 183)
        ExitProcess(0);
    H root, manager = OpenSCManagerW(0, 0, 1);
    if (!manager || RegOpenKeyExW(0x80000002u, L"SYSTEM\\CurrentControlSet\\Services", 0, 0x20119, &root))
        ExitProcess(0);
    // Delayed services follow all others. A failed start is not retried,
    // and never prevents the next service from starting.
    for (U delayed = 0; delayed < 2; ++delayed) {
        for (U i = 0;; ++i) {
            W name[257];
            U length = 257;
            H key;
            if (RegEnumKeyExW(root, i, name, &length, 0, 0, 0, 0))
                break;
            if (RegOpenKeyExW(root, name, 0, 0x20119, &key))
                continue;
            int due = number(key, L"Type") == 16 && number(key, L"Start") == 2 &&
                      !!number(key, L"DelayedAutostart") == (int)delayed;
            RegCloseKey(key);
            if (!due)
                continue;
            H service = OpenServiceW(manager, name, 0x10);
            if (service) {
                StartServiceW(service, 0, 0);
                CloseServiceHandle(service);
            }
        }
    }
    RegCloseKey(root);
    stay(manager);
}
