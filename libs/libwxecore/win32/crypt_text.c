// SPDX-License-Identifier: MIT
// CryptBinaryToString and CryptStringToBinary: base64 with and without the
// headers of a certificate, and hexadecimal digits.
#include "dispatcher.h"

typedef uint8_t u8;
enum {
    BASE64HEADER, BASE64, BINARY, REQUESTHEADER, HEX, BASE64_ANY = 6, ANY, HEX_ANY, CRLHEADER, HEXRAW = 12, BASE64URI,
    KIND = 0xff, NO_LINES = 0x40000000, NO_RETURN = (int)0x80000000,
    BAD_ARGUMENT = 87, MORE_DATA = 234, BAD_DATA = 13, LINE = 64, LIMIT = 0x20000000
};

// ---- To text. The writer counts what does not fit.
typedef struct { void *text; u32 size, length, wide; } Writer;
static void put(Writer *w, char c) {
    if (w->text && w->length < w->size) {
        if (w->wide) ((u16 *)w->text)[w->length] = (u8)c;
        else ((char *)w->text)[w->length] = c;
    }
    ++w->length;
}
static void put_text(Writer *w, const char *s) {
    while (*s) put(w, *s++);
}
static void end_line(Writer *w, u32 flags) {
    if (flags & NO_LINES) return;
    if (!(flags & (u32)NO_RETURN)) put(w, '\r');
    put(w, '\n');
}
static const char *title(u32 kind) {
    return kind == BASE64HEADER ? "CERTIFICATE" : kind == REQUESTHEADER ? "NEW CERTIFICATE REQUEST" : kind == CRLHEADER ? "X509 CRL" : NULL;
}
static void put_header(Writer *w, const char *word, const char *name, u32 flags) {
    put_text(w, word);
    put_text(w, name);
    put_text(w, "-----");
    end_line(w, flags);
}
static void put_base64(Writer *w, const u8 *data, u32 bytes, int uri, u32 flags) {
    static const char digits[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    u32 column = 0;
    for (u32 i = 0; i < bytes; i += 3) {
        const u32 left = bytes - i, v = data[i] << 16 | (left > 1 ? data[i + 1] << 8 : 0) | (left > 2 ? data[i + 2] : 0);
        for (u32 k = 0; k < 4; ++k) {
            char c = digits[v >> (18 - 6 * k) & 63];
            if (k > left) {
                if (uri) break;
                c = '=';
            } else if (uri) c = c == '+' ? '-' : c == '/' ? '_' : c;
            put(w, c);
        }
        if (!uri && (column += 4) == LINE && left > 3) {
            end_line(w, flags);
            column = 0;
        }
    }
    if (!uri) end_line(w, flags);
}
static void put_hex(Writer *w, const u8 *data, u32 bytes, int raw, u32 flags) {
    static const char digits[] = "0123456789abcdef";
    for (u32 i = 0; i < bytes; ++i) {
        put(w, digits[data[i] >> 4]);
        put(w, digits[data[i] & 15]);
        if (raw || i + 1 == bytes) continue;
        if (i % 16 == 15 && !(flags & NO_LINES)) end_line(w, flags);
        else {
            put(w, ' ');
            if (i % 16 == 7 && !(flags & NO_LINES)) put(w, ' '); // two halves
        }
    }
    end_line(w, flags);
}
static int to_text(const u8 *data, u32 bytes, u32 flags, void *text, u32 *length, u32 wide) {
    const u32 kind = flags & KIND;
    if (!data || !length || bytes > LIMIT) {
        SetLastError(BAD_ARGUMENT);
        return 0;
    }
    Writer w = {text, *length, 0, wide};
    const char *name = title(kind);
    if (kind == BINARY) {
        for (u32 i = 0; i < bytes; ++i) put(&w, (char)data[i]);
    } else if (kind == HEX || kind == HEXRAW) put_hex(&w, data, bytes, kind == HEXRAW, flags);
    else if (name || kind == BASE64 || kind == BASE64URI) {
        if (name) put_header(&w, "-----BEGIN ", name, flags);
        put_base64(&w, data, bytes, kind == BASE64URI, flags);
        if (name) put_header(&w, "-----END ", name, flags);
    } else {
        SetLastError(BAD_ARGUMENT);
        return 0;
    }
    put(&w, 0);
    const int fits = !text || w.length <= w.size;
    *length = text && fits ? w.length - 1 : w.length; // the end counts only as a size
    if (!fits) SetLastError(MORE_DATA);
    return fits;
}
int WIN(CryptBinaryToStringA, 20) CryptBinaryToStringA(const u8 *data, u32 bytes, u32 flags, char *text, u32 *length) {
    return to_text(data, bytes, flags, text, length, 0);
}
int WIN(CryptBinaryToStringW, 20) CryptBinaryToStringW(const u8 *data, u32 bytes, u32 flags, u16 *text, u32 *length) {
    return to_text(data, bytes, flags, text, length, 1);
}

// ---- To data
typedef struct { const void *text; u32 length, wide; } Reader;
static u32 unit(const Reader *r, u32 i) {
    return i >= r->length ? 0 : r->wide ? ((const u16 *)r->text)[i] : ((const u8 *)r->text)[i];
}
static int blank(u32 c) { return c == ' ' || c == '\t' || c == '\r' || c == '\n'; }
static int match(const Reader *r, u32 at, const char *s) {
    for (; *s; ++s, ++at)
        if (unit(r, at) != (u8)*s) return 0;
    return 1;
}
// Finds the lines around the data. Text may come before the first one.
static int inside_header(const Reader *r, u32 *from, u32 *to, u32 *skip) {
    for (u32 i = 0; i < r->length; ++i) {
        if (!match(r, i, "-----BEGIN ")) continue;
        *skip = i;
        for (i += 11; i < r->length && !match(r, i, "-----"); ++i) {}
        *from = i += 5;
        for (; i < r->length; ++i)
            if (match(r, i, "-----END ")) {
                *to = i;
                return 1;
            }
        return 0;
    }
    return 0;
}
static int digit64(u32 c, int uri) {
    return c >= 'A' && c <= 'Z' ? (int)c - 'A' : c >= 'a' && c <= 'z' ? (int)c - 'a' + 26 : c >= '0' && c <= '9' ? (int)c - '0' + 52
         : c == (uri ? '-' : '+') ? 62 : c == (uri ? '_' : '/') ? 63 : -1;
}
static int digit16(u32 c) {
    return c >= '0' && c <= '9' ? (int)c - '0' : c >= 'a' && c <= 'f' ? (int)c - 'a' + 10 : c >= 'A' && c <= 'F' ? (int)c - 'A' + 10 : -1;
}
typedef struct { u8 *data; u32 size, length; } Bytes;
static void put_byte(Bytes *b, u32 v) {
    if (b->data && b->length < b->size) b->data[b->length] = (u8)v;
    ++b->length;
}
static int read_base64(const Reader *r, u32 from, u32 to, int uri, Bytes *out) {
    u32 v = 0, n = 0, ends = 0;
    for (u32 i = from; i < to; ++i) {
        const u32 c = unit(r, i);
        if (blank(c)) continue;
        if (c == '=') {
            ++ends;
            continue;
        }
        const int d = digit64(c, uri);
        if (d < 0 || ends) return 0;
        v = v << 6 | (u32)d;
        if (++n % 4) continue;
        put_byte(out, v >> 16);
        put_byte(out, v >> 8);
        put_byte(out, v);
        v = 0;
    }
    const u32 rest = n % 4;
    if (rest == 1 || (uri ? ends > 2 : ends != (4 - rest) % 4)) return 0;
    if (rest) put_byte(out, rest == 2 ? v >> 4 : v >> 10);
    if (rest == 3) put_byte(out, v >> 2);
    return 1;
}
static int read_hex(const Reader *r, Bytes *out) {
    for (u32 i = 0; i < r->length;) {
        if (blank(unit(r, i))) {
            ++i;
            continue;
        }
        const int high = digit16(unit(r, i)), low = digit16(unit(r, i + 1));
        if (high < 0 || low < 0) return 0;
        put_byte(out, (u32)(high << 4 | low));
        i += 2;
    }
    return 1;
}
static int to_data(Reader r, u32 kind, u8 *data, u32 *bytes, u32 *skip, u32 *used) {
    if (!r.text || !bytes || r.length > LIMIT || kind == 5 || kind == 10 || kind == 11 || kind > BASE64URI) {
        SetLastError(BAD_ARGUMENT);
        return 0;
    }
    if (!r.length) { // up to the end of the text
        r.length = LIMIT;
        u32 n = 0;
        while (n < LIMIT && unit(&r, n)) ++n;
        r.length = n;
    }
    Bytes out = {data, data ? *bytes : 0, 0};
    u32 from = 0, to = 0, before = 0, found = kind;
    int ok = 0;
    if (title(kind) || kind == BASE64_ANY || kind == ANY) {
        ok = inside_header(&r, &from, &to, &before) && read_base64(&r, from, to, 0, &out);
        if (ok && !title(kind)) found = BASE64HEADER;
    }
    if (!ok && (kind == BASE64 || kind == BASE64URI || kind == BASE64_ANY || kind == ANY)) {
        out.length = before = 0;
        ok = read_base64(&r, 0, r.length, kind == BASE64URI, &out);
        if (ok && kind != BASE64URI) found = BASE64;
    }
    if (kind == HEX || kind == HEXRAW || kind == HEX_ANY) {
        ok = read_hex(&r, &out);
        if (kind == HEX_ANY) found = HEX;
    }
    if (!ok && (kind == BINARY || kind == ANY)) {
        out.length = before = 0;
        for (u32 i = 0; i < r.length; ++i) put_byte(&out, unit(&r, i));
        found = BINARY;
        ok = 1;
    }
    if (!ok) {
        SetLastError(BAD_DATA);
        return 0;
    }
    const int fits = !data || out.length <= *bytes;
    *bytes = out.length;
    if (skip) *skip = before;
    if (used) *used = found;
    if (!fits) SetLastError(MORE_DATA);
    return fits;
}
int WIN(CryptStringToBinaryA, 28)
CryptStringToBinaryA(const char *text, u32 length, u32 flags, u8 *data, u32 *bytes, u32 *skip, u32 *used) {
    return to_data((Reader){text, length, 0}, flags & KIND, data, bytes, skip, used);
}
int WIN(CryptStringToBinaryW, 28)
CryptStringToBinaryW(const u16 *text, u32 length, u32 flags, u8 *data, u32 *bytes, u32 *skip, u32 *used) {
    return to_data((Reader){text, length, 1}, flags & KIND, data, bytes, skip, used);
}
