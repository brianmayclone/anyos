// SPDX-License-Identifier: MIT
// Access lists of registry keys: defaults, inheritance, storage and refusal
// of lists that would not be in force. Run as administrator. Exit 0, or the line.
typedef unsigned int u32;
typedef unsigned short u16;
typedef unsigned char u8;
typedef void *H;
#define API(type) __declspec(dllimport) type __stdcall
API(void) ExitProcess(u32);
API(H) LocalFree(H);
API(long) RegCreateKeyExW(H, const u16 *, u32, u16 *, u32, u32, void *, H *, u32 *);
API(long) RegOpenKeyExW(H, const u16 *, u32, u32, H *);
API(long) RegCloseKey(H);
API(long) RegSetValueExW(H, const u16 *, u32, u32, const void *, u32);
API(long) RegQueryInfoKeyW(H, u16 *, u32 *, u32 *, u32 *, u32 *, u32 *, u32 *, u32 *, u32 *, u32 *, u32 *);
API(long) RegDeleteKeyW(H, const u16 *);
API(long) RegGetKeySecurity(H, u32, void *, u32 *);
API(long) RegSetKeySecurity(H, u32, void *);
API(u32) GetSecurityInfo(H, u32, u32, void **, void **, void **, void **, void **);
API(u32) GetNamedSecurityInfoW(const u16 *, u32, u32, void **, void **, void **, void **, void **);
API(u32) SetNamedSecurityInfoW(u16 *, u32, u32, void *, void *, void *, void *);
API(int) InitializeAcl(void *, u32, u32);
API(int) AddAccessAllowedAceEx(void *, u32, u32, u32, const void *);
API(int) InitializeSecurityDescriptor(void *, u32);
API(int) SetSecurityDescriptorDacl(void *, int, void *, int);
API(int) IsValidSecurityDescriptor(const void *);

#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define HKLM ((H)(__INTPTR_TYPE__)(int)0x80000002)
#define HKCU ((H)(__INTPTR_TYPE__)(int)0x80000001)
static const u32 interactive[] = {0x101, 0x05000000, 4}, system[] = {0x101, 0x05000000, 18},
    admins[] = {0x201, 0x05000000, 32, 544}, users[] = {0x201, 0x05000000, 32, 545};

