// SPDX-License-Identifier: MIT
// CRT: texts of characters with one or more bytes. A character of UTF-8 stays
// in one piece, in all other code pages every byte is one.
#ifdef _M_IX86
#include "runtime.h"
extern int *_errno(void);
extern int ___mb_cur_max_func(void);
#else
#include "calls64.h"
#undef CRT
#define CRT EXPORT
DISPATCH_IMPORT int *_errno(void);
DISPATCH_IMPORT int ___mb_cur_max_func(void);
#endif
typedef unsigned char Byte;
enum { BAD_ARGUMENT = 22, OUT_OF_RANGE = 34, TRUNCATED = 80, NOT_COMPARABLE = 0x7fffffff };

static int failed(int code) { return *_errno() = code; }

// The bytes of the character at `s`, 0 at the end or if `limit` cuts it.
static size_t width(const Byte *s, size_t limit) {
    if (!limit || !*s) return 0;
    if (*s < 0xc2 || *s > 0xf4 || ___mb_cur_max_func() == 1) return 1;
    const size_t n = *s < 0xe0 ? 2 : *s < 0xf0 ? 3 : 4;
    for (size_t i = 1; i < n; ++i) {
        if (i == limit) return 0;
        if ((s[i] & 0xc0) != 0x80) return 1;
    }
    return n;
}
static u32 packed(const Byte *s, size_t n) {
    u32 code = 0;
    while (n--) code = code << 8 | *s++;
    return code;
}
// Letters of the Western code page have two cases beyond A to Z.
static u32 other_case(u32 c, int upper) {
    if (upper ? c >= 'a' && c <= 'z' : c >= 'A' && c <= 'Z') return c ^ 32;
    if (c < 128 || c > 255 || ___mb_cur_max_func() > 1) return c;
    const u32 from = upper ? 0xe0 : 0xc0;
    if (c >= from && c <= from + 30 && c != from + 23) return c ^ 32;
    const u32 small = c | 16;
    if ((small == 0x9a || small == 0x9c || small == 0x9e) && upper == ((c & 16) != 0)) return c ^ 16;
    if (c == (upper ? 0xff : 0x9f)) return c ^ 0x60;
    return c;
}
CRT u32 _mbctolower(u32 c) { return other_case(c, 0); }
CRT u32 _mbctoupper(u32 c) { return other_case(c, 1); }

// `bytes` and `chars` end the comparison, whichever comes first.
static int compare(const Byte *a, const Byte *b, size_t bytes, size_t chars, int fold) {
    if (!bytes || !chars) return 0;
    if (!a || !b) return failed(BAD_ARGUMENT), NOT_COMPARABLE;
    while (bytes && chars--) {
        const size_t x = width(a, bytes), y = width(b, bytes);
        if (!x || !y) return (x != 0) - (y != 0);
        u32 left = packed(a, x), right = packed(b, y);
        if (fold) left = _mbctolower(left), right = _mbctolower(right);
        if (left != right) return left < right ? -1 : 1;
        a += x, b += y;
        bytes = bytes == SIZE_MAX ? bytes : bytes - x;
    }
    return 0;
}
CRT int _mbscmp(const Byte *a, const Byte *b) { return compare(a, b, SIZE_MAX, SIZE_MAX, 0); }
CRT int _mbsicmp(const Byte *a, const Byte *b) { return compare(a, b, SIZE_MAX, SIZE_MAX, 1); }
CRT int _mbsncmp(const Byte *a, const Byte *b, size_t n) { return compare(a, b, SIZE_MAX, n, 0); }
CRT int _mbsnicmp(const Byte *a, const Byte *b, size_t n) { return compare(a, b, SIZE_MAX, n, 1); }
CRT int _mbsnbicmp(const Byte *a, const Byte *b, size_t n) { return compare(a, b, n, SIZE_MAX, 1); }
CRT int _mbscoll(const Byte *a, const Byte *b) { return _mbscmp(a, b); }
CRT int _mbsicoll(const Byte *a, const Byte *b) { return _mbsicmp(a, b); }

