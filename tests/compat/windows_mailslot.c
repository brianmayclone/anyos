// SPDX-License-Identifier: MIT
// #3161 Local WXE mailslots. Exit 0 or the line that failed.
// Optional multi-process test: start one image with "listen", run "foreign"
// as a different UID and finally "send" as the original UID within 60 seconds.
#include <stdint.h>
typedef unsigned U;
typedef uint16_t W;
typedef uintptr_t H;
typedef struct { U bytes; void *descriptor; int inherit; } Attributes;
#define API __declspec(dllimport)
#define CALL __stdcall
#define CHECK(test) do { if (!(test)) ExitProcess(__LINE__); } while (0)
#define INVALID ((H)-1)
API __declspec(noreturn) void CALL ExitProcess(U);
API U CALL GetLastError(void);
API U CALL NtQueryObject(H, U, void *, U, U *);
API U CALL GetTickCount(void);
API const W *CALL GetCommandLineW(void);
API int CALL CloseHandle(H);
API int CALL DuplicateHandle(H, H, H, H *, U, int, U);
API H CALL CreateEventW(void *, int, int, const W *);
API int CALL SetEvent(H);
API H CALL CreateThread(void *, uintptr_t, U (CALL *)(void *), void *, U, U *);
API U CALL WaitForSingleObject(H, U);
API int CALL GetExitCodeThread(H, U *);
API U CALL GetFileType(H);
API H CALL CreateMailslotA(const char *, U, U, const Attributes *);
API H CALL CreateMailslotW(const W *, U, U, const Attributes *);
API int CALL GetMailslotInfo(H, U *, U *, U *, U *);
API int CALL SetMailslotInfo(H, U);
API H CALL CreateFileW(const W *, U, U, void *, U, U, H);
API int CALL ReadFile(H, void *, U, U *, void *);
API int CALL WriteFile(H, const void *, U, U *, void *);
API int CALL InitializeSecurityDescriptor(void *, U);
API int CALL InitializeAcl(void *, U, U);
API int CALL SetSecurityDescriptorDacl(void *, int, void *, int);

