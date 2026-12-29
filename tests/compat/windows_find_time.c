// SPDX-License-Identifier: MIT
// Build with either MinGW target, -Os -static. Exit 0 requires the same
// three timestamps from a reopened handle, attributes and both searches.
#include <windows.h>
#include <stdio.h>
#include <wchar.h>

typedef struct {
    FILETIME created, accessed, written;
} Times;

static int search(const WCHAR *pattern, const WCHAR *name, Times *result) {
    WIN32_FIND_DATAW data;
    HANDLE h = FindFirstFileW(pattern, &data);
    if (h == INVALID_HANDLE_VALUE) return 0;
    int found = 0;
    do {
        if (!_wcsicmp(data.cFileName, name)) {
            *result = (Times){data.ftCreationTime, data.ftLastAccessTime, data.ftLastWriteTime};
            found = data.nFileSizeHigh == 0 && data.nFileSizeLow == 1;
            break;
        }
    } while (FindNextFileW(h, &data));
    return FindClose(h) && found;
}

static int check(WCHAR *path) {
    SYSTEMTIME date = {.wYear = 2024, .wMonth = 2, .wDay = 29, .wHour = 12, .wMinute = 34, .wSecond = 56};
    FILETIME expected, access;
    Times reopened, exact, wildcard;
    if (!SystemTimeToFileTime(&date, &expected)) return 2;
    date.wDay = 28;
    if (!SystemTimeToFileTime(&date, &access)) return 2;
    HANDLE h = CreateFileW(path, GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) return 3;
    DWORD size;
    int ok = WriteFile(h, "x", 1, &size, NULL) && size == 1 && SetFileTime(h, NULL, &access, &expected);
    if (!CloseHandle(h) || !ok) return 4;
    h = CreateFileW(path, GENERIC_READ, 0, NULL, OPEN_EXISTING, 0, NULL);
    if (h == INVALID_HANDLE_VALUE) return 5;
    ok = GetFileTime(h, &reopened.created, &reopened.accessed, &reopened.written);
    if (!CloseHandle(h) || !ok) return 6;
    WIN32_FILE_ATTRIBUTE_DATA attr;
    if (!GetFileAttributesExW(path, GetFileExInfoStandard, &attr)) return 7;
    const WCHAR *base = wcsrchr(path, L'\\');
    if (!base || !search(path, base + 1, &exact)) return 8;
    WCHAR pattern[MAX_PATH];
    size_t prefix = base + 1 - path;
    if (prefix + 2 > MAX_PATH) return 9;
    wmemcpy(pattern, path, prefix);
    pattern[prefix] = L'*';
    pattern[prefix + 1] = 0;
    if (!search(pattern, base + 1, &wildcard)) return 10;

    Times values[] = {reopened, {attr.ftCreationTime, attr.ftLastAccessTime, attr.ftLastWriteTime}, exact, wildcard};
    int failed = 0;
    for (unsigned i = 0; i < 4; ++i) {
        Times t = values[i];
        char line[96];
        sprintf(line, "FindTime %u %08lx%08lx %08lx%08lx %08lx%08lx\n", i,
                t.created.dwHighDateTime, t.created.dwLowDateTime,
                t.accessed.dwHighDateTime, t.accessed.dwLowDateTime,
                t.written.dwHighDateTime, t.written.dwLowDateTime);
        OutputDebugStringA(line);
        if (CompareFileTime(&expected, &t.written)) failed |= 16;
        if (CompareFileTime(&access, &t.accessed)) failed |= 32;
        // Creation time is not set by the probe. Compare with the reopened file.
        if (CompareFileTime(&reopened.created, &t.created)) failed |= 64;
    }
    return failed;
}

int main(void) {
    WCHAR dir[MAX_PATH], path[MAX_PATH];
    DWORD n = GetTempPathW(MAX_PATH, dir);
    if (!n || n > MAX_PATH - 14 || !GetTempFileNameW(dir, L"FTM", 0, path)) return 1;
    int rc = check(path);
    return DeleteFileW(path) ? rc : 11;
}
