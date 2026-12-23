// SPDX-License-Identifier: MIT
// Stage the output tree on drive C, keeping provider and dependency together.
#include <stdint.h>
#define IMPORT __declspec(dllimport)

#ifdef PROVIDER
IMPORT unsigned dependency_ready(void);
__declspec(dllexport) unsigned provider_ready(void) { return dependency_ready(); }
int attach(void *module, unsigned reason, void *reserved) {
    return reason != 1 || (module && !reserved && dependency_ready());
}
#else
IMPORT uintptr_t GetModuleHandleA(const char *);
IMPORT void *GetProcAddress(uintptr_t, const char *);
IMPORT uintptr_t LoadLibraryA(const char *);
IMPORT __declspec(noreturn) void ExitProcess(unsigned);
void mainCRTStartup(void) {
    int (*select)(const char *) = GetProcAddress(GetModuleHandleA("kernel32.dll"), "SetDllDirectoryA");
    if (!select || LoadLibraryA("provider.dll") || !select("bin64")) ExitProcess(1);
    uintptr_t provider = LoadLibraryA("provider.dll");
    if (!provider || !select(0)) ExitProcess(2);
    unsigned (*ready)(void) = GetProcAddress(provider, "provider_ready");
    if (!ready || !ready() || !GetModuleHandleA("sibling.dll")) ExitProcess(3);
    // The choice of the process decides where a bare name is looked for.
    uintptr_t kernel = GetModuleHandleA("kernel32.dll");
    int (*defaults)(unsigned) = GetProcAddress(kernel, "SetDefaultDllDirectories");
    void *(*add)(const unsigned short *) = GetProcAddress(kernel, "AddDllDirectory");
    int (*drop)(void *) = GetProcAddress(kernel, "RemoveDllDirectory");
    unsigned (*error)(void) = GetProcAddress(kernel, "GetLastError");
    unsigned (*full)(const unsigned short *, unsigned, unsigned short *, unsigned short **) =
        GetProcAddress(kernel, "GetFullPathNameW");
    if (!defaults || !add || !drop || !error || !full) ExitProcess(4);
    if (defaults(0) || error() != 87 || defaults(0x100) || error() != 87) ExitProcess(5);
    if (!defaults(0xc00) || LoadLibraryA("beside.dll") || error() != 126 || LoadLibraryA("extra.dll")) ExitProcess(6);
    unsigned short path[260];
    if (add(L"bin64") || error() != 87 || !full(L"extra", 260, path, 0)) ExitProcess(7);
    void *cookie = add(path);
    if (!cookie || !LoadLibraryA("extra.dll") || !drop(cookie) || drop(cookie)) ExitProcess(8);
    if (!defaults(0x1000) || !LoadLibraryA("beside.dll") || !LoadLibraryA("version.dll")) ExitProcess(9);
    // Rules that a sandbox sets for the rest of the process
    int (*rule)(int, const unsigned *, uintptr_t) = GetProcAddress(kernel, "SetProcessMitigationPolicy");
    int (*ruled)(uintptr_t, int, unsigned *, uintptr_t) = GetProcAddress(kernel, "GetProcessMitigationPolicy");
    char *(*alloc)(void *, uintptr_t, unsigned, unsigned) = GetProcAddress(kernel, "VirtualAlloc");
    int (*protect)(void *, uintptr_t, unsigned, unsigned *) = GetProcAddress(kernel, "VirtualProtect");
    unsigned one = 1, none = 0, many = 3, state = 9;
    if (!rule || !ruled || !alloc || !protect) ExitProcess(10);
    if (rule(8, &many, 4) || error() != 50 || !ruled(-1, 8, &state, 4) || state) ExitProcess(11);
    if (!rule(8, &one, 4) || !ruled(-1, 8, &state, 4) || state != 1 || rule(8, &none, 4) || error() != 5) ExitProcess(12);
    if (LoadLibraryA("unsigned.dll") || error() != 577 || LoadLibraryA("C:\\game\\unsigned.dll") || error() != 577) ExitProcess(13);
    if (!LoadLibraryA("beside.dll") || !LoadLibraryA("dbghelp.dll")) ExitProcess(14);
    char *code = alloc(0, 4096, 0x3000, 0x40);
    if (!code || !rule(2, &one, 4) || alloc(0, 4096, 0x3000, 0x40) || error() != 1655) ExitProcess(15);
    char *data = alloc(0, 4096, 0x3000, 4);
    if (!data || protect(data, 4096, 0x20, &state) || error() != 1655 || !protect(data, 4096, 2, &state)) ExitProcess(16);
    ExitProcess(0);
}
#endif
