// SPDX-License-Identifier: MIT
// Private object security, run-time bitmaps. Exit 0, or the failing line.
typedef unsigned int u32;
typedef unsigned short u16;
typedef unsigned char u8;
#define API(type) __declspec(dllimport) type __stdcall
API(void) ExitProcess(u32);
API(u32) GetLastError(void);
API(int) CreatePrivateObjectSecurityWithMultipleInheritance(const void *, const void *, u32 **, const void *, u32, int,
                                                            u32, void *, const u32 *);
API(int) SetPrivateObjectSecurityEx(u32, const void *, u32 **, u32, const u32 *, void *);
API(int) DestroyPrivateObjectSecurity(u32 **);
API(int) CreatePrivateObjectSecurity(const void *, const void *, u32 **, int, void *, const u32 *);
API(int) SetPrivateObjectSecurity(u32, const void *, u32 **, const u32 *, void *);
API(int) GetPrivateObjectSecurity(const void *, u32, u32 *, u32, u32 *);
API(int) OpenProcessToken(void *, u32, void **);
API(void *) GetCurrentProcess(void);
API(int) CloseHandle(void *);
API(int) IsValidSecurityDescriptor(const void *);
API(u32) RtlNumberOfSetBits(const void *);
API(u32) RtlFindNextForwardRunClear(const void *, u32, u32 *);

#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define make CreatePrivateObjectSecurityWithMultipleInheritance
enum { REGISTRY = 0x1078, AUTO = 0x1079 };
#define SID(authority, value) 0x00000101, (authority) << 24, (value)
#define ACE(type, flags, mask, authority, value) (type) | (flags) << 8 | 20 << 16, (mask), SID(authority, value)
#define SYSTEM_SID SID(5, 18)
#define USERS_SID SID(5, 11)

static const u32 mapping[4] = {0x20019, 0x20006, 0x20019, 0xf003f};
// Two entries: SYSTEM for the key and its children, CREATOR OWNER for children.
static const u32 parent[] = {0x80040001, 20, 32, 0, 44, SYSTEM_SID, SYSTEM_SID, 48 << 16 | 2, 2,
                             ACE(0, 2, 0xf003f, 5, 18), ACE(0, 10, 0x10000000, 3, 0)};
static const u32 creator[] = {0x80040001, 20, 32, 0, 44, USERS_SID, SYSTEM_SID, 48 << 16 | 2, 2,
                              ACE(0, 0, 0x80000000, 1, 0), ACE(1, 16, 2, 5, 11)};
static const u32 closed[] = {0x90040001, 20, 32, 0, 44, USERS_SID, SYSTEM_SID, 28 << 16 | 2, 1, ACE(0, 2, 1, 1, 0)};
static const u32 ownerless[] = {0x80040001, 0, 0, 0, 20, 28 << 16 | 2, 1, ACE(0, 0, 1, 1, 0)};
static const u32 null_dacl[] = {0x80040001, 20, 0, 0, 0, USERS_SID};
static const u32 audit[] = {0x80100001, 0, 0, 20, 0, 28 << 16 | 2, 1, ACE(2, 0x42, 0x10000000, 1, 0)};

static u32 entries(const u32 *sd) { return *(const u32 *)((const u8 *)sd + sd[4] + 4) & 0xffff; }
static const u32 *entry(const u32 *sd, u32 index) {
    const u8 *at = (const u8 *)sd + sd[4] + 8;
    while (index--) at += ((const u16 *)at)[1];
    return (const u32 *)at;
}
static int is(const u32 *ace, u32 head, u32 mask, u32 authority, u32 value) {
    return ace[0] == (head | 20 << 16) && ace[1] == mask && ace[3] == authority << 24 && ace[4] == value;
}
static u32 owner(const u32 *sd) { return *(const u32 *)((const u8 *)sd + sd[1] + 8); }

