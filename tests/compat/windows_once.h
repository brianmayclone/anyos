// SPDX-License-Identifier: MIT
#pragma once
typedef int (__stdcall *OnceInit)(void **, void *, void **);
__declspec(dllimport) int __stdcall InitOnceExecuteOnce(void **, OnceInit, void *, void **);

static int __stdcall once_callback(void **once, void *arg, void **context) {
    unsigned *calls = arg;
    if (!once || !context || !arg)
        return 0;
    ++*calls;
    *context = *calls == 2 ? (void *)3 : arg;
    if (*calls == 1) {
        SetLastError(321);
        return 0;
    }
    return 1;
}

static int test_once_callback(void) {
    unsigned calls = 0;
    void *state = 0, *value = 0;
    return !InitOnceExecuteOnce(&state, once_callback, &calls, &value) && GetLastError() == 321 &&
           !state && !InitOnceExecuteOnce(&state, once_callback, &calls, 0) && GetLastError() == 87 &&
           !state && InitOnceExecuteOnce(&state, once_callback, &calls, 0) &&
           InitOnceExecuteOnce(&state, once_callback, &calls, &value) && value == &calls && calls == 3;
}
