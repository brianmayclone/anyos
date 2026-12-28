// SPDX-License-Identifier: MIT
// Exercise the imports used by Git without an installed Git distribution.
#include <stddef.h>
#include <stdint.h>

typedef void *H;
typedef uint32_t U;
#define I __declspec(dllimport)
I H OpenSCManagerA(const char *, const char *, U);
I H OpenServiceA(H, const char *, U);
I int CloseServiceHandle(H);
I int QueryServiceStatusEx(H, U, void *, U, U *);
I U SetEntriesInAclA(U, const void *, const void *, H *);
I H LocalFree(H);
I U GetLastError(void);
I __declspec(noreturn) void ExitProcess(U);
I intptr_t _execl(const char *, const char *, ...);
I intptr_t _execlp(const char *, const char *, ...);
I intptr_t _spawnvp(int, const char *, const char *const *);
I int *_errno(void);
I U NtSetEaFile(H, void *, const void *, U);
I U NtCreateNamedPipeFile(H *, U, const void *, void *, U, U, U, U, U, U, U, U, U, const int64_t *);

static void services(void) {
    if (OpenSCManagerA("not-local", NULL, 1) || GetLastError() != 50) ExitProcess(61);
    H manager = OpenSCManagerA(".", "ServicesActive", 1);
    if (!manager) ExitProcess(62);
    if (OpenServiceA(manager, "WXE-absent-service-77219", 4) || GetLastError() != 1060)
        ExitProcess(63);
    U status[9], needed;
    if (QueryServiceStatusEx(manager, 0, status, sizeof status, &needed) || GetLastError() != 6)
        ExitProcess(64);
    if (!CloseServiceHandle(manager) || CloseServiceHandle(manager) || GetLastError() != 6)
        ExitProcess(65);
}

static void acl(void) {
    // One SID-based allow entry in caller memory. No file permissions change.
    static const unsigned char world[] = {1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0};
    struct {
        U rights, mode, inheritance;
        H multiple;
        U operation, form, type;
        const unsigned char *sid;
    } entry = {.rights = 1, .mode = 1, .sid = world};
    H list = NULL;
    if (SetEntriesInAclA(1, NULL, NULL, &list) != 87 || list) ExitProcess(66);
    if (SetEntriesInAclA(1, &entry, NULL, &list) || !list) ExitProcess(67);
    const unsigned char *raw = list;
    if (raw[0] != 2 || raw[2] != 28 || raw[4] != 1 || raw[8] != 0 ||
        raw[10] != 20 || raw[12] != 1) ExitProcess(68);
    for (U i = 0; i < sizeof world; ++i) if (raw[16+i] != world[i]) ExitProcess(69);
    if (LocalFree(list)) ExitProcess(70);
}

void mainCRTStartup(void) {
    services();
    acl();
    H out = NULL;
    if (NtSetEaFile(NULL, NULL, NULL, 0) != 0xc000004f ||
        NtCreateNamedPipeFile(&out, 0, NULL, NULL, 0, 0, 0, 0, 0, 0, 0, 0, 0, NULL) != 0xc00000bb ||
        out) ExitProcess(72);
    if (_execl("", "missing", NULL) != -1 || *_errno() != 22) ExitProcess(73);
    if (_execlp("wxe-no-such-tool-77219", "missing", "a", "b", NULL) != -1 ||
        *_errno() != 2) ExitProcess(74);
    const char *args[] = {"wxe-child.exe", "child", "42", NULL};
    if (_spawnvp(0, "wxe-child.exe", args) != 37) ExitProcess(75);
    ExitProcess(42);
}
