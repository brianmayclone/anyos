// SPDX-License-Identifier: MIT
// Copies the access list of one directory to another, as setup programs do.
#include <stdint.h>
#define API __declspec(dllimport) __stdcall
typedef uint32_t U;
typedef uint16_t W;
API void ExitProcess(U);
API U GetLastError(void);
API int CreateDirectoryW(const W *, void *);
API int RemoveDirectoryW(const W *);
API void *LocalFree(void *);
API int ConvertStringSecurityDescriptorToSecurityDescriptorW(const W *, U, void **, U *);
API int GetSecurityDescriptorDacl(void *, int *, void **, int *);
API U GetSecurityDescriptorLength(void *);
API U GetNamedSecurityInfoW(const W *, U, U, void **, void **, void **, void **, void **);
API U SetNamedSecurityInfoW(const W *, U, U, const void *, const void *, const void *, const void *);

static U give(const W *path, const W *text, U extra) {
    void *sd, *list;
    int present, inferred;
    if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(text, 1, &sd, 0)) return 9001;
    if (!GetSecurityDescriptorDacl(sd, &present, &list, &inferred) || !present) return 9002;
    U status = SetNamedSecurityInfoW(path, 1, 4 | extra, 0, 0, list, 0);
    LocalFree(sd);
    return status;
}
#ifndef APPROVED
static int same(const void *a, const void *b, U bytes) {
    const uint8_t *x = a, *y = b;
    while (bytes--)
        if (*x++ != *y++) return 0;
    return 1;
}
// Owner, group and list of `from` for `to`, then both read the same.
static U copy(const W *from, const W *to, U expected_count) {
    void *owner, *group, *list, *sd, *other;
    if (GetNamedSecurityInfoW(from, 1, 7, &owner, &group, &list, 0, &sd)) return 1;
    const U *acl = list;
    if (acl[1] != expected_count) return 2;
    for (U i = 0, at = 2; i < acl[1]; at += (acl[at] >> 16) / 4, ++i)
        if ((acl[at] & 0xffff) != 0x300) return 3; // grants that pass on to files and directories
    if (SetNamedSecurityInfoW(to, 1, 0x20000007, owner, group, list, 0)) return 4;
    if (GetNamedSecurityInfoW(to, 1, 7, 0, 0, 0, 0, &other)) return 5;
    U bytes = GetSecurityDescriptorLength(sd);
    if (bytes != GetSecurityDescriptorLength(other) || !same(sd, other, bytes)) return 6;
    LocalFree(sd), LocalFree(other);
    return 0;
}
#else
// For an installation that an administrator has approved.
static const W open_to_users[] = L"D:(A;OICI;GA;;;BU)(A;OICI;GA;;;SY)";
// The rights of the last one in the list, the other users
static U others(const W *path) {
    void *list, *sd;
    U rights = 0;
    if (GetNamedSecurityInfoW(path, 1, 4, 0, 0, &list, 0, &sd)) ExitProcess(3);
    const U *all = list;
    for (U i = 0, at = 2; i < (all[1] & 0xffff); at += (all[at] >> 16) / 4, ++i) rights = all[at + 1];
    LocalFree(sd);
    return rights;
}
void mainCRTStartup(void) {
    enum { ALL = 0x1f01ff };
    static const W own[] = L"C:\\ProgramData\\rights570", inside[] = L"C:\\ProgramData\\rights570\\inside";
    static const W temporary[] = L"C:\\Windows\\Temp\\rights570";
    // Its own folder opens with what is in it.
    if (!CreateDirectoryW(own, 0) || !CreateDirectoryW(inside, 0)) ExitProcess(1);
    if (others(own) == ALL || others(inside) == ALL) ExitProcess(2);
    if (give(own, open_to_users, 0)) ExitProcess(4);
    if (others(own) != ALL || others(inside) != ALL) ExitProcess(5);
    // C:\Windows and its Temp never open, and then their content does not either.
    if (!CreateDirectoryW(temporary, 0)) ExitProcess(6);
    U before = others(temporary);
    if (before == ALL) ExitProcess(7);
    if (!give(L"C:\\Windows\\Temp", open_to_users, 0)) ExitProcess(8);
    if (!give(L"C:\\Windows", open_to_users, 0)) ExitProcess(9);
    if (others(temporary) != before) ExitProcess(10);
    if (!RemoveDirectoryW(temporary) || !RemoveDirectoryW(inside) || !RemoveDirectoryW(own)) ExitProcess(11);
    ExitProcess(0);
}
#endif
#ifndef APPROVED
void mainCRTStartup(void) {
    U status;
    if (!CreateDirectoryW(L"rights570", 0) || !CreateDirectoryW(L"rights570\\a", 0) ||
        !CreateDirectoryW(L"rights570\\b", 0) || !CreateDirectoryW(L"rights570\\open", 0)) ExitProcess(1);
    // Everybody reads
    if (give(L"rights570\\a", L"D:P(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)(A;OICI;0x1200a9;;;WD)", 0x80000000)) ExitProcess(2);
    if ((status = copy(L"rights570\\a", L"rights570\\b", 3))) ExitProcess(10 + status);
    // What is created there takes the list over
    if (!CreateDirectoryW(L"rights570\\b\\child", 0) ||
        (status = copy(L"rights570\\b\\child", L"rights570\\a", 3))) ExitProcess(20 + status);
    // Everybody changes everything, and back
    if (give(L"rights570\\open", L"D:(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)(A;OICI;FA;;;WD)", 0) ||
        (status = copy(L"rights570\\open", L"rights570\\a", 3))) ExitProcess(30 + status);
    if ((status = copy(L"rights570\\b", L"rights570\\a", 3))) ExitProcess(40 + status);
    // Lists that no mode can express are refused and change nothing.
    static const W *const refused[] = {
        L"D:(D;OICI;FA;;;WD)(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)", // a denial
        L"D:(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)(A;;FA;;;CO)",     // a creator who is not known yet
        L"D:(A;OICI;0x1301bf;;;BA)(A;OICI;FA;;;SY)",           // administrators with fewer rights
        L"D:(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)(A;;FA;;;WD)",     // not passed on
        L"D:(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)(A;OICI;FW;;;WD)", // write without reading
        L"D:(A;OICI;0x1200a9;;;WD)",                           // administrators not named
        L"D:(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)(A;OICI;FA;;;S-1-5-21-1-2-3-1000)",
    };
    for (U i = 0; i < sizeof refused / sizeof *refused; ++i)
        if (give(L"rights570\\open", refused[i], 0) != 50) ExitProcess(50 + i);
    if ((status = copy(L"rights570\\open", L"rights570\\a", 3))) ExitProcess(60 + status);
    // Every account belongs to the users, and to change means to change everything.
    static const W *const opened[] = {
        L"D:(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)(A;OICI;FA;;;BU)",
        L"D:(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)(A;OICI;0x1301bf;;;BU)(A;OICIIO;FA;;;CO)",
        L"D:(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)(A;OICI;0x1200a9;;;WD)(A;OICI;0x1301bf;;;BU)",
        L"D:(A;OICI;GA;;;BU)(A;OICI;GA;;;SY)", // the service of Steam, administrators are users too
        L"D:(A;OICI;FA;;;WD)",
    };
    if (!CreateDirectoryW(L"rights570\\open\\inside", 0)) ExitProcess(89);
    for (U i = 0; i < sizeof opened / sizeof *opened; ++i) {
        if (give(L"rights570\\open", L"D:(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)", 0) || give(L"rights570\\open", opened[i], 0)) ExitProcess(90 + i);
        void *list, *sd;
        if (GetNamedSecurityInfoW(L"rights570\\open", 1, 4, 0, 0, &list, 0, &sd)) ExitProcess(95);
        const U *all = list; // root, its group and everybody with all rights
        for (U j = 0, at = 2; j < all[1]; at += (all[at] >> 16) / 4, ++j)
            if (all[1] != 3 || all[at + 1] != 0x1f01ff) ExitProcess(100 + i);
        LocalFree(sd);
        // What was there already is open as well.
        if (copy(L"rights570\\open\\inside", L"rights570\\open", 3)) ExitProcess(113);
    }
    if (!RemoveDirectoryW(L"rights570\\open\\inside")) ExitProcess(114);
    // A folder that is closed to everybody else: what is created in it needs no list,
    // because nobody gets there. Rights of others have to be passed on as before.
    if ((status = give(L"rights570\\open", L"D:P(A;;FA;;;BA)(A;;FA;;;SY)", 0x80000000))) ExitProcess(110);
    if (give(L"rights570\\open", L"D:P(A;;FA;;;BA)(A;;FA;;;SY)(A;;0x1200a9;;;WD)", 0x80000000) != 50) ExitProcess(111);
    if (give(L"rights570\\open", L"D:P(A;;FA;;;BA)(A;;FA;;;SY)(A;OICI;0x1200a9;;;WD)", 0x80000000) != 50) ExitProcess(112);
    if (give(L"rights570\\none", L"D:(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)", 0) != 2) ExitProcess(70);
    if (!RemoveDirectoryW(L"rights570\\b\\child") || !RemoveDirectoryW(L"rights570\\a") ||
        !RemoveDirectoryW(L"rights570\\b") || !RemoveDirectoryW(L"rights570\\open") || !RemoveDirectoryW(L"rights570"))
        ExitProcess(80);
    ExitProcess(0);
}
#endif
