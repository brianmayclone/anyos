// SPDX-License-Identifier: MIT
// Names of local SIDs, with the usual size query first. Exit 0, or the failing line.
typedef unsigned int u32;
typedef unsigned short u16;
typedef __UINTPTR_TYPE__ H;
#define API(type) __declspec(dllimport) type __stdcall
API(void) ExitProcess(u32);
API(u32) GetLastError(void);
API(void) SetLastError(u32);
API(int) LookupAccountSidW(const u16 *, const void *, u16 *, u32 *, u16 *, u32 *, u32 *);
API(int) OpenProcessToken(H, u32, H *);
API(int) GetTokenInformation(H, u32, void *, u32, u32 *);
API(int) GetUserNameW(u16 *, u32 *);
API(int) GetComputerNameW(u16 *, u32 *);

#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static int same(const u16 *a, const u16 *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}

void start(void) {
    static u16 name[257], domain[257], user[257], host[257];
    static H owner[32];
    u32 n = 0, m = 0, a = 257, b = 257, use = 0, size;
    H token;
    CHECK(OpenProcessToken((H)-1, 8, &token));
    CHECK(GetTokenInformation(token, 1, owner, sizeof owner, &size));
    CHECK(GetUserNameW(user, &a) && GetComputerNameW(host, &b));
    const void *sid = (const void *)owner[0];

    SetLastError(1722);
    CHECK(!LookupAccountSidW(0, sid, 0, &n, 0, &m, &use) && GetLastError() == 122);
    CHECK(n == a && m == b + 1);
    CHECK(LookupAccountSidW(0, sid, name, &n, domain, &m, &use));
    CHECK(n + 1 == a && m == b && use == 1 && same(user, name) && same(host, domain));

    u32 group[] = {0x201, 5u << 24, 32, 544};
    n = m = 257;
    CHECK(LookupAccountSidW(0, group, name, &n, domain, &m, &use) && use == 4);
    CHECK(same(name, L"Administrators") && same(domain, L"BUILTIN"));
    group[3] = 123456;
    CHECK(!LookupAccountSidW(0, group, name, &n, domain, &m, &use) && GetLastError() == 1332);
    CHECK(!LookupAccountSidW(L"remote", sid, name, &n, domain, &m, &use) && GetLastError() == 50);
    ExitProcess(0);
}
