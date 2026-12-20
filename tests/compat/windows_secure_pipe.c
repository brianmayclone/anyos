// SPDX-License-Identifier: MIT
// Win64 named pipe with a copied discretionary ACL and explicit inheritance.
#include <stddef.h>
#include <stdint.h>
typedef uintptr_t H;
typedef uint32_t U;
typedef uint16_t W;
typedef struct { U bytes; void *descriptor; int inherit; } Attributes;
typedef struct {
    U rights, mode, inheritance;
    void *multiple;
    U operation, form, type;
    const W *name;
} Entry;
#define API __declspec(dllimport)
API void ExitProcess(U);
API U GetLastError(void);
API int GetHandleInformation(H, U *);
API int CloseHandle(H);
API H LocalFree(H);
API H CreateNamedPipeW(const W *, U, U, U, U, U, U, const Attributes *);
API H CreateFileW(const W *, U, U, void *, U, U, H);
API int WriteFile(H, const void *, U, U *, void *);
API int ReadFile(H, void *, U, U *, void *);
API void BuildExplicitAccessWithNameW(Entry *, const W *, U, U, U);
API U BuildSecurityDescriptorW(void *, void *, U, const Entry *, U, void *, void *, U *, void **);

static const W name[] = L"\\\\.\\pipe\\WXE-DACL-test";

static H make_server(U mode) {
    Entry entry;
    U bytes = 0;
    Attributes a = {sizeof(a), NULL, 1};
    BuildExplicitAccessWithNameW(&entry, L"CURRENT_USER", 0xc0000000, mode, 0);
    if (entry.form != 1 || entry.mode != mode ||
        BuildSecurityDescriptorW(NULL, NULL, 1, &entry, 0, NULL, NULL, &bytes, &a.descriptor) ||
        !a.descriptor || bytes != 52) ExitProcess(1);
    H h = CreateNamedPipeW(name, 0x80003, 6, 2, 512, 512, 0, &a);
    if (h == UINTPTR_MAX || !h || LocalFree((H)a.descriptor)) ExitProcess(2);
    return h;
}

static void mandatory_label(U level, int allow) {
    // Self-relative SACL containing one mandatory NO_WRITE_UP ACE.
    U descriptor[] = {0x80100001, 0, 0, 20, 0,
                      0x001c0002, 1, 0x00140011, 1, 0x0101, 0x10000000, level};
    Attributes a = {sizeof(a), descriptor, 1};
    H server = CreateNamedPipeW(name, 0x80003, 6, 2, 512, 512, 0, &a);
    if (!server || server == UINTPTR_MAX) ExitProcess(8);
    H client = CreateFileW(name, 0xc0000000, 0, NULL, 3, 0, 0);
    if (allow) {
        if (client == UINTPTR_MAX || !CloseHandle(client)) ExitProcess(9);
    } else if (client != UINTPTR_MAX || GetLastError() != 5) ExitProcess(10);
    if (!CloseHandle(server)) ExitProcess(11);
}

static void byte_pipe(void) {
    Attributes attr = {sizeof(attr), NULL, 0};
    H server = CreateNamedPipeW(name, 0x40080003, 8, 1, 4096, 4096, 5000, &attr);
    if (server == UINTPTR_MAX || !server) ExitProcess(12);
    H client = CreateFileW(name, 0xc0000000, 0, NULL, 3, 0, 0);
    if (client == UINTPTR_MAX) ExitProcess(13);
    char data[8];
    U n;
    // Byte pipes do not preserve message boundaries. Neither a short read
    // nor a read spanning multiple writes may report ERROR_MORE_DATA.
    if (!WriteFile(client, "abc", 3, &n, NULL) || n != 3 ||
        !WriteFile(client, "def", 3, &n, NULL) || n != 3 ||
        !ReadFile(server, data, 4, &n, NULL) || n != 4 ||
        data[0] != 'a' || data[1] != 'b' || data[2] != 'c' || data[3] != 'd' ||
        !ReadFile(server, data, 8, &n, NULL) || n != 2 || data[0] != 'e' || data[1] != 'f')
        ExitProcess(14);
    if (!WriteFile(server, "xy", 2, &n, NULL) || n != 2 ||
        !ReadFile(client, data, 1, &n, NULL) || n != 1 || data[0] != 'x' ||
        !ReadFile(client, data, 8, &n, NULL) || n != 1 || data[0] != 'y' ||
        !CloseHandle(client) || !CloseHandle(server)) ExitProcess(15);
}

void mainCRTStartup(void) {
    mandatory_label(0x4000, 0);
    mandatory_label(0x1000, 1);
    Entry unknown;
    U n;
    void *out;
    BuildExplicitAccessWithNameW(&unknown, L"WXE-unknown-user", 0xc0000000, 1, 0);
    if (BuildSecurityDescriptorW(NULL, NULL, 1, &unknown, 0, NULL, NULL, &n, &out) != 1332 ||
        out || n) ExitProcess(3);
    H server = make_server(3);
    if (CreateFileW(name, 0xc0000000, 0, NULL, 3, 0, 0) != UINTPTR_MAX ||
        GetLastError() != 5 || !CloseHandle(server)) ExitProcess(4);
    server = make_server(1);
    if (!GetHandleInformation(server, &n) || !(n & 1)) ExitProcess(5);
    H client = CreateFileW(name, 0xc0000000, 0, NULL, 3, 0, 0);
    U in = 0x12345678, received = 0;
    if (client == UINTPTR_MAX || !WriteFile(client, &in, 4, &n, NULL) || n != 4 ||
        !ReadFile(server, &received, 4, &n, NULL) || n != 4 || received != in) ExitProcess(6);
    if (!CloseHandle(client) || !CloseHandle(server)) ExitProcess(7);
    byte_pipe();
    ExitProcess(0);
}
