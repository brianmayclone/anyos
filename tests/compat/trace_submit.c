/* SPDX-License-Identifier: MIT
 * Diagnostic service build only. A worker serves one instance. Record the module
 * of the first successful nonempty submit, not the loader or a spare worker. */
#include <windows.h>
#include <stdio.h>
#include <string.h>

void trace_submit(const void *entry)
{
    static LONG reported;
    if (InterlockedExchange(&reported, 1))
        return;
    HMODULE module;
    char path[MAX_PATH];
    DWORD flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    DWORD length = GetModuleHandleExA(flags, (LPCSTR)entry, &module)
                 ? GetModuleFileNameA(module, path, sizeof path) : 0;
    const char *name = "unknown";
    if (length && length < sizeof path) {
        name = path;
        for (const char *p = path; *p; ++p)
            if (*p == '\\' || *p == '/') name = p + 1;
    }
    fprintf(stderr, "graphics submit: worker=%lu module=%s\n", (unsigned long)GetCurrentProcessId(), name);
    fflush(stderr);
}
