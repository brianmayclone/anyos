// SPDX-License-Identifier: MIT
// A query-only view of the current anyOS process identity. Token handles
// never grant a permission, and cannot be used to impersonate anyone.
#include "runtime.h"
extern void *malloc(size_t);
extern void free(void *);
enum { BASE = 0x5a000000, MAX_TOKENS = 32 };
static struct {
    u32 handle, principal, rights, type;
} tokens[MAX_TOKENS];
static u32 generation;
static int error(u32 code) {
    SetLastError(code);
    return 0;
}

static int allocate(u32 identity, u32 rights, u32 type, u32 *out) {
    for (unsigned i = 0; i < MAX_TOKENS; i++) {
        u32 handle = BASE + (generation++ & 0xffffff);
        unsigned idx = handle % MAX_TOKENS;
        if (tokens[idx].handle)
            continue;
        tokens[idx].principal = identity;
        tokens[idx].rights = rights;
        tokens[idx].type = type;
        *out = tokens[idx].handle = handle;
        return 1;
    }
    return error(4);
}
int WIN(OpenProcessToken, 12) OpenProcessToken(u32 process, u32 rights, u32 *out) {
    if (!out)
        return error(87);
    *out = 0;
    if (process != UINT32_MAX)
        return error(6);
    if (!(rights & 10) || (rights & ~0x2000au))
        return error(5);
    u32 identity;
    if (!wxe_call(0x2aa, U(&identity), 0, 0, 0))
        return error(5);
    return allocate(identity, rights, 1, out);
}
// SecurityIdentification duplicates can be used to query membership.
// They have no authority to become a thread's effective identity.
int WIN(DuplicateToken, 12) DuplicateToken(u32 handle, u32 level, u32 *out) {
    if (!out || level > 3)
        return error(87);
    *out = 0;
    unsigned idx = handle % MAX_TOKENS;
    if (!handle || tokens[idx].handle != handle)
        return error(6);
    if (!(tokens[idx].rights & 2))
        return error(5);
    if (level != 1)
        return error(1346);
    return allocate(tokens[idx].principal, 8, 2, out);
}
int close_token(u32 handle) {
    unsigned idx = handle % MAX_TOKENS;
    if (tokens[idx].handle != handle)
        return error(6);
    tokens[idx].handle = 0;
    return 1;
}

