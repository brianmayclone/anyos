// SPDX-License-Identifier: MIT
// Native ARM64 PE: prove a handle round trip through the per-user hive and
// query the process identity through the same guest's token implementation.
typedef unsigned U32;
typedef unsigned short W;
typedef unsigned long long Handle;
#define IMPORT __declspec(dllimport)
IMPORT long RegCreateKeyExW(Handle, const W *, U32, W *, U32, U32, void *, Handle *, U32 *);
IMPORT long RegOpenKeyExW(Handle, const W *, U32, U32, Handle *);
IMPORT long RegSetValueExW(Handle, const W *, U32, U32, const void *, U32);
IMPORT long RegQueryValueExW(Handle, const W *, U32 *, U32 *, void *, U32 *);
IMPORT long RegGetValueW(Handle, const W *, const W *, U32, U32 *, void *, U32 *);
IMPORT long RegDeleteValueW(Handle, const W *);
IMPORT long RegDeleteKeyW(Handle, const W *);
IMPORT long RegCloseKey(Handle);
IMPORT int OpenProcessToken(Handle, U32, Handle *);
IMPORT int GetTokenInformation(Handle, U32, void *, U32, U32 *);
IMPORT int IsValidSid(const void *);
IMPORT int CloseHandle(Handle);
IMPORT __declspec(noreturn) void ExitProcess(U32);

typedef struct { const void *sid; U32 attributes; } Sid;
typedef struct { U32 count; Sid group; U32 storage[4]; } Groups;
_Static_assert(sizeof(Sid) == 16 && sizeof(Groups) == 40, "ARM64 TOKEN_GROUPS with one user SID");
IMPORT int CreateRestrictedToken(Handle, U32, U32, const Sid *, U32, const void *,
                                 U32, const Sid *, Handle *);
IMPORT int IsTokenRestricted(Handle);
IMPORT int EqualSid(const void *, const void *);
IMPORT U32 GetLastError(void);

enum { TOKEN_USER = 1, TOKEN_RESTRICTED_SIDS = 11, TOKEN_HAS_RESTRICTIONS = 21 };

// Inspect only a detached copy. Never attach it to the process or a thread.
static U32 inspect_copy(Handle copy, const Sid *self) {
    U32 bytes = 0, flag = 0;
    if (!IsTokenRestricted(copy) ||
        !GetTokenInformation(copy, TOKEN_HAS_RESTRICTIONS, &flag, sizeof flag, &bytes) ||
        bytes != sizeof flag || flag != 1) return 80;
    Groups groups;
    if (GetTokenInformation(copy, TOKEN_RESTRICTED_SIDS, 0, 0, &bytes) ||
        GetLastError() != 122 || bytes != sizeof groups) return 81;
    if (!GetTokenInformation(copy, TOKEN_RESTRICTED_SIDS, &groups, sizeof groups, &bytes) ||
        bytes != sizeof groups || groups.count != 1 || groups.group.sid != groups.storage ||
        !(groups.group.attributes & 4) || !IsValidSid(groups.group.sid) ||
        !EqualSid(groups.group.sid, self->sid)) return 82;
    struct { Sid user; U32 storage[4]; } identity;
    if (!GetTokenInformation(copy, TOKEN_USER, &identity, sizeof identity, &bytes) ||
        bytes != sizeof identity || identity.user.sid != identity.storage ||
        !EqualSid(identity.user.sid, self->sid)) return 83;
    return 42;
}

