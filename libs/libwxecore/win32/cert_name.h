// SPDX-License-Identifier: MIT
// CertStrToName: the DER form of an X.500 name such as "CN=a, O=\"b, c\"".
#pragma once
DISPATCH_IMPORT int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
enum { INVALID_X500 = 0x80092023u };
static u32 name_oid(const u16 *key, u32 n, u8 *out, u32 room) {
    static const struct { const char *name, *id; } keys[] = {
        {"CN", "2.5.4.3"}, {"SN", "2.5.4.4"}, {"SERIALNUMBER", "2.5.4.5"}, {"C", "2.5.4.6"}, {"L", "2.5.4.7"},
        {"S", "2.5.4.8"}, {"ST", "2.5.4.8"}, {"STREET", "2.5.4.9"}, {"O", "2.5.4.10"}, {"OU", "2.5.4.11"},
        {"T", "2.5.4.12"}, {"TITLE", "2.5.4.12"}, {"G", "2.5.4.42"}, {"GN", "2.5.4.42"}, {"GIVENNAME", "2.5.4.42"},
        {"I", "2.5.4.43"}, {"INITIALS", "2.5.4.43"}, {"DESCRIPTION", "2.5.4.13"}, {"POSTALCODE", "2.5.4.17"},
        {"E", "1.2.840.113549.1.9.1"}, {"EMAIL", "1.2.840.113549.1.9.1"}, {"DC", "0.9.2342.19200300.100.1.25"}};
    char text[128];
    if (!n || n >= sizeof text) return 0;
    for (u32 i = 0; i < n; ++i) {
        if (key[i] > 126) return 0;
        text[i] = (char)(key[i] >= 'a' && key[i] <= 'z' ? key[i] - 32 : key[i]);
    }
    text[n] = 0;
    for (u32 i = 0; i < sizeof keys / sizeof *keys; ++i)
        if (same_text(text, keys[i].name)) return parse_oid(keys[i].id, out, room);
    int prefix = n > 4 && text[0] == 'O' && text[1] == 'I' && text[2] == 'D' && text[3] == '.';
    return parse_oid(text + 4 * prefix, out, room);
}
static int printable(u16 c) {
    if ((c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9')) return 1;
    for (const char *p = " '()+,-./:=?"; *p; ++p)
        if (c == *p) return 1;
    return 0;
}
// One AttributeTypeAndValue. The caller has room for four bytes per unit.
static u32 put_name_part(u8 *out, const u8 *id, u32 id_length, const u16 *text, u32 n, u32 flags, u32 *code) {
    static const u8 mail[] = {42, 134, 72, 134, 247, 13, 1, 9, 1}, dc[] = {9, 146, 38, 137, 147, 242, 44, 100, 1, 25};
    int plain = 1, ascii = 1, narrow = 1, country = id_length == 3 && id[2] == 6 && id[1] == 4 && id[0] == 85;
    for (u32 i = 0; i < n; ++i) plain &= printable(text[i]), ascii &= text[i] < 128, narrow &= text[i] < 256;
    int ia5 = (id_length == sizeof mail && !__builtin_memcmp(id, mail, sizeof mail)) ||
              (id_length == sizeof dc && !__builtin_memcmp(id, dc, sizeof dc));
    if ((country && (!plain || n != 2)) || (ia5 && !ascii)) {
        *code = country ? 0x80092022u : 0x80092021u; // CRYPT_E_INVALID_PRINTABLE_STRING, _IA5_STRING
        return 0;
    }
    enum { FORCE_UTF8 = 0x80000, UTF8 = 0x40000, T61 = 0x20000 };
    u8 tag = country ? 0x13 : ia5 ? 0x16 : flags & FORCE_UTF8 ? 0x0c : plain ? 0x13 :
             (flags & T61) && narrow ? 0x14 : flags & UTF8 ? 0x0c : 0x1e;
    int bytes = tag == 0x1e ? (int)n * 2 : tag != 0x0c || !n ? (int)n : WideCharToMultiByte(65001, 0x80, text, (int)n, NULL, 0, NULL, NULL);
    if (n && !bytes) {
        *code = INVALID_X500;
        return 0;
    }
    u32 body = der_length(id_length) + der_length((u32)bytes);
    u8 *p = der_head(out, 0x30, body);
    p = der_head(p, 6, id_length);
    memcpy(p, id, id_length);
    p = der_head(p + id_length, tag, (u32)bytes);
    if (tag == 0x0c && n) WideCharToMultiByte(65001, 0x80, text, (int)n, (char *)p, bytes, NULL, NULL);
    else for (u32 i = 0; i < n; ++i) {
        if (tag == 0x1e) p[2 * i] = (u8)(text[i] >> 8), p[2 * i + 1] = (u8)text[i];
        else p[i] = (u8)text[i];
    }
    return der_length(body);
}
int WIN(CertStrToNameW, 28)
CertStrToNameW(u32 encoding, const u16 *text, u32 flags, void *reserved, u8 *out, u32 *size, const u16 **where) {
    enum { SEMICOLON = 0x40000000, NO_PLUS = 0x20000000, NO_QUOTE = 0x10000000, CRLF = 0x8000000,
           COMMA = 0x4000000, REVERSE = 0x2000000, PARTS = 128, MIXED = 16 };
    if (where) *where = NULL;
    if (!(encoding & 1) || !text || !size || reserved || (flags & 255) > 3 || (flags & ~0x7e1f00ffu)) return error(BAD_ARGUMENT);
    u32 n = 0, equals = 1;
    for (; text[n]; ++n) equals += text[n] == '=';
    if (n > 65535) return error(BAD_ARGUMENT);
    u32 bound = n * 4 + equals * 100;
    u8 *work = malloc(2 * bound + n * 2 + 2);
    if (!work) return error(NO_MEMORY);
    // The finished sets in the first half, the parts of one set in the second.
    u8 *parts = work + bound;
    u16 *value = (u16 *)(((uintptr_t)parts + bound + 1) & ~(uintptr_t)1);
    Bytes sets[PARTS], mixed[MIXED];
    u32 count = 0, joined = 0, used = 0, part = 0, code = 0, total = 0;
    const u16 *p = text;
#define SPACE(c) ((c) == ' ' || (c) == '\t' || (c) == '\r' || (c) == '\n')
#define SEPARATOR(c) (flags & SEMICOLON ? (c) == ';' : flags & CRLF ? (c) == '\r' || (c) == '\n' : \
                      flags & COMMA ? (c) == ',' : (c) == ',' || (c) == ';')
    for (;;) {
        while (SPACE(*p) || (count && !joined && SEPARATOR(*p))) ++p;
        if (!*p && !joined) break;
        const u16 *start = p;
        while (*p && *p != '=') ++p;
        u32 key = (u32)(p - start), length = 0, keep = 0;
        while (key && SPACE(start[key - 1])) --key;
        u8 id[64];
        u32 id_length = *p ? name_oid(start, key, id, sizeof id) : 0;
        if (!id_length) {
            code = INVALID_X500;
            p = start;
            break;
        }
        ++p;
        while (*p == ' ' || *p == '\t') ++p;
        start = p;
        int quoted = 0;
        for (; *p; ++p) {
            if (*p == '"' && !(flags & NO_QUOTE)) {
                if (quoted && p[1] == '"') ++p;
                else {
                    quoted = !quoted;
                    keep = length; // Blanks inside the quotes count.
                    continue;
                }
            } else if (!quoted && (SEPARATOR(*p) || (*p == '+' && !(flags & NO_PLUS)))) break;
            value[length++] = *p;
        }
        while (length > keep && SPACE(value[length - 1])) --length;
        u32 bytes = quoted ? (code = INVALID_X500, 0) : put_name_part(parts + part, id, id_length, value, length, flags, &code);
        if (!bytes || joined == MIXED || count == PARTS) {
            if (!code) code = INVALID_X500;
            p = start;
            break;
        }
        // The members of a set are sorted by their encoding.
        Bytes item = {parts + part, bytes};
        u32 at = joined++;
        for (; at; --at) {
            u32 common = item.n < mixed[at - 1].n ? item.n : mixed[at - 1].n;
            int order = __builtin_memcmp(item.p, mixed[at - 1].p, common);
            if (order > 0 || (!order && item.n >= mixed[at - 1].n)) break;
            mixed[at] = mixed[at - 1];
        }
        mixed[at] = item;
        part += bytes;
        if (*p == '+' && !(flags & NO_PLUS)) {
            ++p;
            continue;
        }
        u8 *end = der_head(work + used, 0x31, part);
        for (u32 i = 0; i < joined; ++i) {
            memcpy(end, mixed[i].p, mixed[i].n);
            end += mixed[i].n;
        }
        sets[count++] = (Bytes){work + used, (u32)(end - (work + used))};
        total += sets[count - 1].n;
        used += sets[count - 1].n;
        joined = part = 0;
        if (*p) ++p;
    }
    if (code) {
        if (where) *where = p;
        free(work);
        return error(code);
    }
    u32 room = *size;
    *size = der_length(total);
    int ok = !out || room >= *size;
    if (out && ok) {
        u8 *end = der_head(out, 0x30, total);
        for (u32 i = 0; i < count; ++i) {
            Bytes set = sets[flags & REVERSE ? count - 1 - i : i];
            memcpy(end, set.p, set.n);
            end += set.n;
        }
    }
    free(work);
    return ok || error(MORE_DATA);
#undef SPACE
#undef SEPARATOR
}

int WIN(CertStrToNameA, 28)
CertStrToNameA(u32 encoding, const char *text, u32 flags, void *reserved, u8 *out, u32 *size, const char **where) {
    if (where) *where = NULL;
    int units = text ? MultiByteToWideChar(0, 0, text, -1, NULL, 0) : 0;
    if (units <= 0 || units > 65536) return error(BAD_ARGUMENT);
    u16 *wide = malloc(units * 2);
    if (!wide) return error(NO_MEMORY);
    MultiByteToWideChar(0, 0, text, -1, wide, units);
    const u16 *bad = NULL;
    int ok = CertStrToNameW(encoding, wide, flags, reserved, out, size, &bad);
    if (!ok) {
        const u32 code = GetLastError();
        if (bad && where)
            *where = text + (bad > wide ? WideCharToMultiByte(0, 0, wide, (int)(bad - wide), NULL, 0, NULL, NULL) : 0);
        SetLastError(code);
    }
    free(wide);
    return ok;
}

// Names in the order of their encoding. Everything else is shown as bytes,
// as Windows does for types without a formatter. That includes extensions
// for which Windows has a text of its own.
int WIN(CryptFormatObject, 36)
CryptFormatObject(u32 encoding, u32 type, u32 flags, void *structure, const char *kind, const u8 *data, u32 count,
                  u16 *out, u32 *size) {
    enum { MULTILINE = 1, NO_HEX = 0x10 };
    (void)structure;
    if (!(encoding & 1) || !data || !count || count > ENCODED_LIMIT || !size) return error(BAD_ARGUMENT);
    u16 *text;
    u32 n = 0;
    if ((uintptr_t)kind == 7 || (uintptr_t)kind == 20) { // X509_NAME, X509_UNICODE_NAME
        int lines = (flags & MULTILINE) || (type & 0x200);
        u32 style = (type & 1 ? 1u : type & 4 ? 2u : 3u) | (lines ? 0x8000000u : type & 0x100 ? 0x40000000u : 0) |
                    (type & 0x400 ? 0x10000000u : 0) | (type & 0x800 ? 0x2000000u : 0);
        Blob name = {count, (u8 *)data};
        u32 room = CertNameToStrW(1, &name, style, NULL, 0);
        if (!room) return 0;
        if (!(text = malloc((room + 2) * 2))) return error(NO_MEMORY);
        n = CertNameToStrW(1, &name, style, text, room);
        if (lines && n > 1) text[n - 1] = '\r', text[n] = '\n', text[n + 1] = 0, n += 2;
    } else {
        if (flags & NO_HEX) return error(2);
        if (!(text = malloc(count * 6))) return error(NO_MEMORY);
        for (u32 i = 0; i < count; ++i) {
            text[n++] = (u16)"0123456789abcdef"[data[i] >> 4];
            text[n++] = (u16)"0123456789abcdef"[data[i] & 15];
            text[n++] = i + 1 < count ? ' ' : 0;
        }
    }
    u32 room = *size;
    *size = n * 2;
    int ok = !out || room >= n * 2;
    if (out && ok) memcpy(out, text, n * 2);
    free(text);
    return ok || error(MORE_DATA);
}
