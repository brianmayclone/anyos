// SPDX-License-Identifier: MIT
// ReplaceFileW with a backup name, as LevelDB of a browser calls it.
#include <stdint.h>
#define API __declspec(dllimport)
typedef uint16_t W;
API void ExitProcess(unsigned);
API unsigned GetLastError(void);
API uintptr_t CreateFileW(const W *, unsigned, unsigned, void *, unsigned, unsigned, uintptr_t);
API int WriteFile(uintptr_t, const void *, unsigned, unsigned *, void *);
API int ReadFile(uintptr_t, void *, unsigned, unsigned *, void *);
API int CloseHandle(uintptr_t);
API int DeleteFileW(const W *);
API int ReplaceFileW(const W *, const W *, const W *, unsigned, void *, void *);
API unsigned GetFileAttributesW(const W *);

static const W to[] = L"C:\\Windows\\Temp\\wxe-replace-to.txt";
static const W from[] = L"C:\\Windows\\Temp\\wxe-replace-from.txt";
static const W kept[] = L"C:\\Windows\\Temp\\wxe-replace-kept.txt";

static int put(const W *name, char text) {
    unsigned n = 0;
    uintptr_t h = CreateFileW(name, 0x40000000, 0, 0, 2, 0x80, 0);
    return h != UINTPTR_MAX && WriteFile(h, &text, 1, &n, 0) && n == 1 && CloseHandle(h);
}
static int is(const W *name, char text) {
    char got = 0;
    unsigned n = 0;
    uintptr_t h = CreateFileW(name, 0x80000000, 7, 0, 3, 0, 0);
    return h != UINTPTR_MAX && ReadFile(h, &got, 1, &n, 0) && n == 1 && got == text && CloseHandle(h);
}
static int gone(const W *name) { return GetFileAttributesW(name) == ~0u && GetLastError() == 2; }

void mainCRTStartup(void) {
    DeleteFileW(kept);
    if (!put(to, 'a') || !put(from, 'b')) ExitProcess(1);
    // The backup does not exist yet.
    if (!ReplaceFileW(to, from, kept, 2, 0, 0)) ExitProcess(2);
    if (!is(to, 'b') || !is(kept, 'a') || !gone(from)) ExitProcess(3);
    // An existing backup is replaced.
    if (!put(from, 'c') || !ReplaceFileW(to, from, kept, 2, 0, 0)) ExitProcess(4);
    if (!is(to, 'c') || !is(kept, 'b') || !gone(from)) ExitProcess(5);
    // Without a replacement nothing changes.
    if (ReplaceFileW(to, from, kept, 2, 0, 0) || GetLastError() != 2) ExitProcess(6);
    if (!put(from, 'd') || ReplaceFileW(to, from, to, 2, 0, 0) || GetLastError() != 87) ExitProcess(7);
    // A backup that somebody holds without sharing its deletion stops the call.
    uintptr_t h = CreateFileW(kept, 0x80000000, 1, 0, 3, 0, 0);
    if (h == UINTPTR_MAX || ReplaceFileW(to, from, kept, 2, 0, 0)) ExitProcess(8);
    if (!CloseHandle(h) || !is(to, 'c') || !is(kept, 'b') || !is(from, 'd')) ExitProcess(9);
    if (!DeleteFileW(to) || ReplaceFileW(to, from, kept, 2, 0, 0) || GetLastError() != 2) ExitProcess(10);
    if (!DeleteFileW(from) || !DeleteFileW(kept)) ExitProcess(11);
    ExitProcess(0);
}
