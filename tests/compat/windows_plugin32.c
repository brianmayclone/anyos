// SPDX-License-Identifier: MIT
// Load a DLL that was absent from the startup import table.
#include <stdint.h>
typedef uint32_t U;
#define API __declspec(dllimport) __stdcall
API U GetCurrentThreadId(void);
#ifdef PROBE
API int SetDefaultDllDirectories(U);
API U GetModuleHandleW(const uint16_t *);
API int GetModuleHandleExW(U, const uint16_t *, U *);
API U LoadLibraryExW(const uint16_t *, U, U);
API U LoadLibraryW(const uint16_t *);
API U LoadLibraryA(const char *);
API int FreeLibrary(U);
API void *GetProcAddress(U, const char *);
API U GetLastError(void);
API __declspec(noreturn) void ExitProcess(U);

API U CreateThread(void *, U, U (__stdcall *)(void *), void *, U, U *);
API U CreateEventW(void *, int, int, void *);
API U WaitForSingleObject(U, U);
API int SetEvent(U);
API int CloseHandle(U);
API int DisableThreadLibraryCalls(U);
API unsigned char CreateSymbolicLinkW(const uint16_t *, const uint16_t *, U);
API int DeleteFileW(const uint16_t *);
static U gate, ready;
static U (__stdcall *read_tls)(void);
static U __stdcall worker(void *arg) {
    if (!SetEvent(ready)) ExitProcess(16);
    if (WaitForSingleObject(gate, 4000) || read_tls() != (U)arg || read_tls() != 0)
        ExitProcess(10);
    return 0;
}
static void check_tls(void) {
    gate = CreateEventW(0, 1, 0, 0);
    ready = CreateEventW(0, 0, 0, 0);
    U old = CreateThread(0, 0, worker, (void *)41, 0, 0);
    if (!gate || !old || !ready || WaitForSingleObject(ready, 4000))
        ExitProcess(11);
    U plugin = LoadLibraryW(L"C:\\static32.dll");
    if (!plugin || DisableThreadLibraryCalls(plugin))
        ExitProcess(12);
    read_tls = GetProcAddress(plugin, "Attached");
    if (!read_tls || read_tls() != 42 || !SetEvent(gate))
        ExitProcess(13);
    U next = CreateThread(0, 0, worker, (void *)43, 0, 0);
    if (!next || WaitForSingleObject(old, 4000) || WaitForSingleObject(next, 4000) || read_tls() != 0)
        ExitProcess(14);
    if (!CloseHandle(ready) || !CloseHandle(gate) || !CloseHandle(old) || !CloseHandle(next))
        ExitProcess(15);
}
// A symbolic link leads to a DLL like a file, and to an error without one.
static void check_link(void) {
    static const uint16_t link[] = L"C:\\linked32.dll";
    DeleteFileW(link);
    if (!CreateSymbolicLinkW(link, L"C:\\missing32.dll", 2)) ExitProcess(30);
    if (LoadLibraryW(link) || GetLastError() != 126 || !DeleteFileW(link)) ExitProcess(31);
    if (!CreateSymbolicLinkW(link, L"C:\\plugin32.dll", 2)) ExitProcess(32);
    U h = LoadLibraryW(link);
    U (__stdcall *attached)(void) = h ? GetProcAddress(h, "Attached") : 0;
    if (!attached || attached() != GetCurrentThreadId()) ExitProcess(33);
    if (!FreeLibrary(h) || !DeleteFileW(link)) ExitProcess(34);
}
// The last FreeLibrary detaches the DLL. The next load starts afresh, even
// after repeated unloads and reloads.
static void check_unload(U h, const uint16_t *path) {
    volatile U detached = 0;
    for (U round = 0; round < 300; ++round) {
        void (__stdcall *report)(volatile U *) = GetProcAddress(h, "Report");
        if (!report) ExitProcess(20);
        detached = 0;
        report(&detached);
        if (!FreeLibrary(h) || detached != 1) ExitProcess(21);
        if (GetModuleHandleW(L"plugin32.dll") || GetProcAddress(h, "Report")) ExitProcess(22);
        h = LoadLibraryW(path);
        U (__stdcall *attached)(void) = GetProcAddress(h, "Attached");
        if (!h || !attached || attached() != GetCurrentThreadId()) ExitProcess(23);
    }
    U pinned;
    if (!GetModuleHandleExW(1, L"plugin32.dll", &pinned) || pinned != h || !FreeLibrary(h) || !FreeLibrary(h) ||
        GetModuleHandleW(L"plugin32.dll") != h) ExitProcess(24);
}
void mainCRTStartup(void) {
    if (GetModuleHandleW(L"plugin32.dll")) ExitProcess(1);
#ifdef SIBLING
    if (LoadLibraryExW(L"plugin32.dll", 0, 0x800) || GetLastError() != 126 ||
        LoadLibraryW(L"..\\plugin32.dll") || GetLastError() != 126)
        ExitProcess(17);
    U h = LoadLibraryW(L"plugin32.dll");
#else
    U h = LoadLibraryExW(L"C:\\plugin32.dll", 0, 8);
#endif
    if (!h || GetModuleHandleW(L"plugin32.dll") != h) ExitProcess(2);
    U (__stdcall *attached)(void) = GetProcAddress(h, "Attached");
    if (!attached || attached() != GetCurrentThreadId()) ExitProcess(3);
    if (LoadLibraryA("C:\\plugin32.dll") != h || !FreeLibrary(h) || attached() != GetCurrentThreadId())
        ExitProcess(4);
    if (!SetDefaultDllDirectories(0x800) || LoadLibraryW(L"reject32.dll") || GetLastError() != 126 ||
        LoadLibraryW(L"C:reject32.dll") || GetLastError() != 126)
        ExitProcess(7);
    if (LoadLibraryW(L"C:\\reject32.dll") || GetLastError() != 1114 ||
        GetModuleHandleW(L"reject32.dll")) ExitProcess(5);
#ifdef MANY
    // Cross both the startup record table and the initial module limit.
    // The following TLS, rejection and unload checks run in the extension.
    char path[] = "C:\\many\\000.dll";
    for (U i = 0; i < 200; ++i) {
        path[8] = '0' + i / 100;
        path[9] = '0' + i / 10 % 10;
        path[10] = '0' + i % 10;
        U module = LoadLibraryA(path);
        if (!module) ExitProcess(35);
        U (__stdcall *value)(void) = GetProcAddress(module, "Attached");
        if (!value || value() != 42) ExitProcess(36);
    }
    if (LoadLibraryW(L"C:\\reject32.dll") || GetLastError() != 1114) ExitProcess(37);
#endif
    check_tls();
    check_link();
#ifdef SIBLING
    check_unload(h, L"plugin32.dll");
#else
    check_unload(h, L"C:\\plugin32.dll");
#endif
    ExitProcess(0);
}
#elif defined(STATIC)
static volatile U slot = UINT32_MAX;
static const U seed = 41;
static U *data(void) {
    U **slots;
    __asm__ volatile("movl %%fs:0x2c,%0" : "=r"(slots));
    return slots[slot];
}
static void __stdcall attach(void *base, U reason, void *reserved) {
    (void)base; (void)reserved;
    if ((reason == 1 || reason == 2) && slot && slot < 1024 && data()[0] == seed && !data()[1])
        data()[0] += reason;
}
typedef void (__stdcall *Callback)(void *, U, void *);
static const Callback callbacks[] = {attach, 0};
const struct {
    const U *start, *end;
    volatile U *index;
    const Callback *callbacks;
    U zero_fill, flags;
} _tls_used = {&seed, &seed + 1, &slot, callbacks, sizeof(U), 0};
int __stdcall DllMain(U module, U reason, void *reserved) {
    (void)module; (void)reserved;
    return reason != 1 || (slot && slot < 1024 && data()[0] == 42);
}
void __stdcall Report(volatile U *out) { *out = 0; }
U __stdcall Attached(void) {
    U value = data()[0];
    data()[0] = 0;
    return value;
}
#else
static U owner;
static volatile U *gone;
void __stdcall Report(volatile U *out) { gone = out; }
int __stdcall DllMain(U module, U reason, void *reserved) {
    (void)module;
    if (!reason && !reserved && gone) *gone += 1;
    if (reason == 1) {
        if (reserved || owner) return 0;
        owner = GetCurrentThreadId();
#ifdef REJECT
        return 0;
#endif
    }
    return 1;
}
U __stdcall Attached(void) { return owner; }
#endif
