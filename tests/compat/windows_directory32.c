// SPDX-License-Identifier: MIT
// Run once in a fresh WXE profile as native root. Inspect the results with
// anyOS stat: acl601, its child and file must be 0xF11, private601 0xF00.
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
    InitCommonControls();
    ExitProcess(0);
}