static U32 restrictions(Handle query, const void *user) {
    const Sid self = {user, 0};
    Handle source = 0, copy = 0;
    // The existing TOKEN_QUERY handle is not sufficient to duplicate.
    if (CreateRestrictedToken(query, 0, 0, 0, 0, 0, 1, &self, &copy)) {
        CloseHandle(copy);
        return 75;
    }
    if (GetLastError() != 5 || copy) return 76;
    if (!OpenProcessToken(~0ULL, 8 | 2, &source) || !source) return 77;
    U32 bytes = 0, before = 0, after = 0;
    U32 code = 78;
    if (GetTokenInformation(source, TOKEN_HAS_RESTRICTIONS, &before, sizeof before, &bytes) &&
        bytes == sizeof before && !IsTokenRestricted(source)) {
        code = 79;
        if (CreateRestrictedToken(source, 0, 0, 0, 0, 0, 1, &self, &copy) && copy &&
            copy != source && copy != query) {
            code = inspect_copy(copy, &self);
            if (!CloseHandle(copy) || IsTokenRestricted(copy) || GetLastError() != 6)
                code = 84;
            if (IsTokenRestricted(source) ||
                !GetTokenInformation(source, TOKEN_HAS_RESTRICTIONS, &after, sizeof after, &bytes) ||
                bytes != sizeof after || before != after) code = 85;
        }
    }
    if (!CloseHandle(source) || IsTokenRestricted(source) || GetLastError() != 6)
        return 86;
    return code;
}

#define ENUM_API(suffix, Char) \
    IMPORT long RegEnumKeyEx##suffix(Handle, U32, Char *, U32 *, U32 *, Char *, U32 *, U32 *); \
    IMPORT long RegEnumKey##suffix(Handle, U32, Char *, U32); \
    IMPORT long RegQueryInfoKey##suffix(Handle, Char *, U32 *, U32 *, U32 *, U32 *, U32 *, \
                                        U32 *, U32 *, U32 *, U32 *, U32 *); \
    IMPORT long RegEnumValue##suffix(Handle, U32, Char *, U32 *, U32 *, U32 *, void *, U32 *); \
    IMPORT long RegDeleteTree##suffix(Handle, const Char *)
ENUM_API(W, W);
ENUM_API(A, char);

enum { MORE = 234, END = 259, READ_KEY = 0x20019, TREE_ACCESS = 0x3001f };

static int matches(const W *wide, const char *ansi, const char *expected) {
    for (U32 i = 0;; ++i) {
        if (wide[i] != (unsigned char)expected[i] || ansi[i] != expected[i]) return 0;
        if (!expected[i]) return 1;
    }
}

static void info(Handle key, U32 keys, U32 values, U32 failure) {
    for (U32 wide = 0; wide < 2; ++wide) {
        W wc = '!';
        char ac = '!';
        U32 len = 1, children, longest, classes, count, name, data;
        long status = wide
            ? RegQueryInfoKeyW(key, &wc, &len, 0, &children, &longest, &classes,
                               &count, &name, &data, 0, 0)
            : RegQueryInfoKeyA(key, &ac, &len, 0, &children, &longest, &classes,
                               &count, &name, &data, 0, 0);
        // Both metadata APIs report the stored byte length of the UTF-16 value.
        if (status || len || (wide ? wc : ac) || children != keys || longest != keys * 6 ||
            classes || count != values || name != values * 5 || data != values * 12)
            ExitProcess(failure + wide);
    }
}

static void branch(Handle key) {
    Handle leaf;
    U32 created, value = 42;
    if (RegCreateKeyExW(key, L"Branch\\Leaf", 0, 0, 0, TREE_ACCESS, 0, &leaf, &created) ||
        created != 1 || RegSetValueExW(leaf, L"Deep", 0, 4, &value, sizeof value) ||
        RegCloseKey(leaf)) ExitProcess(90);
}

