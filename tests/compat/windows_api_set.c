// SPDX-License-Identifier: MIT
// API set and extension contracts without a file of their own resolve to their host.
#include <stddef.h>
#include <stdint.h>
#define API(type) __declspec(dllimport) type
typedef uintptr_t H;
API(void) ExitProcess(unsigned);
API(H) LoadLibraryA(const char *);
API(H) GetModuleHandleA(const char *);
API(void *) GetProcAddress(H, const char *);
API(int) FreeLibrary(H);
API(unsigned) GetLastError(void);
// Imported through contracts: one without a file, one whose file lacks the name.
API(int) AreFileApisANSI(void);
API(int) FlushFileBuffers(H);
void mainCRTStartup(void) {
    H kernel = GetModuleHandleA("kernel32.dll");
    if (!AreFileApisANSI()) ExitProcess(1);
    if (FlushFileBuffers(0) || GetLastError() != 6) ExitProcess(2);
    H pipe = LoadLibraryA("api-ms-win-core-namedpipe-l1-2-1.dll");
    if (!pipe || pipe != kernel) ExitProcess(3);
    if (GetModuleHandleA("API-MS-Win-Core-NamedPipe-L1-2-1") != kernel) ExitProcess(4);
    if (!GetProcAddress(pipe, "CreateNamedPipeW") || !FreeLibrary(pipe)) ExitProcess(5);
    H file = LoadLibraryA("api-ms-win-core-file-l1-1-0.dll");
    if (!file || GetProcAddress(file, "FlushFileBuffers") != GetProcAddress(kernel, "FlushFileBuffers")) ExitProcess(6);
    if (GetProcAddress(file, "NoSuchFunction") || GetLastError() != 127) ExitProcess(7);
    if (LoadLibraryA("api-ms-win-nosuchfamily-l1-1-0.dll") || GetLastError() != 126) ExitProcess(8);
    if (LoadLibraryA("api-ms-win-core-file.dll")) ExitProcess(9);
    // Extension contracts: programs find out from a missing one what is not there.
    H access = LoadLibraryA("ext-ms-win-uiacore-l1-1-1.dll");
    if (!access || access != LoadLibraryA("uiautomationcore.dll") || !GetProcAddress(access, "UiaClientsAreListening"))
        ExitProcess(10);
    if (LoadLibraryA("ext-ms-win-nosuchfamily-l1-1-0.dll") || GetLastError() != 126) ExitProcess(11);
    ExitProcess(0);
}
