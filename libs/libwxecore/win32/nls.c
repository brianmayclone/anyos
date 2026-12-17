// SPDX-License-Identifier: MIT
// One-to-one UTF-16 mappings. Unsupported sort keys and linguistic
// transformations must not silently produce a different collation.
#include "runtime.h"

typedef struct {
    u16 first, flags, lower, upper;
} Properties;
static const Properties ranges[] = {
#include "nls.inc"
};
static const Properties *properties(u16 code) {
    unsigned lo = 0, hi = sizeof ranges / sizeof ranges[0];
    while (lo + 1 < hi) {
        unsigned mid = lo + (hi - lo) / 2;
        if (ranges[mid].first <= code)
            lo = mid;
        else
            hi = mid;
    }
    return ranges + lo;
}

CRT int ___lc_collate_cp_func(void) { return 0; } // MSVCRT C locale
int WIN(AreFileApisANSI, 0) AreFileApisANSI(void) { return 1; }

static int length(const u16 *s, int n) {
    if (!s || !n || n < -1)
        return 0;
    if (n >= 0)
        return n;
    n = 0;
    while (s[n])
        n++;
    return n + 1;
}

int WIN(GetStringTypeW, 16) GetStringTypeW(u32 type, const u16 *s, int n, u16 *out) {
    if (type != 1) {
        SetLastError(1004);
        return 0;
    }
    n = length(s, n);
    if (!n || !out || out == s) {
        SetLastError(87);
        return 0;
    }
    for (int i = 0; i < n; i++)
        out[i] = properties(s[i])->flags;
    return 1;
}
int WIN(GetStringTypeExW, 20) GetStringTypeExW(u32 locale, u32 type, const u16 *s, int n, u16 *out) {
    (void)locale; // Unicode character categories are not locale-dependent.
    return GetStringTypeW(type, s, n, out);
}
extern u32 __stdcall LocaleNameToLCID(const u16 *, u32);
extern int __stdcall LCIDToLocaleName(u32, u16 *, int, u32);
int WIN(LCMapStringEx, 36) LCMapStringEx(const u16 *locale, u32 flags, const u16 *src, int n, u16 *out,
                                         int cap, const void *version, void *reserved, intptr_t sort) {
    n = length(src, n);
    if (!n || cap < 0 || (cap && !out) || version || reserved || sort) {
        SetLastError(87);
        return 0;
    }
    u32 id = LocaleNameToLCID(locale, 0);
    if (!id)
        return 0;
    u32 mode = flags & ~0x01000000u;
    if (mode != 0x100 && mode != 0x200) {
        SetLastError(1004);
        return 0;
    }
    if (!cap)
        return n;
    if (cap < n) {
        SetLastError(122);
        return 0;
    }
    for (int i = 0; i < n; i++) {
        u16 c = src[i];
        const Properties *p = properties(c);
        u16 mapped = c + (mode == 0x100 ? p->lower : p->upper);
        if ((flags & 0x01000000) && id == 0x41f) {
            if (mode == 0x200 && c == 'i')
                mapped = 0x130;
            if (mode == 0x100 && c == 'I')
                mapped = 0x131;
        }
        out[i] = mapped;
    }
    return n;
}
int WIN(LCMapStringW, 24) LCMapStringW(u32 locale, u32 flags, const u16 *src, int n, u16 *out, int cap) {
    u16 name[6];
    if (!LCIDToLocaleName(locale, name, 6, 0))
        return 0;
    return LCMapStringEx(name, flags, src, n, out, cap, NULL, NULL, 0);
}

