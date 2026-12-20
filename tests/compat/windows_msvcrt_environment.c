// SPDX-License-Identifier: MIT
// Environment pointer identity and the independent recursive MSVCRT locks.
#include <stdint.h>
#include <stddef.h>
typedef uintptr_t H;
typedef uint32_t U;
#define API __declspec(dllimport)
API void ExitProcess(U);
API H CreateEventW(void *, int, int, const uint16_t *);
API int SetEvent(H);
API H CreateThread(void *, size_t, U (*)(void *), void *, U, U *);
API U WaitForSingleObject(H, U);
API int CloseHandle(H);
API char ***__p__environ(void);
API char *getenv(const char *);
API void _lock(int);
API void _unlock(int);

static U worker(void *arg) {
    _lock(9);
    SetEvent((H)arg);
    _unlock(9);
    _lock(8);
    _unlock(8);
    return 0;
}

void mainCRTStartup(void) {
    char key[] = "TEST_ENV=hello", empty[] = "EMPTY=";
    char *items[] = {key, empty, NULL};
    char ***slot = __p__environ();
    if (!slot || !*slot) ExitProcess(1);
    char **saved = *slot;
    *slot = items;
    if (getenv("test_ENV") != key + 9 || getenv("Empty") != empty + 6 ||
        getenv("TEST") || getenv("") || getenv("TEST_ENV=") || getenv("Missing"))
        ExitProcess(2);
    *slot = saved;
    _lock(8);
    _lock(8);
    H ready = CreateEventW(NULL, 1, 0, NULL);
    H child = CreateThread(NULL, 0, worker, (void *)ready, 0, NULL);
    if (!ready || !child || WaitForSingleObject(ready, 3000)) ExitProcess(3);
    _unlock(8);
    if (WaitForSingleObject(child, 60) != 258) ExitProcess(4);
    _unlock(8);
    if (WaitForSingleObject(child, 3000) || !CloseHandle(child) || !CloseHandle(ready))
        ExitProcess(5);
    ExitProcess(0);
}
