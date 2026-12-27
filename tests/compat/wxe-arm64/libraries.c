// SPDX-License-Identifier: MIT
// Start code of libraries: imported ones, ones loaded later, and new threads.
#include "library.h"
#define IMPORT __declspec(dllimport)
typedef void *HANDLE;
IMPORT HANDLE CreateThread(void *, QWORD, DWORD (*)(void *), void *, DWORD, DWORD *);
IMPORT DWORD WaitForSingleObject(HANDLE, DWORD);
IMPORT int GetExitCodeThread(HANDLE, DWORD *);
IMPORT int CloseHandle(HANDLE);
IMPORT __declspec(noreturn) void ExitProcess(DWORD);
IMPORT __declspec(noreturn) void ExitThread(DWORD);
IMPORT HANDLE LoadLibraryW(const unsigned short *);
IMPORT void *GetProcAddress(HANDLE, const char *);
IMPORT DWORD GetLastError(void);
IMPORT void Sleep(DWORD);
IMPORT State *wxe_state(void);
IMPORT int *wxe_value(void);

enum { THREADS = 6 };
typedef State *(*GetState)(void);
typedef int *(*GetValue)(void);

static int own_calls[4];
static __declspec(thread) int own = FRESH;
static void callback(void *base, DWORD reason, void *reserved) {
    (void)base, (void)reserved;
    if (reason < 4) __atomic_fetch_add(&own_calls[reason], 1, __ATOMIC_SEQ_CST);
}
STATIC_TLS(callback)

static GetValue plugin_value;

static DWORD worker(void *arg) {
    int id = (int)(QWORD)arg;
    if (own != FRESH || *wxe_value() != FRESH) return 70;
    own = *wxe_value() = id;
    Sleep(2);
    if (own != id || *wxe_value() != id) return 71;
    if (id & 1) ExitThread(42);
    return 42;
}

// Started before the plugin is there, and still gets its variables.
static DWORD early(void *arg) {
    (void)arg;
    GetValue get;
    while (!(get = __atomic_load_n(&plugin_value, __ATOMIC_ACQUIRE))) Sleep(1);
    return *get() == FRESH ? 42 : 72;
}

static DWORD join(HANDLE thread) {
    DWORD code = 0;
    if (WaitForSingleObject(thread, 20000) || !GetExitCodeThread(thread, &code)) return 73;
    CloseHandle(thread);
    return code;
}

static int run(void) {
    HANDLE threads[THREADS];
    for (int i = 0; i < THREADS; i++)
        if (!(threads[i] = CreateThread(0, 0, worker, (void *)(QWORD)(i + 1), 0, 0))) return 50;
    for (int i = 0; i < THREADS; i++) {
        DWORD code = join(threads[i]);
        if (code != 42) return code;
    }
    return 42;
}

static int counted(const State *s, int threads) {
    return s->callbacks[1] == 1 && s->mains[1] == 1 && s->callbacks[2] == threads && s->mains[2] == threads
        && s->callbacks[3] == threads && s->mains[3] == threads && s->caught == 1 && !s->wrong;
}

static int test(void) {
    if (own_calls[1] != 1 || own != FRESH || *wxe_value() != FRESH) return 51;
    if (!counted(wxe_state(), 0)) return 52;
    int code = run();
    if (code != 42) return code;
    if (!counted(wxe_state(), THREADS) || own_calls[2] != THREADS || own_calls[3] != THREADS) return 53;

    HANDLE waiting = CreateThread(0, 0, early, 0, 0, 0);
    if (!waiting) return 54;
    Sleep(5);
    HANDLE plugin = LoadLibraryW(L"wxe-plugin.dll");
    if (!plugin) return 55;
    GetState state = (GetState)GetProcAddress(plugin, "wxe_state");
    GetValue value = (GetValue)GetProcAddress(plugin, "wxe_value");
    if (!state || !value || !counted(state(), 0) || *value() != FRESH) return 56;
    __atomic_store_n(&plugin_value, value, __ATOMIC_RELEASE);
    if (join(waiting) != 42) return 57;
    if (LoadLibraryW(L"wxe-plugin.dll") != plugin || state()->mains[1] != 1) return 58;
    // The waiting thread began before the plugin, but ended with it.
    if (state()->mains[2] != 0 || state()->mains[3] != 1) return 59;
    code = run();
    if (code != 42) return code;
    if (state()->mains[2] != THREADS || state()->mains[3] != THREADS + 1 || state()->wrong) return 60;

    if (LoadLibraryW(L"wxe-refuse.dll") || GetLastError() != 1114) return 61;
    if (run() != 42) return 62;
    return 42;
}

void mainCRTStartup(void) { ExitProcess(test()); }