static const W name[] = L"\\\\.\\mailslot\\WXE\\slot3161";
static H sender(void) {
    return CreateFileW(name, 0x40000000, 1, 0, 3, 0x80, 0);
}
static void info(H h, U maximum, U size, U count, U timeout) {
    U m, s, n, t;
    CHECK(GetMailslotInfo(h, &m, &s, &n, &t));
    CHECK(m == maximum && s == size && n == count && t == timeout);
}
static int equal(const W *s, const W *word) {
    while (*word) if (*s++ != *word++) return 0;
    return !*s;
}
// The caller already owns "name". In listen, hold all 64 while a
// different account fills its own 64 slots using the very same names.
static H quota_slot(U i) {
    static W path[] = L"\\\\.\\mailslot\\WXE\\quota3161-00";
    U end = sizeof path / sizeof *path - 1;
    path[end - 2] = '0' + i / 10;
    path[end - 1] = '0' + i % 10;
    return CreateMailslotW(path, 1, 0, 0);
}
static void quota(H reader, int listen) {
    H slots[63];
    for (U i = 0; i < 63; ++i) {
        slots[i] = quota_slot(i);
        CHECK(slots[i] != INVALID);
    }
    CHECK(CreateMailslotW(name, 4, 0, 0) == INVALID && GetLastError() == 183);
    CHECK(quota_slot(63) == INVALID && GetLastError() == 8);
    CHECK(CloseHandle(slots[31]));
    slots[31] = quota_slot(63);
    CHECK(slots[31] != INVALID);
    CHECK(quota_slot(31) == INVALID && GetLastError() == 8);
    if (listen) {
        U n;
        char byte;
        CHECK(ReadFile(reader, &byte, 1, &n, 0) && n == 1 && byte == '!');
    }
    for (U i = 0; i < 63; ++i) CHECK(CloseHandle(slots[i]));
    CHECK(CloseHandle(reader));
}
static void pair(const W *role) {
    U n;
    if (equal(role, L"listen")) {
        H reader = CreateMailslotW(name, 4, 60000, 0);
        CHECK(reader != INVALID);
        quota(reader, 1);
    } else if (equal(role, L"foreign")) {
        CHECK(sender() == INVALID && GetLastError() == 2);
        H other = CreateMailslotW(name, 4, 0, 0);
        CHECK(other != INVALID);
        quota(other, 0);
    } else {
        CHECK(equal(role, L"send"));
        H writer = sender();
        CHECK(writer != INVALID);
        CHECK(WriteFile(writer, "!", 1, &n, 0) && n == 1);
        CHECK(CloseHandle(writer));
    }
}
static U CALL pending(void *context) {
    const H *pair = context;
    char byte;
    U n;
    if (!SetEvent(pair[1])) return 1;
    if (ReadFile(pair[0], &byte, 1, &n, 0)) return 2;
    return GetLastError();
}
static void close_pending(void) {
    H pair[] = {CreateMailslotW(name, 1, UINT32_MAX, 0), CreateEventW(0, 1, 0, 0)};
    CHECK(pair[0] != INVALID && pair[1]);
    H thread = CreateThread(0, 0, pending, pair, 0, 0);
    CHECK(thread && WaitForSingleObject(pair[1], 5000) == 0);
    CHECK(WaitForSingleObject(thread, 25) == 258);
    CHECK(CloseHandle(pair[0]));
    H reader = CreateMailslotW(name, 1, 0, 0);
    CHECK(reader != INVALID);
    H writer = sender();
    U status, n;
    CHECK(writer != INVALID && WriteFile(writer, "x", 1, &n, 0) && n == 1);
    CHECK(WaitForSingleObject(thread, 5000) == 0);
    CHECK(GetExitCodeThread(thread, &status) && status == 995);
    info(reader, 1, 1, 1, 0);
    CHECK(CloseHandle(thread) && CloseHandle(pair[1]));
    CHECK(CloseHandle(writer) && CloseHandle(reader));
}
static void access_mask(H h, U granted, U handles) {
    U basic[14], needed = 0;
    CHECK(!NtQueryObject(h, 0, basic, sizeof basic, &needed));
    CHECK(needed == sizeof basic && basic[1] == granted && basic[2] == handles);
    CHECK(NtQueryObject(h, 2, 0, 0, &needed) == 0xc0000004 && needed == basic[10]);
}
static void duplicates(void) {
    H reader = CreateMailslotW(name, 1, 0, 0);
    H writer = sender(), rx, tx;
    CHECK(reader != INVALID && writer != INVALID);
    access_mask(reader, 0x120089, 1);
    access_mask(writer, 0x120116, 1);
    H narrow = CreateFileW(name, 2, 1, 0, 3, 0, 0), same;
    CHECK(narrow != INVALID);
    access_mask(narrow, 2, 1);
    CHECK(DuplicateHandle(INVALID, narrow, INVALID, &same, 0, 0, 2));
    access_mask(same, 2, 2);
    CHECK(CloseHandle(narrow) && CloseHandle(same));
    CHECK(!DuplicateHandle(INVALID, writer, INVALID, &tx, 0, 0, 0) && GetLastError() == 50);
    CHECK(!DuplicateHandle(INVALID, reader, INVALID, &rx, 0x40000000, 0, 0) && GetLastError() == 50);
    CHECK(DuplicateHandle(INVALID, reader, INVALID, &rx, 0, 0, 2));
    CHECK(DuplicateHandle(INVALID, writer, INVALID, &tx, 0, 0, 2));
    access_mask(rx, 0x120089, 2);
    access_mask(tx, 0x120116, 2);
    CHECK(CloseHandle(reader) && CloseHandle(writer));
    access_mask(rx, 0x120089, 1);
    access_mask(tx, 0x120116, 1);
    U n;
    char byte;
    CHECK(!WriteFile(rx, "z", 1, &n, 0) && GetLastError() == 5);
    CHECK(!ReadFile(tx, &byte, 1, &n, 0) && GetLastError() == 5);
    CHECK(WriteFile(tx, "y", 1, &n, 0) && n == 1);
    CHECK(ReadFile(rx, &byte, 1, &n, 0) && n == 1 && byte == 'y');
    CHECK(CloseHandle(rx));
    CHECK(!WriteFile(tx, "z", 1, &n, 0) && GetLastError() == 38);
    CHECK(CloseHandle(tx));
}
static void self_test(void) {
    U n, start, acl[2];
    H sd[8];
    Attributes attr = {sizeof attr, sd, 0};
    char data[8];
    CHECK(sender() == INVALID && GetLastError() == 2);
    H reader = CreateMailslotA("\\\\.\\MAILSLOT\\wxe\\Slot3161", 4, 0, 0);
    CHECK(reader != INVALID && GetFileType(reader) == 3);
    CHECK(CreateMailslotW(name, 4, 0, 0) == INVALID && GetLastError() == 183);
    info(reader, 4, UINT32_MAX, 0, 0);
    CHECK(!ReadFile(reader, data, sizeof data, &n, 0) && GetLastError() == 121 && !n);
    CHECK(SetMailslotInfo(reader, 35));
    start = GetTickCount();
    CHECK(!ReadFile(reader, data, sizeof data, &n, 0) && GetLastError() == 121);
    CHECK(GetTickCount() - start >= 30);
    H one = sender(), two = sender();
    CHECK(one != INVALID && two != INVALID && one != two);
    CHECK(CreateFileW(name, 0x80000000, 1, 0, 3, 0, 0) == INVALID && GetLastError() == 5);
    CHECK(!ReadFile(one, data, 1, &n, 0) && GetLastError() == 5);
    CHECK(!WriteFile(reader, "x", 1, &n, 0) && GetLastError() == 5);
    CHECK(!GetMailslotInfo(one, 0, &n, 0, 0) && GetLastError() == 6);
    CHECK(!WriteFile(one, "extra", 5, &n, 0) && !n);
    CHECK(WriteFile(two, "a\0bc", 4, &n, 0) && n == 4);
    CHECK(WriteFile(one, "z", 1, &n, 0) && n == 1);
    CHECK(CloseHandle(two));
    info(reader, 4, 4, 2, 35);
    CHECK(!ReadFile(reader, data, 3, &n, 0) && GetLastError() == 122 && !n);
    info(reader, 4, 4, 2, 35);
    CHECK(ReadFile(reader, data, sizeof data, &n, 0) && n == 4);
    CHECK(data[0] == 'a' && !data[1] && data[2] == 'b' && data[3] == 'c');
    info(reader, 4, 1, 1, 35);
    CHECK(ReadFile(reader, data, sizeof data, &n, 0) && n == 1 && data[0] == 'z');
    CHECK(SetMailslotInfo(reader, UINT32_MAX));
    info(reader, 4, UINT32_MAX, 0, UINT32_MAX);
    CHECK(CloseHandle(reader));
    reader = CreateMailslotW(name, 0, 0, 0);
    CHECK(reader != INVALID);
    CHECK(!WriteFile(one, "x", 1, &n, 0) && !n);
    CHECK(CloseHandle(one));
    info(reader, 0, UINT32_MAX, 0, 0);
    one = sender();
    CHECK(one != INVALID);
    for (U i = 0; i < 256; ++i) CHECK(WriteFile(one, "q", 1, &n, 0) && n == 1);
    CHECK(!WriteFile(one, "q", 1, &n, 0) && GetLastError() == 8);
    info(reader, 0, 1, 256, 0);
    CHECK(ReadFile(reader, data, sizeof data, &n, 0) && n == 1);
    CHECK(WriteFile(one, "q", 1, &n, 0) && n == 1);
    CHECK(CloseHandle(one) && CloseHandle(reader));
    CHECK(InitializeSecurityDescriptor(sd, 1) && InitializeAcl(acl, sizeof acl, 2));
    CHECK(SetSecurityDescriptorDacl(sd, 1, acl, 0));
    reader = CreateMailslotW(name, 0, 0, &attr);
    CHECK(reader != INVALID);
    CHECK(sender() == INVALID && GetLastError() == 5);
    CHECK(CloseHandle(reader));
}
void start(void) {
    const W *s = GetCommandLineW();
    int quoted = 0;
    while (*s && (quoted || *s != ' ')) {
        if (*s == '"') quoted = !quoted;
        s++;
    }
    while (*s == ' ') s++;
    if (*s) pair(s);
    else {
        self_test();
        duplicates();
        close_pending();
        H reader = CreateMailslotW(name, 4, 0, 0);
        CHECK(reader != INVALID);
        quota(reader, 0);
    }
    ExitProcess(0);
}
