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

unsigned long long trace_clock(void)
{
    LARGE_INTEGER now, second;
    QueryPerformanceCounter(&now);
    QueryPerformanceFrequency(&second);
    return now.QuadPart / second.QuadPart * 1000000 + now.QuadPart % second.QuadPart * 1000000 / second.QuadPart;
}

/* One request for memory: microseconds at its begin, bytes, type of memory, what it asks for
 * (1 export, 2 import, 4 for one picture only, 8 others), and its VkResult. All together every
 * five seconds, and the first failures one by one. */
void trace_memory(unsigned long long begun, unsigned long long size, unsigned type, unsigned kinds, int result)
{
    static LONG named;
    static SRWLOCK lock = SRWLOCK_INIT;
    static unsigned long long since, spent, longest, bytes;
    static unsigned count, failed;
    const unsigned long long now = trace_clock(), took = now - begun;
    if (result && InterlockedIncrement(&named) <= 12)
        fprintf(stderr, "graphics memory: worker=%lu refused bytes=%llu type=%u kinds=%u result=%d\n",
                (unsigned long)GetCurrentProcessId(), size, type, kinds, result);
    AcquireSRWLockExclusive(&lock);
    if (!since) since = now;
    ++count, failed += result != 0, spent += took, bytes += size;
    if (took > longest) longest = took;
    if (now - since >= 5000000) {
        fprintf(stderr, "graphics memory: worker=%lu requests=%u failed=%u MiB=%llu us=%llu longest=%llu in ms=%llu\n",
                (unsigned long)GetCurrentProcessId(), count, failed, bytes >> 20, spent, longest, (now - since) / 1000);
        since = now, count = failed = 0, spent = longest = bytes = 0;
    }
    ReleaseSRWLockExclusive(&lock);
    fflush(stderr);
}
