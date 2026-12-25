// SPDX-License-Identifier: MIT
// Accounts, groups, shares and directory services: nothing is changed, and
// nothing is reported that is not there. Exit 0, or the failing line.
#define API __declspec(dllimport)
#define CALL __stdcall
typedef unsigned U;
typedef const unsigned short *W;
API __declspec(noreturn) void CALL ExitProcess(U);
API U CALL NetUserAdd(W, U, const void *, U *);
API U CALL NetUserGetLocalGroups(W, W, U, U, void **, U, U *, U *);
API U CALL NetLocalGroupGetInfo(W, W, U, void **);
API U CALL NetLocalGroupAddMembers(W, W, U, const void *, U);
API U CALL NetShareGetInfo(W, W, U, void **);
API U CALL DsGetDcNameW(W, W, const void *, W, U, void **);
API int CALL ADsGetObject(W, const void *, void **); // by ordinal
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

void CALL start(void) {
    static const U dispatch[4] = {0x20400, 0, 0xc0, 0x46000000};
    void *out = (void *)1;
    U read = 7, total = 7;
    CHECK(NetUserAdd(0, 1, dispatch, 0) == 50);
    CHECK(NetUserGetLocalGroups(0, L"x", 0, 0, &out, ~0u, &read, &total) == 50 && !out && !read && !total);
    out = (void *)1;
    CHECK(NetLocalGroupGetInfo(0, L"wxe-none", 1, &out) == 2220 && !out);
    CHECK(NetLocalGroupAddMembers(0, L"wxe-none", 3, 0, 0) == 2220);
    out = (void *)1;
    CHECK(NetShareGetInfo(0, L"wxe-none", 2, &out) == 2310 && !out);
    out = (void *)1;
    CHECK(DsGetDcNameW(0, 0, 0, 0, 0, &out) == 1355 && !out);
    out = (void *)1;
    CHECK(ADsGetObject(L"WinNT://./Administrators,group", dispatch, &out) == (int)0x80005000 && !out);
    CHECK(ADsGetObject(0, dispatch, &out) == (int)0x80004003);
    ExitProcess(0);
}
