// SPDX-License-Identifier: MIT
// Names and SIDs through the LSA, and who may open a process.
typedef __UINTPTR_TYPE__ P;
typedef unsigned u32;
typedef unsigned short u16;
typedef unsigned char u8;
#define NULL ((void *)0)
#define I __declspec(dllimport)
#define API __stdcall
typedef struct { u16 length, capacity; u16 *text; } String;
typedef struct { u32 count; struct { String name; u8 *sid; } *list; u32 capacity; } Domains;
typedef struct { u32 use; String name; int domain; } Name;
typedef struct { u32 use; u8 *sid; int domain; u32 flags; } Sid;
I void API ExitProcess(u32);
I u32 API GetLastError(void);
I u32 API GetCurrentProcessId(void);
I P API OpenProcess(u32, int, u32);
I int API CloseHandle(P);
I int API OpenProcessToken(P, u32, P *);
I int API GetTokenInformation(P, u32, void *, u32, u32 *);
I int API GetKernelObjectSecurity(P, u32, void *, u32, u32 *);
I int API IsValidSecurityDescriptor(const void *);
I u32 API LsaOpenPolicy(const String *, const void *, u32, P *);
I u32 API LsaClose(P);
I u32 API LsaFreeMemory(void *);
I u32 API LsaNtStatusToWinError(u32);
I u32 API LsaLookupSids(P, u32, void *const *, Domains **, Name **);
I u32 API LsaLookupNames2(P, u32, u32, const String *, Domains **, Sid **);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
static int same(const void *a, const void *b, u32 n) {
    const u8 *x = a, *y = b;
    while (n--) if (*x++ != *y++) return 0;
    return 1;
}
void mainCRTStartup(void) {
    static P policy, token, process;
    static u32 attributes[12], user[32], sd[64], small[4];
    static u32 admins[] = {0x201, 5u << 24, 32, 544}, nobody[] = {0x201, 5u << 24, 32, 9999};
    u32 n;
    Domains *domains;
    Name *names;
    Sid *sids;
    CHECK(LsaOpenPolicy(NULL, attributes, 0x20, &policy) == 0xc0000022 && !policy); // POLICY_CREATE_SECRET
    CHECK(!LsaOpenPolicy(NULL, attributes, 0x800, &policy) && policy);
    CHECK(OpenProcessToken((P)-1, 8, &token) && GetTokenInformation(token, 1, user, sizeof user, &n));
    void *own = *(void **)user;
    CHECK(!LsaLookupSids(policy, 2, (void *[]){own, admins}, &domains, &names));
    CHECK(names[0].use == 1 && names[0].name.length && names[0].domain == 0 && domains->count == 2);
    CHECK(names[1].use == 4 && names[1].name.length == 28 && same(names[1].name.text, L"Administrators", 28));
    CHECK(names[1].domain == 1 && domains->list[1].name.length == 14 && same(domains->list[1].name.text, L"BUILTIN", 14));
    CHECK(domains->list[1].sid[1] == 1 && *(u32 *)(domains->list[1].sid + 8) == 32);
    // The name leads back to the same SID.
    String text[] = {names[0].name, {14, 14, (u16 *)L"no-such"}};
    Domains *more;
    CHECK(LsaLookupNames2(policy, 0, 2, text, &more, &sids) == 0x107);
    CHECK(sids[0].use == 1 && same(sids[0].sid, own, 16) && sids[1].use == 8 && !sids[1].sid && sids[1].domain == -1);
    CHECK(!LsaFreeMemory(more) && !LsaFreeMemory(sids) && !LsaFreeMemory(domains) && !LsaFreeMemory(names));
    CHECK(LsaLookupSids(policy, 1, (void *[]){nobody}, &domains, &names) == 0xc0000073);
    CHECK(names->use == 8 && names->domain == -1 && !domains->count && LsaNtStatusToWinError(0xc0000073) == 1332);
    CHECK(!LsaClose(policy) && LsaClose(0) == 0xc0000008);

    CHECK((process = OpenProcess(0x20400, 0, GetCurrentProcessId())));
    for (int i = 0; i < 2; ++i) {
        P h = i ? process : (P)-1;
        CHECK(!GetKernelObjectSecurity(h, 7, small, sizeof small, &n) && GetLastError() == 122 && n > 20 && n <= sizeof sd);
        CHECK(GetKernelObjectSecurity(h, 7, sd, sizeof sd, &n) && IsValidSecurityDescriptor(sd));
        CHECK((sd[0] >> 16) == 0x8004 && same((u8 *)sd + sd[1], own, 16));
        u32 *acl = (u32 *)((u8 *)sd + sd[4]);
        CHECK(acl[1] == 2 && acl[3] == 0x1fffff && same(acl + 4, own, 16) && same(acl + 10, admins, 16));
    }
    CHECK(CloseHandle(process));
    ExitProcess(0);
}