static void sid(u32 *out, u8 authority, u32 kind, u32 number) {
    out[0] = 0x201;
    out[1] = (u32)authority << 24;
    out[2] = kind;
    out[3] = number;
}
int WIN(GetTokenInformation, 20) GetTokenInformation(u32 h, u32 kind, u32 *out, u32 cap, u32 *length) {
    unsigned idx = h % MAX_TOKENS;
    if (!h || tokens[idx].handle != h)
        return error(6);
    if (!(tokens[idx].rights & 8))
        return error(5);
    if (!length)
        return error(87);
    u32 value = tokens[idx].principal, uid = value & 65535, gid = value >> 16;
    u32 groups = uid == 0 ? 2 : 1;
    switch (kind) {
    case 1:
        *length = 24;
        break; // TOKEN_USER
    case 2:
        *length = 4 + 24 * groups;
        break;
    case 4:
    case 5:
        *length = 20;
        break;
    case 9:
        if (tokens[idx].type != 2)
            return error(87);
        *length = 4;
        break;
    case 3:
    case 8:
    case 18:
    case 20:
    case 29:
        *length = 4;
        break;
    default:
        return error(50);
    }
    if (!out || cap < *length)
        return error(122);
    switch (kind) {
    case 1:
        out[0] = U(out + 2);
        out[1] = 0;
        sid(out + 2, 22, 1, uid);
        break;
    case 2: {
        out[0] = groups;
        u32 *ids = out + 1 + 2 * groups;
        out[1] = U(ids);
        out[2] = 7;
        sid(ids, 22, 2, gid);
        if (!uid) {
            out[3] = U(ids + 4);
            out[4] = 7;
            sid(ids + 4, 5, 32, 544);
        }
        break;
    }
    case 4:
        out[0] = U(out + 1);
        sid(out + 1, 22, 1, uid);
        break;
    case 5:
        out[0] = U(out + 1);
        sid(out + 1, 22, 2, gid);
        break;
    case 8:
        out[0] = tokens[idx].type;
        break;
    case 9:
    case 18:
        out[0] = 1;
        break; // SecurityIdentification or TokenElevationTypeDefault
    case 20:
        out[0] = uid == 0;
        break;
    default:
        out[0] = 0;
        break; // no NT privileges or AppContainer
    }
    return 1;
}
int WIN(AllocateAndInitializeSid, 44)
    AllocateAndInitializeSid(const u8 *authority, u8 count, u32 a, u32 b, u32 c, u32 d, u32 e, u32 f, u32 g,
                             u32 h, u8 **result) {
    if (!result || !authority || count > 8)
        return error(87);
    const u32 subs[] = {a, b, c, d, e, f, g, h};
    u8 *s = malloc(8 + 4 * count);
    if (!s)
        return error(8);
    s[0] = 1;
    s[1] = count;
    for (unsigned i = 0; i < 6; i++)
        s[2 + i] = authority[i];
    for (unsigned i = 0; i < count; i++)
        ((u32 *)s)[2 + i] = subs[i];
    *result = s;
    return 1;
}
int WIN(EqualSid, 8) EqualSid(const u8 *a, const u8 *b) {
    if (!a || !b || a[0] != 1 || a[1] > 15 || a[1] != b[1])
        return 0;
    for (unsigned i = 0; i < 8u + 4u * a[1]; i++)
        if (a[i] != b[i])
            return 0;
    return 1;
}
void *WIN(FreeSid, 4) FreeSid(void *s) {
    if (s)
        free(s);
    return NULL;
}

// There is no impersonation token on an anyOS worker. All authority
// remains with the process principal, including after RevertToSelf.
int WIN(OpenThreadToken, 16) OpenThreadToken(u32 thread, u32 access, int self, u32 *out) {
    (void)access;
    (void)self;
    if (!out)
        return error(87);
    *out = 0;
    return error(thread == UINT32_MAX - 1 ? 1008 : 6);
}
int WIN(RevertToSelf, 0) RevertToSelf(void) {
    u32 identity;
    return wxe_call(0x2aa, U(&identity), 0, 0, 0) ? 1 : error(5);
}
int WIN(IsValidSid, 4) IsValidSid(const u8 *s) { return s && s[0] == 1 && s[1] <= 15; }
u32 WIN(GetLengthSid, 4) GetLengthSid(const u8 *s) { return IsValidSid(s) ? 8 + 4 * s[1] : error(1337); }
u8 *WIN(GetSidSubAuthorityCount, 4) GetSidSubAuthorityCount(u8 *s) {
    if (!IsValidSid(s)) {
        error(1337);
        return NULL;
    }
    return s + 1;
}
u32 *WIN(GetSidSubAuthority, 8) GetSidSubAuthority(u8 *s, u32 index) {
    if (!IsValidSid(s) || index >= s[1]) {
        error(87);
        return NULL;
    }
    return (u32 *)(s + 8 + 4 * index);
}
int WIN(CopySid, 12) CopySid(u32 cap, u8 *out, const u8 *src) {
    u32 n = GetLengthSid(src);
    if (!n)
        return 0;
    if (!out || cap < n)
        return error(122);
    for (u32 i = 0; i < n; i++)
        out[i] = src[i];
    return 1;
}

