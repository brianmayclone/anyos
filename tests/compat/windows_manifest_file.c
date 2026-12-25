// SPDX-License-Identifier: MIT
// A DLL that the program's own manifest names loads from the program's folder,
// also when SetDefaultDllDirectories leaves that folder out.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U GetLastError(void);
API int SetDefaultDllDirectories(U);
API void *LoadLibraryW(const wchar_t *);
API void *GetProcAddress(void *, const char *);

void mainCRTStartup(void) {
    if (!SetDefaultDllDirectories(0x800)) ExitProcess(1); // System32 only
    if (LoadLibraryW(L"wxe-manifest-other.dll") || GetLastError() != 126) ExitProcess(2);
    void *named = LoadLibraryW(L"wxe-manifest-named.dll");
    if (!named) ExitProcess(3);
    int(__stdcall *answer)(void) = (int(__stdcall *)(void))GetProcAddress(named, "answer");
    ExitProcess(answer && answer() == 42 ? 0 : 4);
}
