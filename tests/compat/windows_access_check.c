// SPDX-License-Identifier: MIT
// AccessCheck with the token of ImpersonateSelf: files, order of the entries,
// missing and empty lists, labels and the documented errors.
#define API __declspec(dllimport) __stdcall
typedef unsigned U;
typedef unsigned short W;
typedef __UINTPTR_TYPE__ H;
API void ExitProcess(U);
API U GetLastError(void);
API U GetTempPathW(U, W *);
API U GetTempFileNameW(const W *, const W *, U, W *);
API int DeleteFileW(const W *);
API int CloseHandle(H);
API void *VirtualAlloc(void *, H, U, U);
API int VirtualFree(void *, H, U);
API int InitializeSecurityDescriptor(void *, U);
API int SetSecurityDescriptorDacl(void *, int, void *, int);
API int GetSecurityDescriptorDacl(void *, int *, void **, int *);
API int InitializeAcl(void *, U, U);
API int OpenProcessToken(H, U, H *);
API int OpenThreadToken(H, U, int, H *);
API int ImpersonateSelf(U);
API int RevertToSelf(void);
API int GetFileSecurityW(const W *, U, void *, U, U *);
API int AccessCheck(const void *, H, U, const U *, void *, U *, U *, int *);
API int ConvertStringSecurityDescriptorToSecurityDescriptorW(const W *, U, void **, U *);
static const U map[4] = {0x120089, 0x120116, 0x1200a0, 0x1f01ff};
static H token;
static U granted;
// 1 allowed, 0 denied, otherwise the error of the call
static U ask(const void *sd, U access) {
    U set[8], bytes = sizeof set;
    int status = 7;
    granted = 77;
    if (!AccessCheck(sd, token, access, map, set, &bytes, &granted, &status)) return GetLastError();
    if (!status && (granted || GetLastError() != 5)) return 999;
    return (U)status;
}
static U text(const W *sddl, U access) {
    void *sd;
    if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl, 1, &sd, 0)) ExitProcess(100 + GetLastError() % 100);
    return ask(sd, access);
}
#define CHECK(code, condition) do { if (!(condition)) ExitProcess(code); } while (0)
#define SYS L"O:SYG:SY"
void mainCRTStartup(void) {
    W dir[261], file[300];
    U sd[128], n;
    CHECK(1, OpenProcessToken((H)-1, 8, &token));
    CHECK(2, text(SYS L"D:(A;;FA;;;WD)", 1) == 1309);
    CloseHandle(token);
    CHECK(3, !OpenThreadToken((H)-2, 8, 1, &token) && GetLastError() == 1008);
    CHECK(4, ImpersonateSelf(2) && OpenThreadToken((H)-2, 8, 1, &token));
    CHECK(5, GetTempPathW(261, dir) && GetTempFileNameW(dir, L"Acc", 0, file));
    CHECK(6, GetFileSecurityW(file, 7, sd, sizeof sd, &n));
    CHECK(7, ask(sd, 0x120116) == 1 && granted == 0x120116);
    CHECK(8, ask(sd, 0x02000000) == 1 && (granted & 0x12019f) == 0x12019f);
    CHECK(9, DeleteFileW(file));
    CHECK(10, text(SYS L"D:(A;;FR;;;WD)", 0x120116) == 0);
    CHECK(11, text(SYS L"D:(A;;FR;;;WD)", 1) == 1 && granted == 1);
    CHECK(12, text(SYS L"D:(A;;FR;;;WD)", 0x02000000) == 1 && granted == 0x120089);
    CHECK(13, text(SYS L"D:(D;;0x2;;;WD)(A;;0x3;;;WD)", 2) == 0);
    CHECK(14, text(SYS L"D:(D;;0x2;;;WD)(A;;0x3;;;WD)", 1) == 1);
    CHECK(15, text(SYS L"D:(A;;0x3;;;WD)(D;;0x2;;;WD)", 3) == 1);
    CHECK(16, text(SYS L"D:(A;IO;FA;;;WD)", 1) == 0); // for children only
    CHECK(17, text(SYS L"D:(A;;GR;;;WD)", 0x120089) == 1); // generic rights are mapped
    CHECK(18, text(SYS L"D:(A;;FA;;;SY)", 1) == 0);
    CHECK(19, text(SYS, 0x1f01ff) == 1);
    CHECK(20, text(SYS L"D:", 1) == 0);
    CHECK(21, text(SYS L"D:(A;;FA;;;WD)", 0x80000000) == 1360);
    CHECK(22, text(L"D:(A;;FA;;;WD)", 1) == 1338);
    CHECK(23, text(SYS L"D:(A;;FA;;;WD)S:(ML;;NW;;;SI)", 2) == 0);
    CHECK(24, text(SYS L"D:(A;;FA;;;WD)S:(ML;;NW;;;SI)", 1) == 1);
    CloseHandle(token);
    CHECK(25, RevertToSelf() && !OpenThreadToken((H)-2, 8, 1, &token) && GetLastError() == 1008);
    // The queries do not follow the pointers of an absolute descriptor.
    void *list = VirtualAlloc(0, 4096, 0x3000, 4), *found = 0;
    H absolute[8];
    int present = 0, inferred = 1;
    CHECK(26, list && InitializeAcl(list, 64, 2) && InitializeSecurityDescriptor(absolute, 1) &&
              SetSecurityDescriptorDacl(absolute, 1, list, 0) && VirtualFree(list, 0, 0x8000));
    CHECK(27, GetSecurityDescriptorDacl(absolute, &present, &found, &inferred) && present && found == list && !inferred);
    ExitProcess(0);
}
