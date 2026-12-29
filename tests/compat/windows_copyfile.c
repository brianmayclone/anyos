// SPDX-License-Identifier: MIT
// Run the shared copy regression without requiring the full runtime suite.
#include <stdint.h>
#include <stddef.h>

#define API __declspec(dllimport) __stdcall
API void ExitProcess(unsigned);
API unsigned GetLastError(void);
API uintptr_t GetModuleHandleA(const char *);
API void *GetProcAddress(uintptr_t, const char *);
API int CloseHandle(uintptr_t);
API int FindClose(uintptr_t);
#undef API

#include "windows_copyfile.h"

void mainCRTStartup(void) {
    ExitProcess(test_copy_file());
}
