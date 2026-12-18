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

void mainCRTStartup(void) {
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
