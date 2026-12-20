// SPDX-License-Identifier: MIT
#pragma once
API Handle OpenThread(U, int, U);
API Handle CreateThread(void *, size_t, U (__stdcall *)(void *), void *, U, U *);
API U GetCurrentThreadId(void);
API U ResumeThread(Handle);
API int GetExitCodeThread(Handle, U *);
API int GetThreadPriority(Handle);
API int SetThreadPriority(Handle, int);
API U WaitForSingleObject(Handle, U);
API U GetShortPathNameA(const char *, char *, U);
API U GetShortPathNameW(const W *, W *, U);
#ifdef _WIN64
API int DuplicateHandle(Handle, Handle, Handle, Handle *, U, int, U);
#endif

static U __stdcall opened_worker(void *arg) {
    return arg ? 77 : 0;
}

static int test_thread_open(void) {
    U tid = GetCurrentThreadId(), code;
    Handle self = OpenThread(0x800, 0, tid);
    if (!self || !GetExitCodeThread(self, &code) || code != 259 ||
        SetThreadPriority(self, 0) || GetLastError() != 5 || !CloseHandle(self))
        return 218;
    if (OpenThread(0x800, 0, 0) || GetLastError() != 87 ||
        OpenThread(0x800, 1, tid) || GetLastError() != 50 ||
        OpenThread(0x08, 0, tid) || GetLastError() != 50 ||
        OpenThread(0x10, 0, tid) || GetLastError() != 50 ||
        OpenThread(0x00800000, 0, tid) || GetLastError() != 87)
        return 219;
    Handle original = CreateThread(NULL, 0, opened_worker, &tid, 4, &tid);
    if (!original || !tid)
        return 220;
    Handle query = OpenThread(0x40, 0, tid);
    Handle wait = OpenThread(0x100000, 0, tid);
    Handle resume = OpenThread(0x2, 0, tid);
    if (!query || !wait || !resume || !CloseHandle(original))
        return 221;
    if (ResumeThread(query) != UINT32_MAX || GetLastError() != 5 ||
        WaitForSingleObject(query, 0) != UINT32_MAX || GetLastError() != 5 ||
        GetExitCodeThread(wait, &code) || GetLastError() != 5 ||
        GetThreadPriority(resume) != 0x7fffffff || GetLastError() != 5 ||
        !GetExitCodeThread(query, &code) || code != 259 || WaitForSingleObject(wait, 0) != 258)
        return 222;
#ifdef _WIN64
    Handle reduced = 0;
    if (DuplicateHandle(UINTPTR_MAX, query, UINTPTR_MAX, &reduced, 2, 0, 0) || GetLastError() != 5 ||
        !DuplicateHandle(UINTPTR_MAX, query, UINTPTR_MAX, &reduced, 0x800, 0, 0) ||
        !GetExitCodeThread(reduced, &code) || !CloseHandle(reduced))
        return 223;
#endif
    if (ResumeThread(resume) != 1 || WaitForSingleObject(wait, 5000) ||
        !GetExitCodeThread(query, &code) || code != 77 ||
        !CloseHandle(resume) || !CloseHandle(query) || !CloseHandle(wait) || OpenThread(0x800, 0, tid))
        return 224;
    return 0;
}

static int test_short_paths(void) {
    static const char name[] = "C:/Users/Default/odt/checkcrypt.exe";
    static const W wide[] = L"C:/Users/Default/odt/checkcrypt.exe";
    char a[sizeof name];
    W w[sizeof name];
    if (GetShortPathNameA(name, NULL, 0) != sizeof name || GetShortPathNameW(wide, NULL, 0) != sizeof name ||
        GetShortPathNameA(name, a, sizeof name - 1) != sizeof name ||
        GetShortPathNameA(name, a, sizeof name) != sizeof name - 1 ||
        GetShortPathNameW(wide, w, sizeof name) != sizeof name - 1 ||
        GetShortPathNameA(a, a, sizeof name) != sizeof name - 1 ||
        GetShortPathNameW(w, w, sizeof name) != sizeof name - 1)
        return 225;
    for (U i = 0; i < sizeof name; i++)
        if (a[i] != name[i] || w[i] != wide[i])
            return 226;
    if (GetShortPathNameA("C:/Users/Default/odt/a-missing-file", NULL, 0) ||
        GetShortPathNameW(NULL, w, sizeof name) || GetLastError() != 87)
        return 227;
    return 0;
}