static void enumerate(Handle key) {
    W wide[8], wc = '!';
    char ansi[8], ac = '!';
    U32 n = 6, len = 0;
    if (RegQueryInfoKeyW(key, &wc, &len, 0, 0, 0, 0, 0, 0, 0, 0, 0) != MORE || wc != '!')
        ExitProcess(94);
    if (RegEnumKeyExW(key, 0, wide, &n, 0, 0, 0, 0) != MORE) ExitProcess(95);
    n = 6;
    if (RegEnumKeyExA(key, 0, ansi, &n, 0, 0, 0, 0) != MORE) ExitProcess(95);
    n = 7;
    len = 1;
    if (RegEnumKeyExW(key, 0, wide, &n, 0, &wc, &len, 0) || n != 6 || wc || len)
        ExitProcess(96);
    n = 7;
    len = 1;
    if (RegEnumKeyExA(key, 0, ansi, &n, 0, &ac, &len, 0) || n != 6 || ac || len ||
        !matches(wide, ansi, "Branch")) ExitProcess(97);
    wide[0] = ansi[0] = 0;
    if (RegEnumKeyW(key, 0, wide, 7) || RegEnumKeyA(key, 0, ansi, 7) ||
        !matches(wide, ansi, "Branch") || RegEnumKeyW(key, 1, wide, 7) != END ||
        RegEnumKeyA(key, 1, ansi, 7) != END) ExitProcess(98);

    W text[6];
    char bytes[6];
    U32 type = 0, size = 10;
    n = 6;
    if (RegEnumValueW(key, 0, wide, &n, 0, &type, text, &size) != MORE || size != 12)
        ExitProcess(99);
    n = 6;
    size = 5;
    if (RegEnumValueA(key, 0, ansi, &n, 0, &type, bytes, &size) != MORE || size != 6)
        ExitProcess(100);
    n = 6;
    size = sizeof text;
    if (RegEnumValueW(key, 0, wide, &n, 0, &type, text, &size) || n != 5 ||
        type != 1 || size != sizeof text) ExitProcess(101);
    n = 6;
    size = sizeof bytes;
    type = 0;
    if (RegEnumValueA(key, 0, ansi, &n, 0, &type, bytes, &size) || n != 5 ||
        type != 1 || size != sizeof bytes || !matches(wide, ansi, "Label") ||
        !matches(text, bytes, "Hello")) ExitProcess(102);
    n = 8;
    if (RegEnumValueW(key, 1, wide, &n, 0, 0, 0, 0) != END ||
        RegEnumValueA(key, 1, ansi, &n, 0, 0, 0, 0) != END) ExitProcess(103);
}

// Only called on a fresh key. Neither delete-tree operation reaches HKCU itself.
static void tree(Handle key) {
    branch(key);
    if (RegSetValueExW(key, L"Label", 0, 1, L"Hello", sizeof L"Hello")) ExitProcess(91);
    info(key, 1, 1, 92);
    enumerate(key);
    Handle read;
    if (RegOpenKeyExW(key, L"", 0, READ_KEY, &read) ||
        RegDeleteTreeW(read, L"Branch") != 5 || RegDeleteTreeA(read, 0) != 5 ||
        RegCloseKey(read)) ExitProcess(104);
    info(key, 1, 1, 105);
    if (RegDeleteTreeA(key, "Branch")) ExitProcess(107);
    info(key, 0, 1, 108);
    branch(key);
    // NULL clears the descendants and values, retaining this key and handle.
    if (RegDeleteTreeW(key, 0)) ExitProcess(110);
    info(key, 0, 0, 111);
}

#include "registry_hive_probe.h"