// Counting and moving
CRT size_t _mbsnccnt(const Byte *s, size_t bytes) {
    size_t n = 0, w;
    if (!s) return bytes ? failed(BAD_ARGUMENT), 0 : 0;
    for (; (w = width(s, bytes)); ++n) s += w, bytes = bytes == SIZE_MAX ? bytes : bytes - w;
    return n;
}
CRT size_t _mbsnbcnt(const Byte *s, size_t chars) {
    size_t n = 0;
    if (!s) return chars ? failed(BAD_ARGUMENT), 0 : 0;
    for (size_t w; chars && (w = width(s + n, SIZE_MAX)); --chars) n += w;
    return n;
}
CRT size_t _mbslen(const Byte *s) { return _mbsnccnt(s, SIZE_MAX); }
CRT size_t _mbclen(const Byte *s) { return width(s, SIZE_MAX) > 1 ? width(s, SIZE_MAX) : 1; }
CRT Byte *_mbsinc(const Byte *s) { return s ? (Byte *)s + _mbclen(s) : NULL; }
CRT u32 _mbsnextc(const Byte *s) { return s ? packed(s, width(s, SIZE_MAX)) : 0; }
CRT Byte *_mbsninc(const Byte *s, size_t chars) { return s ? (Byte *)s + _mbsnbcnt(s, chars) : NULL; }
CRT Byte *_mbsdec(const Byte *start, const Byte *at) {
    if (!start || !at) return failed(BAD_ARGUMENT), NULL;
    if (start >= at) return NULL;
    const Byte *last = at - 1;
    while (last > start && at - last < 4 && (*last & 0xc0) == 0x80) --last;
    return (Byte *)(width(last, SIZE_MAX) == (size_t)(at - last) ? last : at - 1);
}

// Searching
static const Byte *member(const Byte *set, u32 code) {
    for (size_t w; (w = width(set, SIZE_MAX)); set += w)
        if (packed(set, w) == code) return set;
    return NULL;
}
CRT Byte *_mbsrchr(const Byte *s, u32 code) {
    if (!s) return failed(BAD_ARGUMENT), NULL;
    const Byte *found = NULL;
    size_t w;
    for (; (w = width(s, SIZE_MAX)); s += w)
        if (packed(s, w) == code) found = s;
    return (Byte *)(code ? found : s);
}
CRT Byte *_mbsstr(const Byte *s, const Byte *wanted) {
    if (!s || !wanted) return failed(BAD_ARGUMENT), NULL;
    for (;; s += _mbclen(s)) {
        size_t n = 0;
        while (wanted[n] && s[n] == wanted[n]) ++n;
        if (!wanted[n]) return (Byte *)s;
        if (!*s) return NULL;
    }
}
static size_t span(const Byte *s, const Byte *set, int inside) {
    if (!s || !set) return failed(BAD_ARGUMENT), 0;
    size_t n = 0;
    for (size_t w; (w = width(s + n, SIZE_MAX)) && (member(set, packed(s + n, w)) != NULL) == inside;) n += w;
    return n;
}
CRT size_t _mbsspn(const Byte *s, const Byte *set) { return span(s, set, 1); }
CRT size_t _mbscspn(const Byte *s, const Byte *set) { return span(s, set, 0); }
CRT Byte *_mbstok_s(Byte *s, const Byte *set, Byte **next) {
    if (!next || !set || (!s && !*next)) return failed(BAD_ARGUMENT), NULL;
    if (!s) s = *next;
    s += _mbsspn(s, set);
    Byte *end = s + _mbscspn(s, set);
    *next = end;
    if (*end) {
        *next = end + width(end, SIZE_MAX);
        *end = 0;
    }
    return end == s ? NULL : s;
}

// Changing
static void change_case(Byte *s, int upper) {
    for (size_t w; (w = width(s, SIZE_MAX)); s += w)
        if (w == 1) *s = (Byte)other_case(*s, upper);
}
static int change_checked(Byte *s, size_t size, int upper) {
    size_t n = 0;
    if (!s) return size ? failed(BAD_ARGUMENT) : 0;
    while (n < size && s[n]) ++n;
    if (n == size) {
        if (size) *s = 0;
        return failed(BAD_ARGUMENT);
    }
    change_case(s, upper);
    return 0;
}
CRT Byte *_mbslwr(Byte *s) { return s ? change_case(s, 0) : (void)failed(BAD_ARGUMENT), s; }
CRT Byte *_mbsupr(Byte *s) { return s ? change_case(s, 1) : (void)failed(BAD_ARGUMENT), s; }
CRT int _mbslwr_s(Byte *s, size_t size) { return change_checked(s, size, 0); }
CRT int _mbsupr_s(Byte *s, size_t size) { return change_checked(s, size, 1); }
static void reverse(Byte *first, Byte *end) {
    while (first < end) {
        const Byte c = *first;
        *first++ = *--end;
        *end = c;
    }
}
CRT Byte *_mbsrev(Byte *s) {
    if (!s) return failed(BAD_ARGUMENT), NULL;
    Byte *end = s;
    for (size_t w; (w = width(end, SIZE_MAX)); end += w) reverse(end, end + w);
    reverse(s, end);
    return s;
}

