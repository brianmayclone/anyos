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

void mainCRTStartup(void) {
    const Handle user = 0xffffffff80000001ULL;
    static W path[] = L"Software\\AnyOS.WXE.ARM64-Probe-0";
    Handle key = 0;
    U32 disposition = 0, value = 0x7f348521, got = 0;
    // Only touch a key this invocation created.
    for (U32 i = 0; i < 10; ++i) {
        path[sizeof(path) / sizeof(W) - 2] = '0' + i;
        if (RegCreateKeyExW(user, path, 0, 0, 0, 0x2001f, 0, &key, &disposition) || !key)
            ExitProcess(61);
        if (disposition == 1) break;
        if (RegCloseKey(key)) ExitProcess(63);
    }
    if (disposition != 1) ExitProcess(61);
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
