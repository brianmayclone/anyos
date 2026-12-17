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
