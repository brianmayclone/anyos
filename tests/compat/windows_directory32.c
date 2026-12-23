// SPDX-License-Identifier: MIT
// Run once in a fresh WXE profile as native root. Inspect the results with
// anyOS stat: acl601, its child and file must be 0xF11, private601,
// sddl601, sddl601/copy and later601 0xF00, open601 and sddl601/open 0xF11.
#include <stdint.h>
typedef uint32_t U;
#define API __declspec(dllimport) __stdcall
API U GetLastError(void);
API __declspec(noreturn) void ExitProcess(U);
API void InitCommonControls(void);
API int CreateDirectoryW(const uint16_t *, const U *);
API U GetFileAttributesW(const uint16_t *);
API U CreateFileW(const uint16_t *, U, U, void *, U, U, U);
API int CloseHandle(U);
API int InitializeSecurityDescriptor(void *, U);
API int SetSecurityDescriptorDacl(void *, int, void *, int);
API int SetSecurityDescriptorOwner(void *, void *, int);
API int ConvertStringSecurityDescriptorToSecurityDescriptorW(const uint16_t *, U, void **, U *);
API U SetNamedSecurityInfoW(const uint16_t *, U, U, const void *, const void *, void *, const void *);
API U GetSystemWow64DirectoryW(uint16_t *, U);
API int DecryptFileW(const uint16_t *, U);
API int CopyFileExW(const uint16_t *, const uint16_t *, void *, void *, int *, U);

API int CreateDirectoryA(const char *, const U *);
API int SetCurrentDirectoryA(const char *);
API int RemoveDirectoryA(const char *);
API int DeleteFileA(const char *);
API int GetDiskFreeSpaceExA(const char *, uint64_t *, uint64_t *, uint64_t *);

void mainCRTStartup(void) {
    uint64_t total, available, remaining;
    if (!GetDiskFreeSpaceExA("C:\\", &available, &total, &remaining) ||
        !total || available > remaining || remaining > total ||
        !GetDiskFreeSpaceExA(0, 0, &total, 0) || !total)
        ExitProcess(7);
    if (!CreateDirectoryA("trial1989", 0) || !SetCurrentDirectoryA("trial1989"))
        ExitProcess(8);
    U temp = CreateFileW(L"t\u00e9st.tmp", 0x40000000, 0, 0, 1, 0, 0);
    if (temp == UINT32_MAX || !CloseHandle(temp) || !DeleteFileA("t\xc3\xa9st.tmp") ||
        DeleteFileA("t\xc3\xa9st.tmp") || GetFileAttributesW(L"t\u00e9st.tmp") != UINT32_MAX)
        ExitProcess(9);
    if (!SetCurrentDirectoryA("..") || !RemoveDirectoryA("trial1989"))
        ExitProcess(10);

    // All grants inherit to files and directories.
    U acl[] = {
        0x00480002, 3,
        0x180300, 0x1f01ff, 0x201, 0x05000000, 32, 544,
        0x140300, 0x1f01ff, 0x101, 0x05000000, 18,
        0x140300, 0xa0000000, 0x101, 0x01000000, 0
    };
    U sd[5], attrs[] = {12, (U)sd, 0};
    if (!InitializeSecurityDescriptor(sd, 1) || !SetSecurityDescriptorDacl(sd, 1, acl, 0))
        ExitProcess(1);
    // Everyone cannot be the native root owner.
    if (!SetSecurityDescriptorOwner(sd, acl + 15, 0) ||
        CreateDirectoryW(L"bad601", attrs) || GetLastError() != 50)
        ExitProcess(2);
    acl[13] |= 1; // deny
    if (!SetSecurityDescriptorOwner(sd, acl + 4, 0) ||
        CreateDirectoryW(L"bad601", attrs) || GetLastError() != 50 ||
        GetFileAttributesW(L"bad601") != UINT32_MAX)
        ExitProcess(3);
    acl[13] &= ~1u;
    if (!CreateDirectoryW(L"acl601", attrs) || !CreateDirectoryW(L"acl601\\child", 0))
        ExitProcess(4);
    U h = CreateFileW(L"acl601\\child\\file", 0x40000000, 0, 0, 1, 0, 0);
    if (h == UINT32_MAX || !CloseHandle(h))
        ExitProcess(5);
    acl[1] = 2; // Drop the Everyone grant and use LocalSystem as owner.
    if (!SetSecurityDescriptorOwner(sd, acl + 10, 0) || !CreateDirectoryW(L"private601", attrs))
        ExitProcess(6);

    // Setup programs spell the private list with separate inherited entries.
    void *text;
    U list[] = {12, 0, 0};
    if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(
            L"D:PAI(A;;FA;;;BA)(A;OICIIO;GA;;;BA)(A;;FA;;;SY)(A;OICIIO;GA;;;SY)", 1, &text, 0)) ExitProcess(11);
    list[1] = (U)text;
    if (!CreateDirectoryW(L"sddl601", list)) ExitProcess(12);
    // Without the inherited part children would be open: not representable.
    if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(L"D:P(A;;FA;;;BA)(A;;FA;;;SY)", 1, &text, 0))
        ExitProcess(13);
    list[1] = (U)text;
    if (CreateDirectoryW(L"bad601", list) || GetLastError() != 50) ExitProcess(14);
    if (!CopyFileExW(L"acl601\\child\\file", L"sddl601\\copy", 0, 0, 0, 1) ||
        CopyFileExW(L"acl601\\child\\file", L"sddl601\\copy", 0, 0, 0, 1) || GetLastError() != 80 ||
        !CopyFileExW(L"acl601\\child\\file", L"sddl601\\open", 0, 0, 0, 0)) ExitProcess(15);
    // Change existing objects: the list above has two grants, acl[1] adds Everyone.
    if (!CreateDirectoryW(L"later601", 0) || !CreateDirectoryW(L"open601", 0) ||
        SetNamedSecurityInfoW(L"later601", 1, 0x80000005, acl + 4, 0, acl, 0)) ExitProcess(16);
    acl[1] = 3;
    if (SetNamedSecurityInfoW(L"open601", 1, 4, 0, 0, acl, 0) ||
        SetNamedSecurityInfoW(L"sddl601\\open", 1, 0x80000004, 0, 0, acl, 0)) ExitProcess(17);
    U empty[] = {0x00080002, 0};
    if (SetNamedSecurityInfoW(L"acl601\\child\\file", 1, 0x20000004, 0, 0, empty, 0) ||
        SetNamedSecurityInfoW(L"open601", 1, 4, 0, 0, empty, 0) != 50 ||
        SetNamedSecurityInfoW(L"open601", 1, 5, acl + 15, 0, acl, 0) != 50 ||
        SetNamedSecurityInfoW(L"none601", 1, 4, 0, 0, acl, 0) != 2 ||
        SetNamedSecurityInfoW(L"MACHINE\\SOFTWARE", 4, 4, 0, 0, acl, 0) != 50) ExitProcess(18);
    uint16_t dir[64];
    if (GetSystemWow64DirectoryW(0, 0) != 20 || GetSystemWow64DirectoryW(dir, 64) != 19 || dir[11] != 'S' ||
        !DecryptFileW(L"sddl601\\copy", 0) || DecryptFileW(L"none601", 0)) ExitProcess(19);
    InitCommonControls();
    ExitProcess(0);
}
