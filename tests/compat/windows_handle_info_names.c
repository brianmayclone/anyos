// SPDX-License-Identifier: MIT
// Compare lookup spellings and exercise the handle-based APIs on a new file.
#include <stdint.h>
typedef uintptr_t H;
typedef unsigned U;
#define API __declspec(dllimport) __stdcall
H API GetModuleHandleW(const unsigned short *);
H API GetProcAddress(H, const char *);
U API GetLastError(void);
void API SetLastError(U);
H API CreateFileW(const unsigned short *, U, U, void *, U, U, H);
int API CloseHandle(H);
int API DeleteFileW(const unsigned short *);
void API ExitProcess(U);
typedef int (__stdcall *Query)(H, U, void *, U);
typedef int (__stdcall *Set)(H, U, const void *, U);

static U resize(H f, Query query, Set set, int64_t size) {
    struct {
        int64_t allocation, end;
        U links;
        unsigned char pending, directory, padding[2];
    } info;
    _Static_assert(sizeof info == 24, "FILE_STANDARD_INFO");
    if (!set(f, 6, &size, sizeof size)) return 1; // FileEndOfFileInfo
    if (!query(f, 1, &info, sizeof info)) return 2; // FileStandardInfo
    if (info.end != size || info.directory) return 3;
    return 0;
}

void mainCRTStartup(void) {
    H dll = GetModuleHandleW(L"kernel32.dll");
    if (!dll) ExitProcess(1);
    Query query = (Query)GetProcAddress(dll, "GetFileInformationByHandleEx");
    Set set = (Set)GetProcAddress(dll, "SetFileInformationByHandle");
    if (!query || !set) ExitProcess(2);
    SetLastError(701);
    if (GetProcAddress(dll, "GetFileInformationByHandleExW") || GetLastError() != 127) ExitProcess(3);
    SetLastError(702);
    if (GetProcAddress(dll, "SetFileInformationByHandleW") || GetLastError() != 127) ExitProcess(4);
    static const unsigned short path[] = L"C:\\Users\\Public\\handle-info-test.tmp";
    H f = CreateFileW(path, 0xc0000000, 0, 0, 1, 0x80, 0); // CREATE_NEW
    if (f == UINTPTR_MAX) ExitProcess(5);
    U result = resize(f, query, set, 513);
    if (result) result += 10;
    else {
        result = resize(f, query, set, 7);
        if (result) result += 20;
    }
    int closed = CloseHandle(f);
    int deleted = DeleteFileW(path);
    ExitProcess(!closed ? 6 : !deleted ? 7 : result);
}
