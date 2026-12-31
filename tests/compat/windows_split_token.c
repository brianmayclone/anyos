// SPDX-License-Identifier: MIT
// What the token of a program tells about an administrator. Arguments: "root"
// for an administrator with all rights, "admin" for an account of the group 0
// that has not agreed, "user" for any other account. Exit code 0 or the line.
#include <stdint.h>
typedef unsigned U;
typedef unsigned short W;
typedef uintptr_t H;
#define API(type) __declspec(dllimport) type __stdcall
API(int) OpenProcessToken(H, U, H *);
API(int) GetTokenInformation(H, U, void *, U, U *);
API(int) CheckTokenMembership(H, const void *, int *);
API(int) DuplicateToken(H, U, H *);
API(int) ImpersonateLoggedOnUser(H);
API(int) EqualSid(const void *, const void *);
API(const W *) GetCommandLineW(void);
API(int) CloseHandle(H);
API(U) GetLastError(void);
API(__attribute__((noreturn)) void) ExitProcess(U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
typedef struct { void *sid; U attributes; } Group;
static const U admins[] = {0x201, 5u << 24, 32, 544};
enum { ENABLED = 7, DENY_ONLY = 0x10 };

static U number(H token, U kind) {
    U value = ~0u, size;
    CHECK(GetTokenInformation(token, kind, &value, 4, &size) && size == 4);
    return value;
}
// The attributes of Administrators, 0 without the group
static U group(H token) {
    static H data[256];
    U size, found = 0, statistics[14];
    CHECK(GetTokenInformation(token, 2, data, sizeof data, &size));
    const Group *groups = (Group *)(data + 1);
    for (U i = 0; i < *(U *)data; ++i)
        if (EqualSid(groups[i].sid, admins)) found += groups[i].attributes;
    CHECK(GetTokenInformation(token, 10, statistics, sizeof statistics, &size) && statistics[10] == *(U *)data);
    return found;
}
static U level(H token) {
    static H data[16];
    U size;
    CHECK(GetTokenInformation(token, 25, data, sizeof data, &size));
    return ((U *)((Group *)data)->sid)[2];
}
static int member(H token) {
    int yes = 2;
    CHECK(CheckTokenMembership(token, admins, &yes) && yes < 2);
    return yes;
}

void start(void) {
    const W *line = GetCommandLineW();
    U end = 0, size;
    while (line[end]) ++end;
    const W last = end ? line[end - 1] : 0; // t, n or r
    const int root = last == 't', admin = last == 'n';
    CHECK(root || admin || last == 'r');
    H token, linked = 0, copy;
    CHECK(OpenProcessToken((H)-1, 0xf01ff, &token));
    CHECK(group(token) == (root ? ENABLED : admin ? DENY_ONLY : 0u) && member(0) == root);
    CHECK(number(token, 18) == (admin ? 3 : 1) && number(token, 20) == (U)root);
    CHECK(level(token) == (root ? 0x3000 : 0x2000));
    const int found = GetTokenInformation(token, 19, &linked, sizeof linked, &size);
    if (!admin) {
        CHECK(!found && GetLastError() == 1312);
        ExitProcess(0);
    }
    CHECK(found && size == sizeof linked && linked != token);
    CHECK(group(linked) == ENABLED && member(linked) == 1 && number(linked, 18) == 2 && number(linked, 20) == 1);
    CHECK(level(linked) == 0x3000 && number(linked, 8) == 2 && number(linked, 9) == 1);
    // It only tells something. Nobody can act with it, and nothing else changed.
    CHECK(!ImpersonateLoggedOnUser(linked) && !DuplicateToken(linked, 2, &copy) && !DuplicateToken(linked, 1, &copy));
    CHECK(member(0) == 0 && CloseHandle(linked) && CloseHandle(token));
    ExitProcess(0);
}
