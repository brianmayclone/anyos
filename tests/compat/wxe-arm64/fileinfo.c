// SPDX-License-Identifier: MIT
// NtQueryInformationFile must agree with what Win32 says about the same file.
typedef unsigned U32;
typedef unsigned short W;
typedef unsigned long long U64;
#define IMPORT __declspec(dllimport)
IMPORT U32 GetTempPathW(U32, W *);
IMPORT U32 GetTempFileNameW(const W *, const W *, U32, W *);
IMPORT U64 CreateFileW(const W *, U32, U32, void *, U32, U32, U64);
IMPORT int WriteFile(U64, const void *, U32, U32 *, void *);
IMPORT int FlushFileBuffers(U64);
IMPORT int CloseHandle(U64);
IMPORT int DeleteFileW(const W *);
IMPORT int GetFileInformationByHandle(U64, U32 *);
IMPORT U32 NtQueryInformationFile(U64, U64 *, void *, U32, U32);
IMPORT __declspec(noreturn) void ExitProcess(U32);

enum { FAILED = 0xc0000000u, OVERFLOW = 0x80000005u, MISMATCH = 0xc0000004u, NO_CLASS = 0xc0000003u, NO_HANDLE = 0xc0000008u };
enum { READ_WRITE = 0xc0000000u, OPEN = 3, FOLDERS = 0x02000000 };

static W folder[260], name[260];
static union { U32 word[600]; U64 wide[300]; W text[1200]; } all;

static int same(const W *a, const W *b, U32 units) {
    for (U32 i = 0; i < units; ++i) if (a[i] != b[i]) return 0;
    return 1;
}

static U32 file_test(U64 file) {
    U64 io[2] = {9, 9}, part[8];
    U32 info[13], units = 0, done;
    // The number of a file changes when its first data reaches the disk.
    if (!WriteFile(file, "12345", 5, &done, 0) || !FlushFileBuffers(file) || !GetFileInformationByHandle(file, info)) return 51;
    while (name[2 + units]) ++units; // without C:
    U32 whole = 100 + 2 * units;
    if (NtQueryInformationFile(file, io, &all, sizeof all, 18) || io[0] || io[1] != whole) return 52;
    if (all.word[8] != info[0] || all.word[0] != info[1] || all.word[4] != info[5]) return 53;
    if (all.wide[6] != 5 || all.wide[5] < 5 || all.word[14] != 1 || all.word[15] & 0xffff) return 54;
    if (all.word[16] != info[12] || !all.word[16]) return 55;
    if (all.word[18] || all.wide[10] != 5 || all.word[22] != 0x20 || all.word[23]) return 56;
    if (all.word[24] != 2 * units || !same(all.text + 50, name + 2, units)) return 57;

    // The record of libuv has room for two units of the name.
    U64 cut[14] = {0};
    cut[13] = 0x1234;
    if (NtQueryInformationFile(file, io, cut, 104, 18) != OVERFLOW || (U32)io[0] != OVERFLOW || io[1] != 104) return 58;
    if (cut[13] != 0x1234 || cut[8] != all.wide[8] || (U32)cut[12] != 2 * units) return 59;
    if (NtQueryInformationFile(file, io, cut, 103, 18) != MISMATCH) return 60;

    if (NtQueryInformationFile(file, io, part, 8, 6) || part[0] != all.wide[8] || io[1] != 8) return 61;
    if (NtQueryInformationFile(file, io, part, 7, 6) != MISMATCH) return 62;
    if (NtQueryInformationFile(file, io, part, 40, 4) || (U32)part[4] != info[0] || io[1] != 40) return 63;
    if (NtQueryInformationFile(file, io, part, 24, 5) || part[1] != 5 || io[1] != 24) return 64;
    if (NtQueryInformationFile(file, io, part, 56, 34) || part[5] != 5 || (U32)part[6] != info[0]) return 65;
    if (NtQueryInformationFile(file, io, part, 8, 35) || (U32)part[0] != info[0] || part[0] >> 32) return 66;
    if (NtQueryInformationFile(file, io, part, 64, 999) != NO_CLASS) return 67;
    return 42;
}

static U32 folder_test(void) {
    U64 io[2], handle = CreateFileW(folder, 0x80000000u, 7, 0, OPEN, FOLDERS, 0);
    if (handle == ~0ull) return 70;
    U32 status = NtQueryInformationFile(handle, io, &all, sizeof all, 18);
    CloseHandle(handle);
    return status ? 71 : all.word[15] >> 8 & 1 && all.word[8] & 0x10 ? 42 : 72;
}

void mainCRTStartup(void) {
    U64 io[2];
    U32 n = GetTempPathW(260, folder), code = 50;
    if (n && n < 260 && GetTempFileNameW(folder, L"inf", 0, name)) {
        U64 file = CreateFileW(name, READ_WRITE, 0, 0, OPEN, 0x80, 0);
        if (file != ~0ull) {
            code = file_test(file);
            CloseHandle(file);
        }
        if (!DeleteFileW(name) && code == 42) code = 68;
    }
    if (code == 42) code = folder_test();
    if (code == 42 && NtQueryInformationFile(0x7ffffff0, io, &all, sizeof all, 18) < FAILED) code = 73;
    if (code == 42 && NtQueryInformationFile(0x7ffffff0, io, &all, 8, 6) != NO_HANDLE) code = 74;
    ExitProcess(code);
}