static void volatile_values(Handle parent) {
    Handle h;
    U32 created, type, size, data[160], got[160];
    for (U32 i = 0; i < 160; ++i) data[i] = i * 701;
    if (RegCreateKeyExW(parent, L"Ram", 0, 0, 1, TREE_ACCESS, 0, &h, &created) ||
        created != 1) ExitProcess(131);
    if (RegSetValueExW(h, L"Mixed", 0, 1, L"ok", 6)) ExitProcess(132);
    if (RegSetValueExW(h, L"MIXED", 0, 3, data, sizeof data)) ExitProcess(133);
    if (RegCloseKey(h) || RegOpenKeyExW(parent, L"ram", 0, TREE_ACCESS, &h)) ExitProcess(134);
    if (RegQueryValueExW(h, L"mixed", 0, &type, 0, &size) ||
        size != sizeof data || type != 3) ExitProcess(135);
    size = 4;
    got[0] = 123;
    if (RegQueryValueExW(h, L"Mixed", 0, 0, got, &size) != MORE ||
        got[0] != 123 || size != sizeof data) ExitProcess(136);
    U32 count, longest, largest;
    if (RegQueryInfoKeyW(h, 0, 0, 0, 0, 0, 0, &count, &longest, &largest, 0, 0) ||
        count != 1 || longest != 5 || largest != sizeof data) ExitProcess(142);
    W name[16];
    U32 len = 16;
    if (RegEnumValueW(h, 0, name, &len, 0, &type, got, &size) ||
        len != 5 || type != 3 || size != sizeof data) ExitProcess(137);
    for (U32 i = 0; i < 160; ++i) if (got[i] != data[i]) ExitProcess(138);
    if (RegDeleteValueW(h, L"mixed") ||
        RegQueryValueExW(h, L"Mixed", 0, 0, 0, 0) != 2) ExitProcess(139);
    if (RegSetValueExW(h, 0, 0, 3, 0, 0) ||
        RegQueryValueExW(h, L"", 0, &type, 0, &size) || type != 3 || size) ExitProcess(140);
    if (RegCloseKey(h) || RegDeleteTreeW(parent, L"Ram")) ExitProcess(141);
}

void mainCRTStartup(void) {
    const Handle user = 0xffffffff80000001ULL;
    static W path[] = L"Software\\AnyOS.WXE.ARM64-Probe-0";
    Handle key = 0;
    U32 disposition = 0, value = 0x7f348521, got = 0;
    // Only touch a key this invocation created.
    for (U32 i = 0; i < 10; ++i) {
        path[sizeof(path) / sizeof(W) - 2] = '0' + i;
        if (RegCreateKeyExW(user, path, 0, 0, 0, TREE_ACCESS, 0, &key, &disposition) || !key)
            ExitProcess(61);
        if (disposition == 1) break;
        if (RegCloseKey(key)) ExitProcess(63);
    }
    if (disposition != 1) ExitProcess(61);
    tree(key);
    shared_tree(key);
    volatile_values(key);
    if (RegSetValueExW(key, L"Probe Value", 0, 4, &value, sizeof value)) ExitProcess(62);
    if (RegCloseKey(key)) ExitProcess(63);
    if (RegOpenKeyExW(user, path, 0, 0x20019, &key)) ExitProcess(64);
    U32 size = 0, type = 0;
    if (RegQueryValueExW(key, L"probe value", 0, &type, 0, &size) || type != 4 || size != 4)
        ExitProcess(65);
    size = 2;
    if (RegQueryValueExW(key, L"Probe Value", 0, &type, &got, &size) != 234 || size != 4 || got)
        ExitProcess(66);
    if (RegQueryValueExW(key, L"Probe Value", 0, &type, &got, &size) || got != value)
        ExitProcess(67);
    got = 0;
    if (RegGetValueW(user, path, L"Probe Value", 0x10, &type, &got, &size) || got != value)
        ExitProcess(74);
    if (RegDeleteValueW(key, L"Probe Value") != 5 || RegCloseKey(key)) ExitProcess(68);
    if (RegOpenKeyExW(user, path, 0, 0x2001f, &key) ||
        RegDeleteValueW(key, L"Probe Value") || RegCloseKey(key) || RegDeleteKeyW(user, path))
        ExitProcess(69);

    Handle token = 0;
    if (!OpenProcessToken(~0ULL, 8, &token) || !token) ExitProcess(70);
    Handle buffer[16];
    size = 0;
    if (GetTokenInformation(token, 1, 0, 0, &size) || !size || size > sizeof buffer)
        ExitProcess(71);
    if (!GetTokenInformation(token, 1, buffer, sizeof buffer, &size) ||
        buffer[0] < (Handle)buffer || buffer[0] + 8 > (Handle)buffer + size ||
        !IsValidSid((void *)buffer[0])) ExitProcess(72);
    U32 code = restrictions(token, (void *)buffer[0]);
    if (!CloseHandle(token) || GetTokenInformation(token, 1, buffer, sizeof buffer, &size))
        ExitProcess(73);
    ExitProcess(code);
}