void __stdcall start(void) {
    u32 *sd = 0;
    // No creator: the key entry is inherited, the creator entry splits in two.
    CHECK(make(parent, 0, &sd, 0, 0, 1, AUTO, 0, mapping) && IsValidSecurityDescriptor(sd));
    CHECK(sd[0] == 0x84040001 && owner(sd) == 18 && entries(sd) == 3);
    CHECK(is(entry(sd, 0), 0x1200, 0xf003f, 5, 18));
    CHECK(is(entry(sd, 1), 0x1000, 0xf003f, 5, 18));
    CHECK(is(entry(sd, 2), 0x1a00, 0x10000000, 3, 0));
    CHECK(DestroyPrivateObjectSecurity(&sd) && !sd);
    // The creator's owner and list win. Generic rights become specific ones.
    CHECK(make(parent, creator, &sd, 0, 0, 1, REGISTRY, 0, mapping));
    CHECK(sd[0] == 0x80040001 && owner(sd) == 11 && entries(sd) == 2);
    CHECK(is(entry(sd, 0), 0, 0x20019, 1, 0) && is(entry(sd, 1), 0x1001, 2, 5, 11));
    // A new list replaces the old one; owner and group stay.
    CHECK(SetPrivateObjectSecurityEx(4, closed, &sd, 8, mapping, 0) && IsValidSecurityDescriptor(sd));
    CHECK(sd[0] == 0x90040001 && owner(sd) == 11 && entries(sd) == 1 && is(entry(sd, 0), 0x200, 1, 1, 0));
    CHECK(SetPrivateObjectSecurityEx(1, parent, &sd, 8, mapping, 0) && owner(sd) == 18 && entries(sd) == 1);
    u32 *before = sd;
    CHECK(!SetPrivateObjectSecurityEx(1, ownerless, &sd, 8, mapping, 0) && GetLastError() == 1307 && sd == before);
    CHECK(SetPrivateObjectSecurityEx(8, audit, &sd, 8, mapping, 0) && (sd[0] >> 16 & 0x10) && sd[3] && entries(sd) == 1);
    CHECK(((const u32 *)((const u8 *)sd + sd[3]))[3] == 0xf003f);
    CHECK(DestroyPrivateObjectSecurity(&sd));
    // Automatic inheritance: own entries first, then the parent's.
    CHECK(make(parent, creator, &sd, 0, 0, 1, AUTO, 0, mapping) && entries(sd) == 4 && sd[0] == 0x84040001);
    CHECK(is(entry(sd, 0), 0, 0x20019, 1, 0) && is(entry(sd, 1), 0x1200, 0xf003f, 5, 18));
    CHECK(is(entry(sd, 2), 0x1000, 0xf003f, 5, 11));
    CHECK(SetPrivateObjectSecurityEx(4, ownerless, &sd, 9, mapping, 0) && entries(sd) == 4);
    CHECK(is(entry(sd, 0), 0, 1, 1, 0) && is(entry(sd, 1), 0x1200, 0xf003f, 5, 18));
    CHECK(DestroyPrivateObjectSecurity(&sd));
    // A protected list takes nothing from the parent.
    CHECK(make(parent, closed, &sd, 0, 0, 1, AUTO, 0, mapping) && entries(sd) == 1 && sd[0] == 0x94040001);
    CHECK(DestroyPrivateObjectSecurity(&sd));
    // Missing owners come from the parent, a null list stays null.
    CHECK(make(parent, ownerless, &sd, 0, 0, 1, REGISTRY, 0, mapping) && owner(sd) == 18 && entries(sd) == 1);
    CHECK(DestroyPrivateObjectSecurity(&sd));
    CHECK(make(parent, null_dacl, &sd, 0, 0, 1, REGISTRY, 0, mapping) && sd[0] == 0x80040001 && !sd[4]);
    CHECK(DestroyPrivateObjectSecurity(&sd));
    CHECK(!make(0, ownerless, &sd, 0, 0, 1, REGISTRY, 0, mapping) && !sd);

    static const u32 words[] = {0xffff00f0, 0xffffffff, 0x00000003};
    struct { u32 size; const u32 *words; } map = {70, words};
    u32 at = 0;
    CHECK(RtlNumberOfSetBits(&map) == 20 + 32 + 2);
    CHECK(RtlFindNextForwardRunClear(&map, 0, &at) == 4 && at == 0);
    CHECK(RtlFindNextForwardRunClear(&map, 4, &at) == 8 && at == 8);
    CHECK(RtlFindNextForwardRunClear(&map, 10, &at) == 6 && at == 10);
    CHECK(RtlFindNextForwardRunClear(&map, 16, &at) == 4 && at == 66);
    map.size = 66;
    CHECK(!RtlFindNextForwardRunClear(&map, 16, &at) && RtlNumberOfSetBits(&map) == 54);
    // Owner, group and access list of a new object come from the token.
    void *token = 0;
    u32 bytes = 0, part[64];
    CHECK(OpenProcessToken(GetCurrentProcess(), 0xa, &token));
    sd = 0;
    CHECK(!CreatePrivateObjectSecurity(0, 0, &sd, 0, 0, mapping) && GetLastError() == 1008 && !sd);
    CHECK(CreatePrivateObjectSecurity(0, 0, &sd, 0, token, mapping) && IsValidSecurityDescriptor(sd));
    CHECK(sd[1] && sd[2] && sd[4] && entries(sd));
    CHECK(!GetPrivateObjectSecurity(sd, 1, 0, 0, &bytes) && GetLastError() == 122 && bytes > 20 && bytes <= sizeof part);
    CHECK(GetPrivateObjectSecurity(sd, 1, part, sizeof part, &bytes) && part[1] && !part[2] && !part[4]);
    CHECK(owner(part) == owner(sd));
    CHECK(SetPrivateObjectSecurity(4, ownerless, &sd, mapping, token) && entries(sd) == 1);
    CHECK(!SetPrivateObjectSecurity(8, audit, &sd, mapping, token) && GetLastError() == 1314);
    CHECK(DestroyPrivateObjectSecurity(&sd) && CloseHandle(token));
    ExitProcess(0);
}
