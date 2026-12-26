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
API H CreateIoCompletionPort(H, H, H, U);
API int GetQueuedCompletionStatus(H, U *, H *, H *, U);
API int CancelIoEx(H, H *);
API int WriteFile(H, const void *, U, U *, void *);
API int ReadFile(H, void *, U, U *, void *);
API int PeekNamedPipe(H, void *, U, U *, U *, U *);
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

API int ConvertStringSecurityDescriptorToSecurityDescriptorW(const W *, U, void **, U *);
// A grant to the caller joins the entries, and the label stays.
static void merged_descriptor(void) {
    void *base = NULL;
    U *sd = NULL, bytes = 0;
    Entry entry;
    if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(
            L"D:(D;;GW;;;WD)(A;;GA;;;SY)(A;;GWGR;;;S-1-15-2-1)S:(ML;;;;;S-1-16-0)", 1, &base, NULL))
        ExitProcess(20);
    BuildExplicitAccessWithNameW(&entry, L"CURRENT_USER", 0x10000000, 1, 0);
    if (BuildSecurityDescriptorW(NULL, NULL, 1, &entry, 0, NULL, base, &bytes, (void **)&sd) || !sd)
        ExitProcess(21);
    // Header 20, label ACL 28, DACL 8 + 20 + 24 + 20 + 24.
    const U *acl = (const U *)((const char *)sd + sd[4]);
    if (bytes != 144 || sd[0] != 0x80140001 || sd[1] || sd[2] || !sd[3] || acl[0] != 0x600002 || acl[1] != 4)
        ExitProcess(22);
    if (acl[2] != 0x140001 || acl[7] != 0x180000 || acl[8] != 0x10000000 || acl[11] != 1 ||
        acl[13] != 0x140000 || acl[18] != 0x180000)
        ExitProcess(23);
    if (LocalFree((H)base) || LocalFree((H)sd)) ExitProcess(24);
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

// FILE_GENERIC_WRITE contains the bit that means "create an instance" for a
// pipe. A client needs only the other rights, a second server needs this one.
static void client_without_instances(int administrators) {
    Attributes a = {sizeof(a), NULL, 0};
    if (administrators) {
        if (!ConvertStringSecurityDescriptorToSecurityDescriptorW(L"O:BAD:(A;;0x12019b;;;BA)", 1, &a.descriptor, NULL))
            ExitProcess(50);
    } else {
        Entry entry;
        U bytes = 0;
        BuildExplicitAccessWithNameW(&entry, L"CURRENT_USER", 0x12019b, 1, 0);
        if (BuildSecurityDescriptorW(NULL, NULL, 1, &entry, 0, NULL, NULL, &bytes, &a.descriptor)) ExitProcess(51);
    }
    H server = CreateNamedPipeW(name, 0xc0000003, 0, 2, 4096, 4096, 0, &a);
    if (!server || server == UINTPTR_MAX) ExitProcess(52 + administrators);
    H client = CreateFileW(name, 0xc0000000, 0, NULL, 3, 0x40000000, 0);
    if (client == UINTPTR_MAX) ExitProcess(54 + administrators);
    if (CreateNamedPipeW(name, 0xc0000003, 0, 2, 4096, 4096, 0, &a) != UINTPTR_MAX || GetLastError() != 5)
        ExitProcess(56 + administrators);
    if (!CloseHandle(client) || !CloseHandle(server) || LocalFree((H)a.descriptor)) ExitProcess(58);
}

