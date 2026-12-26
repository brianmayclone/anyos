// SPDX-License-Identifier: MIT
// Only its owner changes the access list of a directory. Start it as root
// first: it makes the directories and ends with 100. From then on the exit code
// is the status of the change: 0 for root, 5 for every other account.
#include <stdint.h>
#define API __declspec(dllimport) __stdcall
typedef uint32_t U;
typedef uint16_t W;
API void ExitProcess(U);
API int CreateDirectoryW(const W *, void *);
API U GetFileAttributesW(const W *);
API int ConvertStringSecurityDescriptorToSecurityDescriptorW(const W *, U, void **, U *);
API int GetSecurityDescriptorDacl(void *, int *, void **, int *);
API U SetNamedSecurityInfoW(const W *, U, U, const void *, const void *, const void *, const void *);

#define OPEN L"C:\\owner352"
#define CLOSED OPEN L"\\closed"
static U give(const W *path, const W *text) {
    void *sd, *list;
    int present, inferred;
    if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(text, 1, &sd, 0)) return 9001;
    if (!GetSecurityDescriptorDacl(sd, &present, &list, &inferred) || !present) return 9002;
    return SetNamedSecurityInfoW(path, 1, 0x80000004, 0, 0, list, 0);
}
void mainCRTStartup(void) {
    if (GetFileAttributesW(CLOSED) == UINT32_MAX) {
        if (!CreateDirectoryW(OPEN, 0) || !CreateDirectoryW(CLOSED, 0)) ExitProcess(101);
        if (give(OPEN, L"D:P(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)(A;OICI;FA;;;WD)")) ExitProcess(102);
        ExitProcess(give(CLOSED, L"D:P(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)(A;OICI;0x1200a9;;;WD)") ? 103 : 100);
    }
    ExitProcess(give(CLOSED, L"D:P(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)(A;OICI;0x1200a9;;;WD)"));
}
