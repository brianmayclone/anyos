// SPDX-License-Identifier: MIT
// SDDL revision 1 -> SECURITY_DESCRIPTOR_RELATIVE. This is a binary
// conversion only. Access checks remain with the API consuming the result.
#include "sddl.h"

enum {
    INVALID_PARAMETER = 87, UNKNOWN_REVISION = 1305, NONE_MAPPED = 1332,
    INVALID_ACL = 1336, INVALID_SID = 1337, INVALID_DESCRIPTOR = 1338,
    NOT_SUPPORTED = 50, NO_MEMORY = 8
};
static int fail(u32 code) {
    SetLastError(code);
    return 0;
}

// WXE TOKEN_USER uses S-1-22-1-uid. LA is the local administrator
// account (uid 0), independent of the identity of the caller.
const Alias wxe_sddl_aliases[] = {
    {"LA", 22, 2, 1, 0}, {"WD", 1, 1, 0, 0}, {"CO", 3, 1, 0, 0},
    {"CG", 3, 1, 1, 0}, {"OW", 3, 1, 4, 0}, {"NU", 5, 1, 2, 0},
    {"IU", 5, 1, 4, 0}, {"SU", 5, 1, 6, 0}, {"AN", 5, 1, 7, 0},
    {"AU", 5, 1, 11, 0}, {"RC", 5, 1, 12, 0}, {"SY", 5, 1, 18, 0},
    {"LS", 5, 1, 19, 0}, {"NS", 5, 1, 20, 0}, {"BA", 5, 2, 32, 544},
    {"BU", 5, 2, 32, 545}, {"BG", 5, 2, 32, 546}, {"PU", 5, 2, 32, 547},
    {"AC", 15, 2, 2, 1}, {"LW", 16, 1, 4096, 0}, {"ME", 16, 1, 8192, 0},
    {"HI", 16, 1, 12288, 0}, {"SI", 16, 1, 16384, 0}, {"", 0, 0, 0, 0},
};
static int take(const u16 **input, const char *token) {
    const u16 *p = *input;
    while (*token)
        if (*p++ != (u8)*token++)
            return 0;
    *input = p;
    return 1;
}
// SID_IDENTIFIER_AUTHORITY is six bytes. Its hexadecimal form can use
// all 48 bits. Decimal authority, RIDs and access masks are DWORDs.
static int number(const u16 **input, u32 *out, u16 *authority_hi) {
    const u16 *p = *input;
    u32 radix = take(&p, "0x") || take(&p, "0X") ? 16 : 10;
    const u16 *first = p;
    u32 n = 0, hi = 0;
    while (*p) {
        u32 d = *p - '0';
        if (d >= 10) {
            d = (*p | 32u) - 'a';
            if (d >= 6)
                break;
            d += 10;
        }
        if (d >= radix)
            break;
        if (authority_hi && radix == 16) {
            hi = (hi << 4) | (n >> 28);
            if (hi > UINT16_MAX)
                return 0;
        } else if (n > (UINT32_MAX - d) / radix)
            return 0;
        n = n * radix + d;
        ++p;
    }
    if (p == first)
        return 0;
    *input = p;
    *out = n;
    if (authority_hi)
        *authority_hi = hi;
    return 1;
}
static u32 parse_sid(const u16 **p, Sid *sid) {
    sid->revision = 1;
    sid->count = 0;
    for (unsigned j = 0; j < 6; ++j)
        sid->authority[j] = 0;
    if (!take(p, "S-")) {
        for (const Alias *a = wxe_sddl_aliases; *a->name; ++a) {
            if (take(p, a->name)) {
                sid->authority[5] = a->authority;
                sid->count = a->count;
                sid->rid[0] = a->a;
                sid->rid[1] = a->b;
                return 0;
            }
        }
        return NONE_MAPPED;
    }
    u32 authority;
    u16 high;
    if (!take(p, "1-") || !number(p, &authority, &high))
        return INVALID_SID;
    sid->authority[0] = high >> 8;
    sid->authority[1] = high;
    for (unsigned j = 0; j < 4; ++j)
        sid->authority[5 - j] = authority >> (8 * j);
    while (take(p, "-")) {
        if (sid->count == 15 || !number(p, &sid->rid[sid->count], NULL))
            return INVALID_SID;
        ++sid->count;
    }
    return 0;
}