static int same(const u32 *a, const u32 *b) {
    for (u32 i = 0; i < 2 + (b[0] >> 8 & 255); ++i)
        if (a[i] != b[i]) return 0;
    return 1;
}
// The flags of the entry for one account with these rights, or -1
static int entry(const u8 *acl, const u32 *id, u32 mask) {
    const u8 *ace = acl + 8;
    for (u32 i = 0; i < *(const u16 *)(acl + 4); ++i, ace += *(const u16 *)(ace + 2))
        if (!ace[0] && *(const u32 *)(ace + 4) == mask && same((const u32 *)(ace + 8), id)) return ace[1];
    return -1;
}
static void remove(void) {
    RegDeleteKeyW(HKLM, L"Software\\WxeKeySecurity\\Below\\Deep");
    RegDeleteKeyW(HKLM, L"Software\\WxeKeySecurity\\Below");
    RegDeleteKeyW(HKLM, L"Software\\WxeKeySecurity");
}
void __stdcall start(void) {
    static u16 name[] = L"MACHINE\\Software\\WxeKeySecurity";
    H key, below, deep;
    void *sd, *dacl, *owner;
    u8 list[512];
    u32 n;
    remove();
    CHECK(!RegCreateKeyExW(HKLM, L"Software\\WxeKeySecurity", 0, 0, 0, 0xf003f, 0, &key, 0));

    // What a new key takes over
    CHECK(!GetSecurityInfo(key, 4, 5, &owner, 0, &dacl, 0, &sd) && IsValidSecurityDescriptor(sd));
    CHECK(same(owner, admins) && entry(dacl, users, 0x20019) == 0x12 && entry(dacl, system, 0xf003f) == 0x12);
    LocalFree(sd);
    n = 0;
    CHECK(RegGetKeySecurity(key, 4, 0, &n) == 122 && n > 20 && n <= sizeof list);
    CHECK(!RegGetKeySecurity(key, 4, list, &n) && IsValidSecurityDescriptor(list));

    // Add a right for the keys below
    CHECK(!GetNamedSecurityInfoW(name, 4, 4, 0, 0, &dacl, 0, &sd));
    u8 grown[512];
    CHECK(InitializeAcl(grown, sizeof grown, 2));
    CHECK(AddAccessAllowedAceEx(grown, 2, 0xb, 0x2001f, interactive));
    LocalFree(sd);
    CHECK(!SetNamedSecurityInfoW(name, 4, 4, 0, 0, grown, 0));
    CHECK(!GetNamedSecurityInfoW(name, 4, 4, 0, 0, &dacl, 0, &sd));
    CHECK(entry(dacl, interactive, 0x2001f) == 0xb && entry(dacl, admins, 0xf003f) == 0x12);
    LocalFree(sd);
    CHECK(!RegCreateKeyExW(HKLM, L"Software\\WxeKeySecurity\\Below\\Deep", 0, 0, 0, 0xf003f, 0, &deep, 0));
    CHECK(!RegOpenKeyExW(key, L"Below", 0, 0xf003f, &below));
    CHECK(!GetSecurityInfo(deep, 4, 4, 0, 0, &dacl, 0, &sd));
    CHECK(entry(dacl, interactive, 0x2001f) == 0x13 && entry(dacl, users, 0x20019) == 0x12);
    LocalFree(sd);

    // The list is no value and no key
    u32 keys = 9, values = 9;
    CHECK(!RegQueryInfoKeyW(key, 0, 0, 0, &keys, 0, 0, &values, 0, 0, 0, 0) && keys == 1 && !values);

    // Administrators keep full access here, so a list without them is refused
    u8 only[256], absolute[40];
    CHECK(InitializeAcl(only, sizeof only, 2) && AddAccessAllowedAceEx(only, 2, 2, 0x20019, users));
    CHECK(SetNamedSecurityInfoW(name, 4, 0x80000004u, 0, 0, only, 0) == 50);
    CHECK(InitializeSecurityDescriptor(absolute, 1) && SetSecurityDescriptorDacl(absolute, 1, only, 0));
    CHECK(RegSetKeySecurity(below, 4, absolute) == 50);
    // A full list by handle
    CHECK(AddAccessAllowedAceEx(only, 2, 2, 0xf003f, admins) && AddAccessAllowedAceEx(only, 2, 2, 0xf003f, system));
    CHECK(!RegSetKeySecurity(below, 4, absolute));
    CHECK(!GetSecurityInfo(deep, 4, 4, 0, 0, &dacl, 0, &sd));
    CHECK(entry(dacl, interactive, 0x2001f) == -1 && entry(dacl, users, 0x20019) == 0x12);
    LocalFree(sd);

    // The rights of the handle count
    H reader;
    CHECK(!RegOpenKeyExW(HKLM, L"Software\\WxeKeySecurity", 0, 1, &reader));
    n = sizeof list;
    CHECK(RegGetKeySecurity(reader, 4, list, &n) == 5 && RegSetKeySecurity(reader, 4, absolute) == 5);
    CHECK(!RegCloseKey(reader) && !RegCreateKeyExW(HKCU, L"Software", 0, 0, 0, 0x20019, 0, &reader, 0));
    n = sizeof list;
    CHECK(!RegGetKeySecurity(reader, 7, list, &n) && IsValidSecurityDescriptor(list));
    CHECK(RegGetKeySecurity(reader, 8, list, &n) == 1314);
    RegCloseKey(reader), RegCloseKey(deep), RegCloseKey(below), RegCloseKey(key);
    remove();
    CHECK(RegOpenKeyExW(HKLM, L"Software\\WxeKeySecurity", 0, 1, &reader) == 2);
    ExitProcess(0);
}
