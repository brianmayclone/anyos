// SPDX-License-Identifier: MIT
// The server of a named pipe acts as its client. Exit 0, or the failing line.
#include <stdint.h>
#define API __declspec(dllimport)
#define CALL __stdcall
typedef unsigned U;
typedef uint16_t W;
typedef uintptr_t H;
typedef struct { U bytes; void *descriptor; int inherit; } Attributes;
API __declspec(noreturn) void CALL ExitProcess(U);
API U CALL GetLastError(void);
API int CALL CloseHandle(H);
API H CALL CreateNamedPipeW(const W *, U, U, U, U, U, U, const Attributes *);
API H CALL CreateFileW(const W *, U, U, void *, U, U, H);
API int CALL ConnectNamedPipe(H, void *);
API int CALL DisconnectNamedPipe(H);
API int CALL WriteFile(H, const void *, U, U *, void *);
API int CALL ReadFile(H, void *, U, U *, void *);
API int CALL ImpersonateNamedPipeClient(H);
API int CALL RevertToSelf(void);
API int CALL OpenProcessToken(H, U, H *);
API int CALL OpenThreadToken(H, U, int, H *);
API int CALL GetTokenInformation(H, U, void *, U, U *);
API int CALL SetTokenInformation(H, U, void *, U);
API int CALL DuplicateTokenEx(H, U, void *, U, U, H *);
API int CALL SetThreadToken(const H *, H);
API int CALL EqualSid(const void *, const void *);
API int CALL ConvertStringSecurityDescriptorToSecurityDescriptorW(const W *, U, void **, U *);
API int CALL ConvertStringSidToSidW(const W *, void **);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

enum { USER = 1, LEVEL = 9, INTEGRITY = 25, SQOS = 0x100000 };
static const W name[] = L"\\\\.\\pipe\\WXE-identity-test";
static const H THREAD = (H)-2, INVALID = (H)-1;
static union { void *sid; U words[64]; } own, seen;

#ifndef _M_IX86
static U integrity(H token) {
    U n;
    CHECK(GetTokenInformation(token, INTEGRITY, &seen, sizeof(seen), &n));
    return ((const U *)seen.sid)[2];
}
#endif

// The server sees `level`, or the refusal `error`.
static H as_client(H server, U flags, U level, U error) {
    H client = CreateFileW(name, 0xc0000000, 0, 0, 3, flags, 0), token = 0;
    char byte = 7;
    U n, value = 0;
    CHECK(client != INVALID);
    CHECK(WriteFile(client, &byte, 1, &n, 0) && ReadFile(server, &byte, 1, &n, 0) && n == 1);
    CHECK(!ImpersonateNamedPipeClient(client)); // Only a server can do this.
    if (error) {
        CHECK(!ImpersonateNamedPipeClient(server) && GetLastError() == error);
        CHECK(!OpenThreadToken(THREAD, 8, 1, &token) && GetLastError() == 1008);
    } else {
        CHECK(ImpersonateNamedPipeClient(server));
        CHECK(OpenThreadToken(THREAD, 8, 1, &token));
        CHECK(GetTokenInformation(token, LEVEL, &value, 4, &n) && value == level);
        CHECK(GetTokenInformation(token, USER, &seen, sizeof(seen), &n) && EqualSid(seen.sid, own.sid));
        CHECK(RevertToSelf());
        H none;
        CHECK(!OpenThreadToken(THREAD, 8, 1, &none) && GetLastError() == 1008);
    }
    CHECK(CloseHandle(client));
    return token;
}

void CALL start(void) {
    Attributes a = {sizeof(a), 0, 0};
    H process, token;
    U n;
    CHECK(OpenProcessToken((H)-1, 10, &process));
    CHECK(GetTokenInformation(process, USER, &own, sizeof(own), &n));
    CHECK(ConvertStringSecurityDescriptorToSecurityDescriptorW(L"D:(A;;GA;;;WD)S:(ML;;NW;;;LW)", 1, &a.descriptor, 0));
    H server = CreateNamedPipeW(name, 3, 0, 1, 4096, 4096, 0, &a);
    CHECK(server && server != INVALID);
    CHECK(!ImpersonateNamedPipeClient(server)); // Nobody is there yet.

    CHECK(CloseHandle(as_client(server, 0, 2, 0)));
    CHECK(DisconnectNamedPipe(server) && !ImpersonateNamedPipeClient(server) && GetLastError() == 233);
    CHECK(CloseHandle(server));
    // The client decides how much it allows.
    server = CreateNamedPipeW(name, 3, 0, 1, 4096, 4096, 0, &a);
    CHECK(CloseHandle(as_client(server, SQOS | 0x10000, 1, 0)) && CloseHandle(server));
    server = CreateNamedPipeW(name, 3, 0, 1, 4096, 4096, 0, &a);
    as_client(server, SQOS, 0, 1346);
    CHECK(CloseHandle(server));
#ifndef _M_IX86
    // A client with fewer rights: the server does not act with more.
    H low;
    struct { void *sid; U attributes; } label = {0, 0x20};
    CHECK(ConvertStringSidToSidW(L"S-1-16-4096", &label.sid));
    CHECK(DuplicateTokenEx(process, 0x8c, 0, 2, 2, &low));
    CHECK(SetTokenInformation(low, INTEGRITY, &label, sizeof(label)));
    server = CreateNamedPipeW(name, 3, 0, 1, 4096, 4096, 0, &a);
    CHECK(SetThreadToken(0, low));
    H client = CreateFileW(name, 0xc0000000, 0, 0, 3, 0, 0);
    CHECK(RevertToSelf() && client != INVALID);
    CHECK(WriteFile(client, "x", 1, &n, 0) && ReadFile(server, &label, 1, &n, 0));
    CHECK(ImpersonateNamedPipeClient(server) && OpenThreadToken(THREAD, 8, 1, &token));
    CHECK(integrity(token) == 0x1000 && RevertToSelf() && integrity(process) > 0x1000);
    CHECK(CloseHandle(token) && CloseHandle(client) && CloseHandle(server) && CloseHandle(low));
#else
    (void)token;
#endif
    ExitProcess(0);
}
