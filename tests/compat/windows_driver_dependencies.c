// SPDX-License-Identifier: MIT
// Dynamic lookup of optional Windows driver dependencies. Failure codes
// identify the library (tens) and the operation (units).
#include <stdint.h>
typedef uintptr_t Module;
typedef unsigned U;
typedef uint8_t (__stdcall *Draw)(void *, U);
typedef U (__stdcall *Policy)(const void *, U *, U);
#define API __declspec(dllimport)
API void __stdcall ExitProcess(U);
API Module __stdcall LoadLibraryA(const char *);
API Module __stdcall LoadLibraryW(const uint16_t *);
API Module __stdcall GetModuleHandleA(const char *);
API U __stdcall GetModuleFileNameA(Module, char *, U);
API void *__stdcall GetProcAddress(Module, const char *);
API void __stdcall SetLastError(U);
API U __stdcall GetLastError(void);
API int __stdcall FreeLibrary(Module);

static int missing(Module h, const char *name) {
    SetLastError(0);
    return GetProcAddress(h, name) == 0 && GetLastError() == 127;
}

static int matches(Module h, const char *name) {
    char path[260];
    U n = GetModuleFileNameA(h, path, sizeof path);
    if (!n || n >= sizeof path || path[n]) return 0;
    U i = n;
    while (i && path[i - 1] != '\\' && path[i - 1] != '/') --i;
    while (i < n) {
        char c = path[i++];
        if (c >= 'A' && c <= 'Z') c += 'a' - 'A';
        if (c != *name++) return 0;
    }
    return !*name;
}

static const char *const names[] = {
    "cryptbase.dll", "cryptnet.dll", "devobj.dll", "drvstore.dll", "msasn1.dll", "wldp.dll"
};
#define COUNT (sizeof names / sizeof *names)
void start(void) {
    Module handles[COUNT];
    Module core = GetModuleHandleA("kernel32.dll");
    if (!core) ExitProcess(1);
    for (U i = 0; i < COUNT; ++i) {
        const U code = 10 * (i + 1);
        static const char root[] = "C:\\Windows\\System32\\";
        uint16_t path[64];
        U j = 0;
        for (; root[j]; ++j) path[j] = root[j];
        const char *p = names[i];
        while (*p) path[j++] = *p++;
        path[j] = 0;
        Module h = handles[i] = LoadLibraryW(path);
        if (!h || h == core) ExitProcess(code);
        for (U k = 0; k < i; ++k)
            if (handles[k] == h) ExitProcess(code + 1);
        if (LoadLibraryA(names[i]) != h || GetModuleHandleA(names[i]) != h) ExitProcess(code + 2);
        if (!matches(h, names[i])) ExitProcess(code + 3);
        if (!missing(h, "GetLastError") || !missing(h, "WxeDllPresent")) ExitProcess(code + 4);
        if (!missing(h, (const char *)1) || !missing(h, (const char *)680)) ExitProcess(code + 5);
        if (i && (!missing(h, "SystemFunction036") || !missing(h, (const char *)9))) ExitProcess(code + 6);
    }
    Draw draw = (Draw)GetProcAddress(handles[0], "SystemFunction036");
    if (!draw || draw != (Draw)GetProcAddress(handles[0], (const char *)9)) ExitProcess(71);
    if (draw(0, 1) || !draw(0, 0)) ExitProcess(72);
    uint8_t buffer[259];
    buffer[0] = 42;
    buffer[258] = 17;
    if (!draw(buffer + 1, 257) || buffer[0] != 42 || buffer[258] != 17) ExitProcess(73);
    // PowerShell ends at its start if this function is missing.
    Policy policy = (Policy)GetProcAddress(handles[5], "WldpGetLockdownPolicy");
    U state = 7;
    if (!policy || !missing(core, "WldpGetLockdownPolicy")) ExitProcess(74);
    if (policy(0, &state, 0) || state || policy(0, 0, 0) != 0x80070057u) ExitProcess(75);
    for (U i = 0; i < COUNT; ++i)
        if (!FreeLibrary(handles[i]) || !FreeLibrary(handles[i])) ExitProcess(80 + i);
    ExitProcess(0);
}