// RFC 3492 Bootstring for DNS labels. This subset accepts ASCII and
// precomposed BMP letters and digits. Combining sequences and scripts
// requiring context or bidi validation need a full IDNA provider.
static u32 adapt(u32 delta, u32 count, int first) {
    delta /= first ? 700 : 2;
    delta += delta / count;
    u32 k = 0;
    while (delta > 455) {
        delta /= 35;
        k += 36;
    }
    return k + 36 * delta / (delta + 38);
}
static unsigned threshold(unsigned k, unsigned bias) {
    if (k <= bias)
        return 1;
    return k - bias > 26 ? 26 : k - bias;
}
static u16 digit(u32 v) { return v < 26 ? 'a' + v : '0' + v - 26; }
static int valid_char(u16 c, u32 flags) {
    if (c < 128)
        return c > 32 && c < 127 && (!(flags & 2) || c == '-' || (properties(c)->flags & 0x104));
    if ((c >= 0x590 && c < 0x900) || (c >= 0xfb1d && c <= 0xfdff) || c >= 0xfe00)
        return 0;
    return !!(properties(c)->flags & 0x104);
}
static int prefix(const u16 *s, u32 len) {
    return len >= 4 && (s[0] | 32) == 'x' && (s[1] | 32) == 'n' && s[2] == '-' && s[3] == '-';
}
static u32 encode_label(const u16 *s, u32 len, u16 *out) {
    u32 basic = 0, used = 4;
    for (u32 j = 0; j < len; j++)
        if (s[j] < 128)
            basic++;
    if (basic == len) {
        for (u32 j = 0; j < len; j++)
            out[j] = s[j];
        return len;
    }
    if (prefix(s, len))
        return 0;
    out[0] = 'x';
    out[1] = 'n';
    out[2] = out[3] = '-';
    for (u32 j = 0; j < len; j++)
        if (s[j] < 128) {
            if (used == 63)
                return 0;
            out[used++] = s[j];
        }
    if (basic) {
        if (used == 63)
            return 0;
        out[used++] = '-';
    }
    u32 n = 128, delta = 0, bias = 72, done = basic;
    while (done < len) {
        u32 m = 65536;
        for (u32 j = 0; j < len; j++)
            if (s[j] >= n && s[j] < m)
                m = s[j];
        delta += (m - n) * (done + 1);
        n = m;
        for (u32 j = 0; j < len; j++) {
            if (s[j] < n)
                delta++;
            if (s[j] != n)
                continue;
            u32 q = delta;
            for (u32 k = 36;; k += 36) {
                u32 t = threshold(k, bias);
                if (q < t)
                    break;
                if (used == 63)
                    return 0;
                out[used++] = digit(t + (q - t) % (36 - t));
                q = (q - t) / (36 - t);
            }
            if (used == 63)
                return 0;
            out[used++] = digit(q);
            bias = adapt(delta, done + 1, done == basic);
            delta = 0;
            done++;
        }
        n++;
        delta++;
    }
    return used;
}
static u32 decode_label(const u16 *s, u32 len, u16 *out, u32 flags) {
    if (!prefix(s, len)) {
        for (u32 j = 0; j < len; j++)
            out[j] = s[j];
        return len;
    }
    u32 pos = 4, count = 0, n = 128, bias = 72, i = 0;
    for (u32 j = 4; j < len; j++)
        if (s[j] == '-')
            pos = j + 1;
    if (pos == len || pos == 5)
        return 0;
    for (u32 j = 4; j + 1 < pos; j++)
        out[count++] = s[j];
    while (pos < len) {
        u32 previous = i, w = 1;
        for (u32 k = 36;; k += 36) {
            if (pos >= len)
                return 0;
            u32 c = s[pos++], v;
            if ((c | 32) - 'a' < 26)
                v = (c | 32) - 'a';
            else if (c - '0' < 10)
                v = c - '0' + 26;
            else
                return 0;
            if (v > (UINT32_MAX - i) / w)
                return 0;
            i += v * w;
            u32 t = threshold(k, bias);
            if (v < t)
                break;
            if (w > UINT32_MAX / (36 - t))
                return 0;
            w *= 36 - t;
        }
        if (i / (count + 1) > 65535 - n)
            return 0;
        bias = adapt(i - previous, count + 1, !previous);
        n += i / (count + 1);
        i %= count + 1;
        if (!valid_char(n, flags) || count == 63)
            return 0;
        for (u32 j = count; j > i; j--)
            out[j] = out[j - 1];
        out[i++] = n;
        count++;
    }
    return count;
}
static int convert_idn(u32 flags, const u16 *src, int len, u16 *out, int cap, int ascii) {
    if (!src || !len || len < -1 || cap < 0 || (cap && !out) || out == src) {
        SetLastError(87);
        return 0;
    }
    if (flags & ~3u) {
        SetLastError(1004);
        return 0;
    }
    if (len == -1) {
        len = 0;
        while (len <= 255 && src[len])
            len++;
        len++;
    }
    if (len > 256)
        goto bad;
    int nul = !src[len - 1];
    len -= nul;
    if (!len)
        goto bad;
    u16 result[256];
    u32 used = 0;
    for (int pos = 0; pos < len;) {
        u16 label[63], mapped[63];
        u32 count = 0;
        while (pos < len) {
            u16 c = src[pos];
            if (c == '.' || (ascii && (c == 0x3002 || c == 0xff0e || c == 0xff61)))
                break;
            if (count == 63 || (!ascii && c >= 128) || !valid_char(c, flags))
                goto bad;
            label[count++] = c;
            pos++;
        }
        if (!count || ((flags & 2) && (label[0] == '-' || label[count - 1] == '-')))
            goto bad;
        if (ascii) {
            int unicode = 0;
            for (u32 j = 0; j < count; j++)
                unicode |= label[j] >= 128;
            if (unicode)
                for (u32 j = 0; j < count; j++)
                    label[j] += properties(label[j])->lower;
            if (prefix(label, count) && !decode_label(label, count, mapped, flags))
                goto bad;
        }
        u32 n = ascii ? encode_label(label, count, mapped) : decode_label(label, count, mapped, flags);
        if (!n || used + n > 254)
            goto bad;
        for (u32 j = 0; j < n; j++)
            result[used++] = mapped[j];
        if (pos < len) {
            result[used++] = '.';
            pos++;
        }
    }
    if (used > 253 + (u32)(result[used - 1] == '.'))
        goto bad;
    if (nul)
        result[used++] = 0;
    if (!cap)
        return used;
    if ((u32)cap < used) {
        SetLastError(122);
        return 0;
    }
    for (u32 j = 0; j < used; j++)
        out[j] = result[j];
    return used;
bad:
    SetLastError(123);
    return 0;
}
int WIN(IdnToAscii, 20) IdnToAscii(u32 flags, const u16 *src, int len, u16 *out, int cap) {
    return convert_idn(flags, src, len, out, cap, 1);
}
int WIN(IdnToUnicode, 20) IdnToUnicode(u32 flags, const u16 *src, int len, u16 *out, int cap) {
    return convert_idn(flags, src, len, out, cap, 0);
}
