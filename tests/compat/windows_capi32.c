// SPDX-License-Identifier: MIT
#include <stdint.h>
typedef uint32_t U;
#define API __declspec(dllimport) __stdcall
API U GetLastError(void);
API int CryptAcquireContextW(U *, const uint16_t *, const uint16_t *, U, U);
API int CryptReleaseContext(U, U);
API int CryptGenRandom(U, U, void *);
API __declspec(noreturn) void ExitProcess(U);

API int InitializeSecurityDescriptor(void *, U);
API int GetSecurityDescriptorControl(void *, uint16_t *, U *);
API int SetSecurityDescriptorDacl(void *, int, void *, int);
API int InitializeAcl(void *, U, U);
API int MakeSelfRelativeSD(void *, U *, U *);

API U SetEntriesInAclW(U, const void *, void *, U **);
API void *LocalFree(void *);

API int AddAce(void *, U, U, const void *, U);
API int GetAclInformation(void *, U *, U, U);
static void check_acl(void) {
    U acl[18], info[3], pair[] = {0x140000, 2, 0x101, 0x01000000, 0,
                                 0x140001, 3, 0x101, 0x01000000, 0};
    if (!InitializeAcl(acl, sizeof acl, 2) ||
        AddAce(acl, 2, 0, pair, sizeof pair - 1) || GetLastError() != 87 || acl[1] ||
        !AddAce(acl, 2, UINT32_MAX, pair, sizeof pair) || acl[1] != 2 ||
        !AddAce(acl, 4, 0, acl + 7, 20) || acl[3] != 3 || acl[8] != 2 || acl[13] != 3)
        ExitProcess(11);
    if (AddAce(acl, 4, 0, pair, 20) || GetLastError() != 122 ||
        GetAclInformation(acl, info, 8, 2) || GetLastError() != 122 ||
        !GetAclInformation(acl, info, 4, 1) || info[0] != 4 ||
        !GetAclInformation(acl, info, sizeof info, 2) ||
        info[0] != 3 || info[1] != 68 || info[2] != 4)
        ExitProcess(12);
}

void mainCRTStartup(void) {
    check_acl();
    U sid[3] = {0x101, 0x01000000, 0}, *list = 0;
    U entries[2][8] = {{1, 1, 3, 0, 0, 0, 5, (U)sid}, {2, 3, 0, 0, 0, 0, 5, (U)sid}};
    if (SetEntriesInAclW(2, entries, 0, &list) || !list || list[0] != 0x300002 ||
        list[1] != 2 || list[2] != 0x140001 || list[3] != 2 || list[4] != sid[0] ||
        list[7] != 0x140300 || list[8] != 1 || LocalFree(list))
        ExitProcess(9);
    entries[0][5] = 1;
    if (SetEntriesInAclW(1, entries, 0, &list) != 50 || list)
        ExitProcess(10);
    U sd[6] = {0, 0, 0, 0, 0, 0xabcdef01}, acl[2], relative[7], revision, size = sizeof relative;
    uint16_t control = 0;
    if (InitializeSecurityDescriptor(sd, 2) || GetLastError() != 1305 ||
        !InitializeSecurityDescriptor(sd, 1) || sd[5] != 0xabcdef01 ||
        !InitializeAcl(acl, sizeof acl, 2) || !SetSecurityDescriptorDacl(sd, 1, acl, 0) ||
        sd[4] != (U)acl || !GetSecurityDescriptorControl(sd, &control, &revision) ||
        control != 4 || revision != 1 || !MakeSelfRelativeSD(sd, relative, &size) ||
        size != 28 || relative[4] != 20 || relative[5] != acl[0] || sd[5] != 0xabcdef01)
        ExitProcess(8);
    U h = 0, next;
    uint8_t bytes[257];
    if (CryptAcquireContextW(&h, L"test", 0, 1, 0) || h)
        ExitProcess(1);
    if (!CryptAcquireContextW(&h, 0, 0, 1, 0xf0000000) || !h)
        ExitProcess(2);
    if (CryptGenRandom(h, 1, 0) || GetLastError() != 87)
        ExitProcess(3);
    if (!CryptGenRandom(h, sizeof bytes, bytes))
        ExitProcess(4);
    if (!CryptReleaseContext(h, 0) || CryptReleaseContext(h, 0))
        ExitProcess(5);
    if (!CryptAcquireContextW(&next, 0, 0, 24, 0xf0000040) || next == h)
        ExitProcess(6);
    if (CryptGenRandom(h, sizeof bytes, bytes) || GetLastError() != 6 || !CryptReleaseContext(next, 0))
        ExitProcess(7);
    ExitProcess(0);
}