const Mask wxe_sddl_flags[] = {
    {"OI", 1}, {"CI", 2}, {"NP", 4}, {"IO", 8}, {"ID", 16}, {"SA", 64}, {"FA", 128}, {"", 0}
};
const Mask wxe_sddl_rights[] = {
    {"GA", 0x10000000}, {"GX", 0x20000000}, {"GW", 0x40000000}, {"GR", 0x80000000},
    {"SD", 0x10000}, {"RC", 0x20000}, {"WD", 0x40000}, {"WO", 0x80000},
    {"CC", 1}, {"DC", 2}, {"LC", 4}, {"SW", 8}, {"RP", 16}, {"WP", 32},
    {"DT", 64}, {"LO", 128}, {"CR", 256}, {"FA", 0x1f01ff}, {"FR", 0x120089},
    {"FW", 0x120116}, {"FX", 0x1200a0}, {"KA", 0xf003f}, {"KR", 0x20019},
    {"KW", 0x20006}, {"KX", 0x20019}, {"", 0}
};
const Mask wxe_sddl_mandatory[] = {{"NW", 1}, {"NR", 2}, {"NX", 4}, {"", 0}};
static int mask(const u16 **p, const Mask *table, u32 *out) {
    *out = 0;
    if (table != wxe_sddl_flags && **p >= '0' && **p <= '9')
        return number(p, out, NULL) && take(p, ";");
    while (!take(p, ";")) {
        const Mask *m = table;
        while (*m->name && !take(p, m->name))
            ++m;
        if (!*m->name)
            return 0;
        *out |= m->value;
    }
    return 1;
}


typedef struct {
    u8 *data;
    u32 cap, used;
} Buffer;
static int emit(Buffer *b, const void *value, u32 bytes) {
    if (bytes > b->cap - b->used)
        return 0;
    if (b->data)
        __builtin_memcpy(b->data + b->used, value, bytes);
    b->used += bytes;
    return 1;
}
static u32 parse_ace(const u16 **p, int system, Buffer *b) {
    Ace ace;
    if (!system && take(p, "A;"))
        ace.type = 0;
    else if (!system && take(p, "D;"))
        ace.type = 1;
    else if (system && take(p, "AU;"))
        ace.type = 2;
    else if (system && take(p, "ML;"))
        ace.type = 17;
    else
        return NOT_SUPPORTED;
    u32 bits;
    if (!mask(p, wxe_sddl_flags, &bits) || (ace.type != 2 && (bits & 0xc0)) ||
        !mask(p, ace.type == 17 ? wxe_sddl_mandatory : wxe_sddl_rights, &ace.mask))
        return INVALID_ACL;
    ace.flags = bits;
    if (!take(p, ";;")) // No object GUIDs or callback conditions.
        return NOT_SUPPORTED;
    u32 error = parse_sid(p, &ace.sid);
    if (error)
        return error;
    if (!take(p, ")"))
        return INVALID_ACL;
    if (ace.type == 17) {
        if ((ace.mask & ~7u) || ace.sid.count != 1 || ace.sid.authority[5] != 16)
            return INVALID_ACL;
        for (unsigned j = 0; j < 5; ++j)
            if (ace.sid.authority[j])
                return INVALID_ACL;
    }
    ace.size = 16 + 4 * ace.sid.count;
    return emit(b, &ace, ace.size) ? 0 : INVALID_ACL;
}
static u32 parse_acl(const u16 **p, int system, Buffer *b, Descriptor *sd) {
    sd->control |= system ? 0x10 : 4;
    for (;;) {
        if (take(p, "P"))
            sd->control |= system ? 0x2000 : 0x1000;
        else if (take(p, "AI"))
            sd->control |= system ? 0x800 : 0x400;
        else if (take(p, "AR"))
            sd->control |= system ? 0x200 : 0x100;
        else
            break;
    }
    if (take(p, "NO_ACCESS_CONTROL"))
        return 0; // A null ACL and a present empty ACL are distinct.
    u32 start = b->used;
    if (system)
        sd->sacl = start;
    else
        sd->dacl = start;
    Acl acl = {2, 0, 0, 0, 0};
    if (!emit(b, &acl, sizeof acl))
        return INVALID_ACL;
    while (take(p, "(")) {
        u32 error = parse_ace(p, system, b);
        if (error || b->used - start > UINT16_MAX)
            return error ? error : INVALID_ACL;
        ++acl.count;
    }
    acl.size = b->used - start;
    if (b->data)
        __builtin_memcpy(b->data + start, &acl, sizeof acl);
    return 0;
}
static u32 parse_descriptor(const u16 *p, Buffer *b) {
    Descriptor sd = {1, 0, 0x8000, 0, 0, 0, 0};
    if (!*p || !emit(b, &sd, sizeof sd))
        return INVALID_DESCRIPTOR;
    unsigned seen = 0;
    while (*p) {
        u16 kind = *p++;
        unsigned bit = kind == 'O' ? 1 : kind == 'G' ? 2 : kind == 'D' ? 4 : kind == 'S' ? 8 : 0;
        if (!bit || (seen & bit) || !take(&p, ":"))
            return INVALID_DESCRIPTOR;
        seen |= bit;
        if (kind == 'O' || kind == 'G') {
            Sid sid;
            u32 error = parse_sid(&p, &sid);
            if (error)
                return error;
            if (kind == 'O')
                sd.owner = b->used;
            else
                sd.group = b->used;
            if (!emit(b, &sid, 8 + 4 * sid.count))
                return INVALID_DESCRIPTOR;
        } else {
            u32 error = parse_acl(&p, kind == 'S', b, &sd);
            if (error)
                return error;
        }
    }
    if (b->data)
        __builtin_memcpy(b->data, &sd, sizeof sd);
    return 0;
}

