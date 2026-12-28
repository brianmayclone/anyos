// SPDX-License-Identifier: MIT
// Native ARM64 file round trip. Every scratch name comes from the guest.
typedef unsigned U32;
typedef unsigned short W;
typedef unsigned long long Handle;
typedef struct { U32 lo, hi; } Time;
#define IMPORT __declspec(dllimport)
IMPORT U32 GetSystemDirectoryW(W *, U32);
IMPORT U32 GetWindowsDirectoryA(char *, U32);
IMPORT U32 GetCurrentDirectoryA(U32, char *);
IMPORT U32 GetLogicalDriveStringsW(U32, W *);
IMPORT U32 GetLogicalDriveStringsA(U32, char *);
IMPORT U32 GetTempPathW(U32, W *);
IMPORT U32 GetTempFileNameW(const W *, const W *, U32, W *);
IMPORT Handle CreateFileW(const W *, U32, U32, void *, U32, U32, Handle);
IMPORT int WriteFile(Handle, const void *, U32, U32 *, void *);
IMPORT int ReadFile(Handle, void *, U32, U32 *, void *);
IMPORT int CloseHandle(Handle);
IMPORT U32 GetCompressedFileSizeW(const W *, U32 *);
IMPORT Handle FindFirstStreamW(const W *, int, void *, U32);
IMPORT int FindNextStreamW(Handle, void *);
IMPORT int FindClose(Handle);
IMPORT U32 GetLastError(void);
IMPORT int DeleteFileW(const W *);
IMPORT int CopyFileW(const W *, const W *, int);
IMPORT int MoveFileW(const W *, const W *);
IMPORT int GetFileTime(Handle, Time *, Time *, Time *);
IMPORT int CompareFileTime(const Time *, const Time *);
IMPORT __declspec(noreturn) void ExitProcess(U32);

static W source[260], dest[260], temp[260];

static U32 test(void) {
    char text[260];
    static const W system[] = L"C:\\Windows\\System32";
    if (GetSystemDirectoryW(0, 0) != sizeof system / 2 ||
        GetSystemDirectoryW(temp, 260) != sizeof system / 2 - 1) return 61;
    for (U32 i = 0; i < sizeof system / 2; ++i) if (temp[i] != system[i]) return 62;
    if (GetWindowsDirectoryA(text, 260) != 10 || text[0] != 'C' || text[10]) return 63;
    U32 n = GetCurrentDirectoryA(260, text);
    if (!n || n >= 260 || text[n] || GetCurrentDirectoryA(0, 0) != n + 1) return 64;
    n = GetLogicalDriveStringsA(260, text);
    if (!n || n >= 260 || n != GetLogicalDriveStringsW(260, temp) ||
        text[n] || temp[n] || text[n - 1]) return 65;
    for (U32 i = 0; i < n; ++i) if (temp[i] != text[i]) return 66;

    n = GetTempPathW(260, temp);
    if (!n || n >= 260 || !GetTempFileNameW(temp, L"src", 0, source)) return 67;
    Handle file = CreateFileW(source, 0x40000000, 0, 0, 3, 0x80, 0);
    if (file == ~0ULL) return 68;
    U32 value = 0x5ca74231, got = 0;
    int ok = WriteFile(file, &value, sizeof value, &got, 0);
    if (!CloseHandle(file) || !ok || got != sizeof value) return 69;
    U32 high = 1;
    if (GetCompressedFileSizeW(source, &high) != 4 || high) return 76;
    struct { U32 lo, hi; W name[296]; } entry;
    Handle stream = FindFirstStreamW(source, 0, &entry, 0);
    if (stream == ~0ULL || entry.lo != 4 || entry.hi || entry.name[2] != '$') return 77;
    if (FindNextStreamW(stream, &entry) || GetLastError() != 38 || !FindClose(stream)) return 78;
    if (!GetTempFileNameW(temp, L"dst", 0, dest)) return 70;
    if (CopyFileW(source, dest, 1)) return 71;
    if (!CopyFileW(source, dest, 0)) return 72;
    if (!DeleteFileW(source) || !MoveFileW(dest, source)) return 73;
    dest[0] = 0;
    file = CreateFileW(source, 0x80000000, 1, 0, 3, 0x80, 0);
    if (file == ~0ULL) return 74;
    Time written;
    U32 read = 0;
    ok = GetFileTime(file, 0, 0, &written) && !CompareFileTime(&written, &written) &&
         ReadFile(file, &read, sizeof read, &got, 0);
    if (!CloseHandle(file) || !ok || got != sizeof read || read != value) return 75;
    return 42;
}

void mainCRTStartup(void) {
    U32 code = test();
    if (source[0] && !DeleteFileW(source) && code == 42) code = 76;
    if (dest[0]) DeleteFileW(dest);
    ExitProcess(code);
}
