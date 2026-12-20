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
    ExitProcess(0);
}
#endif