int WIN(ConvertStringSecurityDescriptorToSecurityDescriptorW, 16)
    ConvertStringSecurityDescriptorToSecurityDescriptorW(const u16 *text, u32 revision, void **out, u32 *size) {
    if (size)
        *size = 0;
    if (!out)
        return fail(INVALID_PARAMETER);
    *out = NULL;
    if (!text)
        return fail(INVALID_PARAMETER);
    if (revision != 1)
        return fail(UNKNOWN_REVISION);
    Buffer measure = {NULL, UINT32_MAX, 0};
    u32 error = parse_descriptor(text, &measure);
    if (error)
        return fail(error);
    Buffer result = {sddl_alloc(measure.used), measure.used, 0};
    if (!result.data)
        return fail(NO_MEMORY);
    error = parse_descriptor(text, &result);
    if (error || result.used != result.cap) {
        sddl_free(result.data);
        return fail(error ? error : INVALID_DESCRIPTOR);
    }
    *out = result.data;
    if (size)
        *size = result.used;
    return 1;
}

// The language of these texts is ASCII.
int WIN(ConvertStringSecurityDescriptorToSecurityDescriptorA, 16)
    ConvertStringSecurityDescriptorToSecurityDescriptorA(const char *text, u32 revision, void **out, u32 *size) {
    u32 units = 0;
    while (text && text[units]) ++units;
    u16 *wide = text ? sddl_alloc((units + 1) * 2) : NULL;
    if (text && !wide)
        return fail(NO_MEMORY);
    for (u32 i = 0; wide && i <= units; ++i)
        wide[i] = (u8)text[i];
    int done = ConvertStringSecurityDescriptorToSecurityDescriptorW(wide, revision, out, size);
    if (wide)
        sddl_free(wide);
    return done;
}

int WIN(ConvertStringSidToSidW, 8) ConvertStringSidToSidW(const u16 *text, void **out) {
    if (!out)
        return fail(INVALID_PARAMETER);
    *out = NULL;
    if (!text)
        return fail(INVALID_PARAMETER);
    Sid value;
    u32 error = parse_sid(&text, &value);
    if (error || *text)
        return fail(error ? error : INVALID_SID);
    u32 bytes = 8 + 4 * value.count;
    void *result = sddl_alloc(bytes);
    if (!result)
        return fail(NO_MEMORY);
    __builtin_memcpy(result, &value, bytes);
    *out = result;
    return 1;
}
static u16 *sid_decimal(u16 *cursor, u32 value) {
    u16 digits[10];
    unsigned n = 0;
    do {
        digits[n++] = '0' + value % 10;
        value /= 10;
    } while (value);
    while (n)
        *cursor++ = digits[--n];
    return cursor;
}
int WIN(ConvertSidToStringSidW, 8) ConvertSidToStringSidW(const Sid *sid, u16 **out) {
    if (!out)
        return fail(INVALID_PARAMETER);
    *out = NULL;
    if (!sid || sid->revision != 1 || sid->count > 15)
        return fail(INVALID_SID);
    // S-1-, 48-bit authority, up to 15 hyphenated DWORDs, terminator.
    u16 *result = sddl_alloc((4 + 14 + 15 * 11 + 1) * sizeof(u16));
    if (!result)
        return fail(NO_MEMORY);
    u16 *cursor = result;
    *cursor++ = 'S';
    *cursor++ = '-';
    *cursor++ = '1';
    *cursor++ = '-';
    const u8 *a = sid->authority;
    if (a[0] || a[1]) {
        *cursor++ = '0';
        *cursor++ = 'x';
        for (unsigned i = 0; i < 6; ++i) {
            *cursor++ = "0123456789abcdef"[a[i] >> 4];
            *cursor++ = "0123456789abcdef"[a[i] & 15];
        }
    } else {
        cursor = sid_decimal(cursor, ((u32)a[2] << 24) | ((u32)a[3] << 16) | ((u32)a[4] << 8) | a[5]);
    }
    for (unsigned i = 0; i < sid->count; ++i) {
        *cursor++ = '-';
        cursor = sid_decimal(cursor, sid->rid[i]);
    }
    *cursor = 0;
    *out = result;
    return 1;
}

int WIN(ConvertSidToStringSidA, 8) ConvertSidToStringSidA(const Sid *sid, char **out) {
    if (!out)
        return fail(INVALID_PARAMETER);
    *out = NULL;
    u16 *wide;
    if (!ConvertSidToStringSidW(sid, &wide))
        return 0;
    // A numeric SID contains only ASCII. Compact in place, retaining
    // the original allocation and its LocalFree ownership.
    char *text = (char *)wide;
    unsigned i = 0;
    do {
        text[i] = (char)wide[i];
    } while (text[i++]);
    *out = text;
    return 1;
}
