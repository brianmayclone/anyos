// SPDX-License-Identifier: MIT
// Load a DLL that was absent from the startup import table.
#include <stdint.h>
typedef uint32_t U;
#define API __declspec(dllimport) __stdcall
API U GetCurrentThreadId(void);
#ifdef PROBE
API int SetDefaultDllDirectories(U);
API U GetModuleHandleW(const uint16_t *);
API U LoadLibraryExW(const uint16_t *, U, U);
API U LoadLibraryW(const uint16_t *);
API U LoadLibraryA(const char *);
API int FreeLibrary(U);
API void *GetProcAddress(U, const char *);
API U GetLastError(void);
API __declspec(noreturn) void ExitProcess(U);

void mainCRTStartup(void) {
    if (GetModuleHandleW(L"plugin32.dll")) ExitProcess(1);
    U h = LoadLibraryExW(L"C:\\plugin32.dll", 0, 8);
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
    ExitProcess(FreeLibrary(h) ? 0 : 6);
}
#else
static U owner;
int __stdcall DllMain(U module, U reason, void *reserved) {
    (void)module;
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