// Construct the absolute NT SIDs that do not require a domain. Creating
// a well-known identifier does not give the process membership in it.
int WIN(CreateWellKnownSid, 16) CreateWellKnownSid(u32 kind, const u8 *domain, u32 *out, u32 *cap) {
    if (!cap || domain)
        return error(87);
    u32 tmp[4] = {0};
    static const u8 nt[] = {1, 2, 3, 4, 6, 7, 8, 9, 10, 11, 12, 13, 14};
    static const u16 aliases[] = {544, 545, 546, 547, 548, 549, 550, 551, 552, 554, 555, 556};
    if (kind < 3)
        sid(tmp, kind, 0, 0);
    else if (kind <= 6)
        sid(tmp, 3, kind - 3, 0);
    else if (kind == 7)
        sid(tmp, 5, 0, 0);
    else if (kind <= 20)
        sid(tmp, 5, nt[kind - 8], 0);
    else if (kind >= 22 && kind <= 24)
        sid(tmp, 5, kind - 4, 0);
    else if (kind == 25)
        sid(tmp, 5, 32, 0);
    else if (kind >= 26 && kind <= 37)
        sid(tmp, 5, 32, aliases[kind - 26]);
    else
        return error(87);
    if (kind < 26)
        tmp[0] = kind == 7 ? 1 : 0x101;
    u32 size = GetLengthSid((const u8 *)tmp), available = *cap;
    *cap = size;
    return CopySid(available, (u8 *)out, (const u8 *)tmp);
}

int WIN(CheckTokenMembership, 12) CheckTokenMembership(u32 h, const u8 *group, int *member) {
    if (!member)
        return error(87);
    *member = 0;
    if (!IsValidSid(group))
        return error(1337);
    u32 identity;
    if (!h) {
        if (!wxe_call(0x2aa, U(&identity), 0, 0, 0))
            return error(5);
    } else {
        unsigned idx = h % MAX_TOKENS;
        if (tokens[idx].handle != h)
            return error(6);
        if (tokens[idx].type != 2 || !(tokens[idx].rights & 8))
            return error(1349);
        identity = tokens[idx].principal;
    }
    u32 tmp[4];
    sid(tmp, 22, 2, identity >> 16);
    if (EqualSid(group, (const u8 *)tmp))
        *member = 1;
    sid(tmp, 22, 1, identity & 65535);
    if (EqualSid(group, (const u8 *)tmp))
        *member = 1;
    sid(tmp, 5, 32, 544);
    if (!(identity & 65535) && EqualSid(group, (const u8 *)tmp))
        *member = 1;
    sid(tmp, 1, 0, 0);
    tmp[0] = 0x101;
    if (EqualSid(group, (const u8 *)tmp))
        *member = 1;
    return 1;
}

int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
static int identity_name(u16 *out, u32 *size, int user, int qualified) {
    if (!size)
        return error(87);
    char bytes[514];
    u32 n = 0;
    if (!user || qualified) {
        n = wxe_call(0x2ac, U(bytes), 256, 0, 0);
        if (!n || n > 256)
            return error(1355);
        // The local computer component excludes the DNS suffix.
        for (u32 i = 0; i < n; i++) {
            if (bytes[i] == '.') {
                n = i;
                break;
            }
            if (bytes[i] >= 'a' && bytes[i] <= 'z')
                bytes[i] -= 32;
        }
        if (!n)
            return error(1355);
        if (qualified)
            bytes[n++] = '\\';
    }
    if (user) {
        u32 count = wxe_call(0x2ab, U(bytes + n), 256, 0, 0);
        if (!count || count > 256)
            return error(1332);
        n += count;
    }
    bytes[n] = 0;
    int units = MultiByteToWideChar(65001, 0, bytes, -1, NULL, 0);
    if (!units)
        return 0;
    if (!out || *size < (u32)units) {
        *size = units;
        return error(qualified ? 234 : (user ? 122 : 111));
    }
    if (MultiByteToWideChar(65001, 0, bytes, -1, out, units) != units)
        return 0;
    *size = units - (!user || qualified);
    return 1;
}
int WIN(GetComputerNameW, 8) GetComputerNameW(u16 *out, u32 *size) { return identity_name(out, size, 0, 0); }
int WIN(GetUserNameW, 8) GetUserNameW(u16 *out, u32 *size) { return identity_name(out, size, 1, 0); }
u8 WIN(GetUserNameExW, 12) GetUserNameExW(int format, u16 *out, u32 *size) {
    // A non-domain account has no principal name or AD attributes.
    if (format != 2)
        return error(1332);
    return identity_name(out, size, 1, 1);
}