API int InitializeSecurityDescriptor(void *, U);
API int SetSecurityDescriptorDacl(void *, int, void *, int);
// A descriptor that points to its list, as programs usually build it
static void absolute_descriptor(void) {
    uintptr_t descriptor[5];
    for (U allow = 0; allow < 2; ++allow) {
        Entry entry;
        U *relative = NULL, bytes = 0;
        BuildExplicitAccessWithNameW(&entry, L"CURRENT_USER", 0x10000000, allow ? 1 : 3, 0);
        if (BuildSecurityDescriptorW(NULL, NULL, 1, &entry, 0, NULL, NULL, &bytes, (void **)&relative) ||
            !InitializeSecurityDescriptor(descriptor, 1) ||
            !SetSecurityDescriptorDacl(descriptor, 1, (char *)relative + relative[4], 0)) ExitProcess(60);
        Attributes a = {sizeof(a), descriptor, 0};
        H server = CreateNamedPipeW(name, 0x80003, 6, 2, 512, 512, 0, &a);
        if (!server || server == UINTPTR_MAX) ExitProcess(61);
        H client = CreateFileW(name, 0xc0000000, 0, NULL, 3, 0, 0);
        if (allow ? client == UINTPTR_MAX || !CloseHandle(client) : client != UINTPTR_MAX || GetLastError() != 5)
            ExitProcess(62 + allow);
        if (!CloseHandle(server) || LocalFree((H)relative)) ExitProcess(64);
    }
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

static void completions(void) {
    H server = CreateNamedPipeW(name, 0x40080003, 8, 1, 4096, 4096, 0, NULL);
    H client = CreateFileW(name, 0xc0000000, 0, NULL, 3, 0x40000000, 0);
    if (!server || server == UINTPTR_MAX || client == UINTPTR_MAX) ExitProcess(16);
    H port = CreateIoCompletionPort(server, 0, 42, 0);
    if (!port || CreateIoCompletionPort(server, port, 99, 0) || GetLastError() != 87 ||
        CreateIoCompletionPort(client, port, 43, 0) != port) ExitProcess(17);
    H ov[4] = {0}, out[4] = {0}, key, result;
    U sent = 123456, received = 0, n;
    if (ReadFile(server, &received, 4, NULL, ov) || GetLastError() != 997 || ov[0] != 0x103 ||
        GetQueuedCompletionStatus(port, &n, &key, &result, 0) || GetLastError() != 258 ||
        !WriteFile(client, &sent, 4, NULL, out)) ExitProcess(18);
    U seen = 0;
    for (U i = 0; i < 2; i++) {
        if (!GetQueuedCompletionStatus(port, &n, &key, &result, 2000) || n != 4) ExitProcess(19);
        if (key == 42 && result == (H)ov) seen |= 1;
        if (key == 43 && result == (H)out) seen |= 2;
    }
    if (seen != 3 || ov[0] || ov[1] != 4 || sent != received) ExitProcess(20);
    if (ReadFile(client, &received, 4, NULL, ov) || GetLastError() != 997 ||
        !CancelIoEx(client, ov) || GetQueuedCompletionStatus(port, &n, &key, &result, 2000) ||
        GetLastError() != 995 || n || key != 43 || result != (H)ov || ov[0] != 0xc0000120)
        ExitProcess(21);
    if (ReadFile(server, &received, 4, NULL, ov) || GetLastError() != 997 ||
        !CloseHandle(client) || GetQueuedCompletionStatus(port, &n, &key, &result, 2000) ||
        GetLastError() != 109 || n || key != 42 || result != (H)ov || ov[0] != 0xc000014b)
        ExitProcess(22);
    if (!CloseHandle(server)) ExitProcess(23);

    // Reusing a just-closed handle must not let an old request read from
    // the replacement pipe, even if the worker has not run yet.
    server = CreateNamedPipeW(name, 0x40080003, 8, 1, 4096, 4096, 0, NULL);
    client = CreateFileW(name, 0xc0000000, 0, NULL, 3, 0x40000000, 0);
    if (CreateIoCompletionPort(client, port, 44, 0) != port ||
        ReadFile(client, &received, 4, NULL, ov) || GetLastError() != 997 ||
        !CloseHandle(client) || !CloseHandle(server)) ExitProcess(24);
    server = CreateNamedPipeW(name, 0x40080003, 8, 1, 4096, 4096, 0, NULL);
    client = CreateFileW(name, 0xc0000000, 0, NULL, 3, 0x40000000, 0);
    if (!WriteFile(server, &sent, 4, &n, NULL) ||
        GetQueuedCompletionStatus(port, &n, &key, &result, 2000) || GetLastError() != 995 ||
        key != 44 || result != (H)ov || n) ExitProcess(25);
    received = 0;
    if (CreateIoCompletionPort(client, port, 45, 0) != port ||
        !ReadFile(client, &received, 4, NULL, ov) || received != sent ||
        !GetQueuedCompletionStatus(port, &n, &key, &result, 2000) ||
        key != 45 || result != (H)ov || n != 4 ||
        !CloseHandle(server) || !CloseHandle(client) || !CloseHandle(port)) ExitProcess(26);
}

// Event loops wait for data with a read of no bytes, then ask how much there is.
static void empty_reads(void) {
    H server = CreateNamedPipeW(name, 0x40080003, 0, 1, 4096, 4096, 0, NULL);
    H client = CreateFileW(name, 0xc0000000, 0, NULL, 3, 0, 0);
    H port = CreateIoCompletionPort(server, 0, 7, 0);
    H ov[4] = {0}, key, result;
    char data[8] = {0};
    U n, copied = 9, all = 9, left = 9;
    if (server == UINTPTR_MAX || client == UINTPTR_MAX || !port) ExitProcess(30);
    if (!PeekNamedPipe(server, NULL, 0, NULL, &all, NULL) || all) ExitProcess(31);
    if (ReadFile(server, data, 0, NULL, ov) || GetLastError() != 997) ExitProcess(32);
    if (GetQueuedCompletionStatus(port, &n, &key, &result, 50) || GetLastError() != 258) ExitProcess(33);
    if (!WriteFile(client, "hello", 5, &n, NULL)) ExitProcess(34);
    if (!GetQueuedCompletionStatus(port, &n, &key, &result, 2000) || n || key != 7 || result != (H)ov) ExitProcess(35);
    if (!PeekNamedPipe(server, data, 2, &copied, &all, &left) || copied != 2 || all != 5 || left || data[1] != 'e')
        ExitProcess(36);
    if (!ReadFile(server, data, 8, NULL, ov) || ov[1] != 5 || data[0] != 'h' || data[4] != 'o') ExitProcess(37);
    if (!GetQueuedCompletionStatus(port, &n, &key, &result, 2000) || n != 5) ExitProcess(38);
    // The end of the other side also ends the wait.
    if (ReadFile(server, data, 0, NULL, ov) || GetLastError() != 997 || !CloseHandle(client)) ExitProcess(39);
    if (GetQueuedCompletionStatus(port, &n, &key, &result, 2000) || GetLastError() != 109) ExitProcess(40);
    if (PeekNamedPipe(server, NULL, 0, NULL, &all, NULL) || GetLastError() != 109) ExitProcess(41);
    if (!CloseHandle(server)) ExitProcess(42);
    // Messages: the first one counts for what is left.
    server = CreateNamedPipeW(name, 0x80003, 6, 1, 4096, 4096, 0, NULL);
    client = CreateFileW(name, 0xc0000000, 0, NULL, 3, 0, 0);
    if (!WriteFile(client, "abc", 3, &n, NULL) || !WriteFile(client, "de", 2, &n, NULL)) ExitProcess(43);
    if (!PeekNamedPipe(server, data, 1, &copied, &all, &left) || copied != 1 || all != 5 || left != 2) ExitProcess(44);
    if (!ReadFile(server, data, 8, &n, NULL) || n != 3 || !CloseHandle(client) || !CloseHandle(server) ||
        !CloseHandle(port)) ExitProcess(45);
}

void mainCRTStartup(void) {
    completions();
    empty_reads();
    mandatory_label(0x4000, 0);
    mandatory_label(0x1000, 1);
    Entry unknown;
    U n;
    void *out;
    BuildExplicitAccessWithNameW(&unknown, L"WXE-unknown-user", 0xc0000000, 1, 0);
    if (BuildSecurityDescriptorW(NULL, NULL, 1, &unknown, 0, NULL, NULL, &n, &out) != 1332 ||
        out || n) ExitProcess(3);
    merged_descriptor();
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
    absolute_descriptor();
    client_without_instances(0);
    client_without_instances(1);
    ExitProcess(0);
}