// Copying. SIZE_MAX as the number of bytes takes what fits.
static int append(Byte *out, size_t size, size_t at, const Byte *s, size_t bytes) {
    if (!s) return *out = 0, failed(BAD_ARGUMENT);
    const int cut = bytes == SIZE_MAX;
    for (size_t w; (w = width(s, bytes));) {
        if (w >= size - at) {
            out[cut ? at : 0] = 0;
            return cut ? TRUNCATED : failed(OUT_OF_RANGE);
        }
        for (size_t i = 0; i < w; ++i) out[at++] = *s++;
        if (!cut) bytes -= w;
    }
    out[at] = 0;
    return 0;
}
static int append_all(Byte *out, size_t size, size_t at, const Byte *s) {
    size_t n = 0;
    while (s && s[n]) ++n;
    return append(out, size, at, s, n);
}
// Where the text in `out` ends, `size` without an end
static size_t end_of(const Byte *out, size_t size) {
    size_t n = 0;
    while (n < size && out[n]) ++n;
    return n;
}
CRT int _mbscpy_s(Byte *out, size_t size, const Byte *s) {
    return !out || !size ? failed(BAD_ARGUMENT) : append_all(out, size, 0, s);
}
CRT int _mbscat_s(Byte *out, size_t size, const Byte *s) {
    if (!out || !size) return failed(BAD_ARGUMENT);
    const size_t at = end_of(out, size);
    return at == size ? *out = 0, failed(BAD_ARGUMENT) : append_all(out, size, at, s);
}
CRT int _mbsnbcpy_s(Byte *out, size_t size, const Byte *s, size_t bytes) {
    if (!out && !size && !bytes) return 0;
    if (!out || !size) return failed(BAD_ARGUMENT);
    return bytes ? append(out, size, 0, s, bytes) : (*out = 0);
}
CRT int _mbsnbcat_s(Byte *out, size_t size, const Byte *s, size_t bytes) {
    if (!out && !size && !bytes) return 0;
    if (!out || !size) return failed(BAD_ARGUMENT);
    const size_t at = end_of(out, size);
    if (at == size) return *out = 0, failed(BAD_ARGUMENT);
    return bytes ? append(out, size, at, s, bytes) : 0;
}
CRT Byte *_mbsnbcat(Byte *out, const Byte *s, size_t bytes) {
    if (!bytes) return out;
    if (!out || !s) return failed(BAD_ARGUMENT), NULL;
    append(out, SIZE_MAX, end_of(out, SIZE_MAX), s, bytes);
    return out;
}

// Kinds of characters
static int one_of(u32 c, u32 first, u32 last) { return c >= first && c <= last; }
CRT int _ismbcspace(u32 c) { return c == ' ' || one_of(c, 9, 13); }
CRT int _ismbcdigit(u32 c) { return one_of(c, '0', '9'); }
CRT int _ismbcupper(u32 c) { return _mbctolower(c) != c; }
CRT int _ismbclower(u32 c) { return _mbctoupper(c) != c || (c == 0xdf && ___mb_cur_max_func() == 1); }
CRT int _ismbcalpha(u32 c) { return _ismbcupper(c) || _ismbclower(c); }
CRT int _ismbcalnum(u32 c) { return _ismbcalpha(c) || _ismbcdigit(c); }
CRT int _ismbcprint(u32 c) { return c >= ' ' && c != 127; }
CRT int _ismbcpunct(u32 c) { return one_of(c, '!', '~') && !_ismbcalnum(c); }
CRT int _ismbcsymbol(u32 c) { return (void)c, 0; } // only in Japanese code pages

#ifdef _M_IX86
CRT int _mbsnbcmp(const Byte *a, const Byte *b, size_t n) { return compare(a, b, n, SIZE_MAX, 0); }
CRT Byte *_mbschr(const Byte *s, u32 code) {
    if (!s) return failed(BAD_ARGUMENT), NULL;
    return (Byte *)(code ? member(s, code) : s + end_of(s, SIZE_MAX));
}
CRT Byte *_mbspbrk(const Byte *s, const Byte *set) {
    const size_t n = _mbscspn(s, set);
    return s && set && s[n] ? (Byte *)s + n : NULL;
}
// Fills the rest with zeros and leaves no end if the text is longer.
CRT Byte *_mbsnbcpy(Byte *out, const Byte *s, size_t bytes) {
    if (!bytes) return out;
    if (!out || !s) return failed(BAD_ARGUMENT), NULL;
    size_t at = 0;
    for (size_t w; (w = width(s, bytes - at));)
        while (w--) out[at++] = *s++;
    while (at < bytes) out[at++] = 0;
    return out;
}
CRT int _setmbcp(int page) { return page >= -4 && page <= 65001 ? 0 : (failed(BAD_ARGUMENT), -1); }
CRT int _getmbcp(void) { return ___mb_cur_max_func() > 1 ? 65001 : 0; } // no pairs of bytes
#endif
