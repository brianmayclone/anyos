// SPDX-License-Identifier: MIT
// A directory lists "." and ".." first, then its names in alphabetical order.
// The size and time of a file are the same as if somebody asks for the file.
#include <stddef.h>
#include <stdint.h>
typedef uint32_t U;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U GetTempPathW(U, wchar_t *);
API U GetTempFileNameW(const wchar_t *, const wchar_t *, U, wchar_t *);
API uintptr_t CreateFileW(const wchar_t *, U, U, void *, U, U, uintptr_t);
API int CloseHandle(uintptr_t);
API int DeleteFileW(const wchar_t *);
API int CreateDirectoryW(const wchar_t *, void *);
API int RemoveDirectoryW(const wchar_t *);
API int SetCurrentDirectoryW(const wchar_t *);
API uintptr_t FindFirstFileW(const wchar_t *, void *);
API int FindNextFileW(uintptr_t, void *);
API int FindClose(uintptr_t);
API int GetFileAttributesExW(const wchar_t *, int, void *);

static struct { U fields[11]; wchar_t name[260], alternate[14]; } found;

static int same(const wchar_t *a, const wchar_t *b) {
    while (*a && *a == *b) a++, b++;
    return *a == *b;
}
static int lists(const wchar_t *pattern, const wchar_t *const *names, int count) {
    uintptr_t h = FindFirstFileW(pattern, &found);
    if (h == UINTPTR_MAX) return 0;
    int i = 0, ok = 1;
    do ok = i < count && same(found.name, names[i++]);
    while (ok && FindNextFileW(h, &found));
    return FindClose(h) && ok && i == count;
}

static int agrees(const wchar_t *pattern) {
    uintptr_t h = FindFirstFileW(pattern, &found);
    if (h == UINTPTR_MAX) return 0;
    int ok = 1;
    U file[9]; // WIN32_FILE_ATTRIBUTE_DATA
    do ok = GetFileAttributesExW(found.name, 0, file) && file[5] == found.fields[5] && file[6] == found.fields[6] &&
            file[7] == found.fields[7] && file[8] == found.fields[8];
    while (ok && FindNextFileW(h, &found));
    return FindClose(h) && ok;
}

void mainCRTStartup(void) {
    static const wchar_t *const all[] = {L".", L"..", L"alpha.txt", L"Beta", L"gamma.txt", L"Zeta.txt"};
    static const wchar_t *const some[] = {L"alpha.txt", L"gamma.txt", L"Zeta.txt"};
    static const wchar_t *const files[] = {L"Zeta.txt", L"gamma.txt", L"alpha.txt"};
    wchar_t dir[260], path[260];
    if (!GetTempPathW(260, dir) || !GetTempFileNameW(dir, L"lst", 0, path) || !DeleteFileW(path) ||
        !CreateDirectoryW(path, 0) || !SetCurrentDirectoryW(path)) ExitProcess(1);
    for (int i = 0; i < 3; ++i) {
        uintptr_t h = CreateFileW(files[i], 0x40000000u, 0, 0, 1, 0x80, 0);
        if (h == UINTPTR_MAX || !CloseHandle(h)) ExitProcess(2);
    }
    if (!CreateDirectoryW(L"Beta", 0)) ExitProcess(3);
    U result = 0;
    if (!lists(L"*.*", all, 6)) result = 10;
    else if (!lists(L"*", all, 6)) result = 11;
    else if (!lists(L"*.txt", some, 3)) result = 12;
    else if (!lists(L"Beta\\*", all, 2)) result = 13;
    else if (!agrees(L"*.txt")) result = 14;
    for (int i = 0; i < 3; ++i) DeleteFileW(files[i]);
    RemoveDirectoryW(L"Beta");
    SetCurrentDirectoryW(dir);
    if (!RemoveDirectoryW(path) && !result) result = 20;
    ExitProcess(result);
}
