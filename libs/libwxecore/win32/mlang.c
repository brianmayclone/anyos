// SPDX-License-Identifier: MIT
// MLang: names of character sets, conversion between code pages and detection.
// Double-byte pages, UTF-7 and font linking are not available.
#include "dispatcher.h"
typedef uint8_t u8;
extern void *malloc(size_t);
extern void free(void *);
u16 *__stdcall SysAllocStringLen(const u16 *, u32);
int __stdcall LCIDToLocaleName(u32, u16 *, int, u32);
u32 __stdcall LocaleNameToLCID(const u16 *, u32);
int __stdcall GetLocaleInfoW(u32, u32, u16 *, int);

enum { POINTER = 0x80004003, BAD_ARG = 0x80070057, NO_INTERFACE = 0x80004002, NOT_IMPL = 0x80004001, NOMEM = 0x8007000e,
       FAILED = 0x80004005, NO_CLASS = 0x80040111, NO_AGGREGATION = 0x80040110 };
enum { ENTITIES = 6, USE_DEFAULT = 8, ASCII = 20127, UTF8 = 65001, UTF16 = 1200, UTF16BE = 1201, AUTO = 50001 };
#define API __declspec(dllexport) u32
#define COUNT(a) (sizeof(a) / sizeof *(a))

typedef struct { u32 number, family; u8 charset; int table; const char *web, *mail, *text; } CodePage;
#include "codepages.inc"
typedef struct { const char *name; u32 page; } Alias;
static const Alias aliases[] = {
    {"utf8", UTF8}, {"unicode-1-1-utf-8", UTF8}, {"unicode-2-0-utf-8", UTF8}, {"x-unicode-2-0-utf-8", UTF8},
    {"unicode", UTF16}, {"utf-16le", UTF16}, {"ucs-2", UTF16}, {"iso-10646-ucs-2", UTF16}, {"utf-16be", UTF16BE},
    {"ascii", ASCII}, {"ansi_x3.4-1968", ASCII}, {"iso646-us", ASCII}, {"us", ASCII}, {"cp367", ASCII},
    {"latin1", 28591}, {"l1", 28591}, {"iso_8859-1", 28591}, {"iso8859-1", 28591}, {"iso-ir-100", 28591}, {"cp819", 28591},
    {"x-ansi", 1252}, {"cp1252", 1252}, {"latin2", 28592}, {"l2", 28592}, {"iso_8859-2", 28592}, {"iso8859-2", 28592},
    {"x-cp1250", 1250}, {"cp1250", 1250}, {"x-cp1251", 1251}, {"cp1251", 1251}, {"cp1253", 1253}, {"cp1254", 1254},
    {"latin5", 28599}, {"l5", 28599}, {"iso_8859-9", 28599}, {"koi", 20866}, {"koi8", 20866}, {"koi8r", 20866},
    {"koi8-ru", 21866}, {"cyrillic", 28595}, {"iso_8859-5", 28595}, {"greek", 28597}, {"iso_8859-7", 28597},
    {"hebrew", 28598}, {"iso_8859-8", 28598}, {"arabic", 28596}, {"iso_8859-6", 28596}, {"latin3", 28593}, {"latin4", 28594},
    {"latin9", 28605}, {"iso_8859-15", 28605}, {"cp437", 437}, {"cp850", 850}, {"cp852", 852}, {"ibm866", 866},
    {"dos-874", 874}, {"tis-620", 874}, {"iso-8859-11", 874},
};
typedef struct {
    u32 flags, page, family;
    u16 text[64], web[50], header[50], body[50], fixed[32], proportional[32];
    u8 charset;
} PageInfo;
typedef struct { u32 page, internet; u16 name[50]; } CharsetInfo;
typedef struct { u32 lcid; u16 name[6], text[32]; } LocaleInfo;
typedef struct { u8 id; u32 page; u16 text[48], fixed[32], proportional[32]; } ScriptInfo;
typedef struct { u32 language, page; int percent, confidence; } Detected;
typedef struct Unknown { void *const *table; } Unknown;
typedef struct Stream Stream;
typedef struct {
    u32 (*query)(Stream *, const void *, void **);
    u32 (*add)(Stream *);
    u32 (*release)(Stream *);
    u32 (*read)(Stream *, void *, u32, u32 *);
    u32 (*write)(Stream *, const void *, u32, u32 *);
    u32 (*seek)(Stream *, int64_t, u32, uint64_t *);
} StreamOps;
struct Stream { const StreamOps *ops; };

static const u32 id_unknown[] = {0, 0, 0xc0, 0x46000000}, id_factory[] = {1, 0, 0xc0, 0x46000000};
static const u32 id_v1[] = {0x275c23e1, 0x11d03747, 0xaa00ea9f, 0x46863f00}, id_v2[] = {0xdccfc164, 0x11d22b38, 0xc000ecb7, 0x9a5d8f4f},
                 id_v3[] = {0x4e5868ab, 0x4623b157, 0x1d6acc9a, 0x04beae9c}, id_convert[] = {0xd66d6f98, 0x11d0cdaa, 0xc00022b8, 0x1fb3c94f};
static const u32 id_list[][4] = {{0x275c23e3, 0x11d03747, 0xaa00ea9f, 0x46863f00},
                                 {0x3dc39d1d, 0x11d0c030, 0xc0001bb8, 0x1fb3c94f},
                                 {0xae5f1430, 0x11d2388b, 0xc0008083, 0xa15d8f4f}};
static int same(const void *a, const u32 *b) {
    for (u32 j = 0; j < 16; ++j)
        if (((const u8 *)a)[j] != ((const u8 *)b)[j]) return 0;
    return 1;
}
static void fill(u16 *out, const char *s) {
    while ((*out++ = (u8)*s++)) {}
}
static u32 length(const u16 *s) {
    u32 n = 0;
    while (s[n]) ++n;
    return n;
}

// Names
static const CodePage *find_page(u32 number) {
    for (u32 j = 0; j < COUNT(code_pages); ++j)
        if (code_pages[j].number == number) return code_pages + j;
    return NULL;
}
static int same_name(const u16 *a, u32 n, const char *b) {
    for (; n && *b; --n, ++a, ++b) {
        u16 x = *a, y = (u8)*b;
        if (x - 'A' < 26u) x += 32;
        if (y - 'A' < 26u) y += 32;
        if (x != y) return 0;
    }
    return !n && !*b;
}
static u32 page_by_name(const u16 *s, u32 n) {
    for (u32 j = 0; j < COUNT(code_pages); ++j)
        if (same_name(s, n, code_pages[j].web)) return code_pages[j].number;
    for (u32 j = 0; j < COUNT(aliases); ++j)
        if (same_name(s, n, aliases[j].name)) return aliases[j].page;
    return 0;
}
static void page_info(const CodePage *p, PageInfo *o) {
    __builtin_memset(o, 0, sizeof *o);
    // Known to mail, browsers and dialogs, for loading and for saving.
    o->flags = 0x20060707;
    o->page = p->number;
    o->family = p->family;
    o->charset = p->charset;
    fill(o->text, p->text);
    fill(o->web, p->web);
    fill(o->header, p->mail);
    fill(o->body, p->mail);
    fill(o->fixed, "Courier New");
    fill(o->proportional, p->family == UTF16 ? "Arial" : "Times New Roman");
}

// Conversion. Both directions pass through one code point at a time.
static int decode(const CodePage *p, const u8 *s, u32 n, u32 *cp) {
    u32 c = *s;
    if (p->number == UTF16 || p->number == UTF16BE) {
        int hi = p->number == UTF16;
        if (n < 2) return 0;
        c = s[!hi] | s[hi] << 8;
        if (c - 0xd800 < 0x400u) {
            if (n < 4) return 0;
            u32 low = s[2 + !hi] | s[2 + hi] << 8;
            if (low - 0xdc00 < 0x400u) return *cp = 0x10000 + ((c - 0xd800) << 10) + low - 0xdc00, 4;
        }
        return *cp = c, 2;
    }
    if (c < 0x80) return *cp = c, 1;
    if (p->number == ASCII) return *cp = c & 0x7f, 1;
    if (p->number != UTF8) return *cp = upper_halves[p->table][c - 0x80], 1;
    u32 more = c >= 0xf0 && c < 0xf5 ? 3 : c >= 0xe0 && c < 0xf0 ? 2 : c >= 0xc2 && c < 0xe0 ? 1 : 0;
    *cp = 0xfffd;
    if (!more) return 1;
    c &= 0x3f >> more;
    for (u32 j = 1; j <= more; ++j) {
        if (j == n) return 0;
        if ((s[j] & 0xc0) != 0x80) return j;
        c = c << 6 | (s[j] & 0x3f);
    }
    static const u32 least[] = {0, 0x80, 0x800, 0x10000};
    if (c >= least[more] && c < 0x110000 && c - 0xd800 >= 0x800u) *cp = c;
    return more + 1;
}
// Bytes for one code point; 0 if the page has no such character.
static u32 encode(const CodePage *p, u32 c, u8 *o) {
    if (p->number == UTF16 || p->number == UTF16BE) {
        int hi = p->number == UTF16;
        u32 n = 0;
        u16 units[2] = {c, 0};
        if (c >= 0x10000) units[0] = 0xd7c0 + (c >> 10), units[1] = 0xdc00 | (c & 0x3ff);
        for (; n < 1u + (c >= 0x10000); ++n) o[2 * n + !hi] = units[n], o[2 * n + hi] = units[n] >> 8;
        return 2 * n;
    }
    if (c < 0x80) return *o = c, 1;
    if (p->number == ASCII) return 0;
    if (p->number != UTF8) {
        for (u32 j = 0; j < 128 && c != 0xfffd; ++j)
            if (upper_halves[p->table][j] == c) return *o = j + 0x80, 1;
        return 0;
    }
    if (c - 0xd800 < 0x800u) c = 0xfffd;
    if (c < 0x800) return o[0] = 0xc0 | c >> 6, o[1] = 0x80 | (c & 63), 2;
    if (c < 0x10000) return o[0] = 0xe0 | c >> 12, o[1] = 0x80 | (c >> 6 & 63), o[2] = 0x80 | (c & 63), 3;
    return o[0] = 0xf0 | c >> 18, o[1] = 0x80 | (c >> 12 & 63), o[2] = 0x80 | (c >> 6 & 63), o[3] = 0x80 | (c & 63), 4;
}
static u32 number_entity(u32 c, u8 *o) {
    u8 digits[8];
    u32 n = 0, k = 0;
    do digits[n++] = '0' + c % 10; while (c /= 10);
    o[k++] = '&';
    o[k++] = '#';
    while (n) o[k++] = digits[--n];
    o[k++] = ';';
    return k;
}
// Sizes are in bytes. Without a target only the needed size is returned.
// An incomplete character at the end stays with the caller.
static u32 convert(u32 from, u32 to, u32 flags, const u16 *fallback, const u8 *src, u32 *used, u8 *dst, u32 *size) {
    const CodePage *a = find_page(from), *b = find_page(to);
    u32 done = 0, n = 0;
    if (!a || !b) return 1;
    while (done < *used) {
        u32 c, k = 0;
        u8 piece[16];
        int step = decode(a, src + done, *used - done, &c);
        if (!step) break;
        if (c != 0xfeff || done || (from != UTF8 && from != UTF16 && from != UTF16BE) || to == UTF16) {
            k = encode(b, c, piece);
            if (!k && flags & ENTITIES) k = number_entity(c, piece);
            else if (!k && flags & USE_DEFAULT && fallback) {
                for (const u16 *f = fallback; *f && k + 4 <= sizeof piece; ++f) k += encode(b, *f, piece + k);
            } else if (!k) piece[k++] = '?';
        }
        if (dst) {
            if (k > *size - n) return *used = done, *size = n, FAILED;
            __builtin_memcpy(dst + n, piece, k);
        }
        n += k;
        done += step;
    }
    *used = done;
    *size = n;
    return 0;
}
static u32 byte_length(const u8 *s, u32 page) {
    u32 n = 0;
    if (page == UTF16 || page == UTF16BE) {
        while (s[n] | s[n + 1]) n += 2;
    } else while (s[n]) ++n;
    return n;
}
static u32 convert_bytes(u32 from, u32 to, u32 flags, const u16 *fallback, const u8 *src, u32 *used, u8 *dst, u32 *size) {
    u32 count, room = size && dst ? *size : 0;
    if (from == AUTO) from = 1252;
    if (!find_page(from) || !find_page(to)) {
        if (used) *used = 0;
        if (size) *size = 0;
        return 1;
    }
    if (!src || (dst && !size)) return BAD_ARG;
    count = used && *used != ~0u ? *used : byte_length(src, from);
    u32 hr = convert(from, to, flags, fallback, src, &count, dst, &room);
    if (used) *used = count;
    if (size) *size = room;
    return hr;
}
// Counts of the wide side are in characters.
static u32 to_wide(u32 from, u32 flags, const u16 *fallback, const u8 *src, u32 *used, u16 *dst, u32 *size) {
    u32 room = size && dst ? *size < 0x7fffffff ? *size * 2 : ~1u : 0;
    u32 hr = convert_bytes(from, UTF16, flags, fallback, src, used, (u8 *)dst, &room);
    if (size) *size = room / 2;
    return hr;
}
static u32 from_wide(u32 to, u32 flags, const u16 *fallback, const u16 *src, u32 *used, u8 *dst, u32 *size) {
    u32 count = used && *used != ~0u ? *used * 2 : ~0u;
    if (used && *used != ~0u && *used > 0x7fffffff) return BAD_ARG;
    u32 hr = convert_bytes(UTF16, to, flags, fallback, (const u8 *)src, &count, dst, size);
    if (used) *used = count / 2;
    return hr;
}
API ConvertINetString(u32 *mode, u32 from, u32 to, const u8 *src, u32 *used, u8 *dst, u32 *size) {
    return convert_bytes(from, to, 0, NULL, src, used, dst, size);
}
API ConvertINetMultiByteToUnicode(u32 *mode, u32 from, const u8 *src, u32 *used, u16 *dst, u32 *size) {
    return to_wide(from, 0, NULL, src, used, dst, size);
}
API ConvertINetUnicodeToMultiByte(u32 *mode, u32 to, const u16 *src, u32 *used, u8 *dst, u32 *size) {
    return from_wide(to, 0, NULL, src, used, dst, size);
}
API IsConvertINetStringAvailable(u32 from, u32 to) { return (from != AUTO && !find_page(from)) || !find_page(to); }
static u32 read_all(Stream *s, u8 **out, u32 *n) {
    u32 cap = 0, hr = 0, got;
    u8 *data = NULL;
    *n = 0;
    do {
        if (*n == cap) {
            if (cap >= 1u << 28) { hr = NOMEM; break; }
            u8 *next = malloc(cap = cap ? cap * 2 : 8192);
            if (!next) { hr = NOMEM; break; }
            if (data) __builtin_memcpy(next, data, *n);
            free(data);
            data = next;
        }
        got = 0;
        hr = s->ops->read(s, data + *n, cap - *n, &got);
        if ((int)hr < 0 || got > cap - *n) break;
        *n += got;
    } while (got);
    if ((int)hr < 0) return free(data), hr;
    *out = data;
    return 0;
}
API ConvertINetStringInIStream(u32 *mode, u32 flags, const u16 *fallback, u32 from, u32 to, Stream *in, Stream *out) {
    u8 *data, *text;
    u32 n, size, put = 0;
    if (!in || !out) return POINTER;
    if (IsConvertINetStringAvailable(from, to)) return 1;
    u32 hr = read_all(in, &data, &n);
    if (hr) return hr;
    size = n < 1u << 27 ? n * 10 : ~0u;  // an entity per input byte at most
    text = malloc(size + 1ull);
    if (!text) return free(data), NOMEM;
    hr = convert_bytes(from, to, flags, fallback, data, &n, text, &size);
    if (!hr) hr = out->ops->write(out, text, size, &put);
    free(text);
    free(data);
    return hr;
}

// Locales. The names of this interface are in lower case.
static u32 locale_name(u32 lcid, u16 *out, u32 room) {
    u16 name[85];
    if (!LCIDToLocaleName(lcid, name, COUNT(name), 0)) return FAILED;
    u32 n = length(name);
    if (!n || n >= room) return FAILED;
    for (u32 j = 0; j <= n; ++j) out[j] = name[j] - 'A' < 26u ? name[j] + 32 : name[j];
    return 0;
}
static u32 locale_by_name(const u16 *name, u32 *out) {
    if (!out || !name) return BAD_ARG;
    u16 shorter[9];
    u32 n = 0;
    *out = LocaleNameToLCID(name, 0);
    if (*out && *out != 0x1000) return 0;
    while (n < 8 && name[n] && name[n] != '-') shorter[n] = name[n], ++n;
    shorter[n] = 0;
    *out = name[n] == '-' ? LocaleNameToLCID(shorter, 0) : 0;
    if (*out == 0x1000) *out = 0;
    return *out ? 1 : FAILED;
}
API LcidToRfc1766W(u32 lcid, u16 *out, int n) {
    if (!out || n <= 0) return BAD_ARG;
    return locale_name(lcid, out, n);
}
API LcidToRfc1766A(u32 lcid, u8 *out, int n) {
    u16 name[85];
    if (!out || n <= 0) return BAD_ARG;
    u32 hr = locale_name(lcid, name, (u32)n < COUNT(name) ? (u32)n : COUNT(name)), j = 0;
    if (!hr) do out[j] = name[j]; while (name[j++]);
    return hr;
}
API Rfc1766ToLcidW(u32 *out, const u16 *name) { return locale_by_name(name, out); }
API Rfc1766ToLcidA(u32 *out, const u8 *name) {
    u16 wide[85];
    u32 n = 0;
    if (!out || !name) return BAD_ARG;
    do if (n == COUNT(wide)) return BAD_ARG; else wide[n] = name[n]; while (name[n++]);
    return locale_by_name(wide, out);
}
static u32 locale_info(u32 lcid, LocaleInfo *o) {
    __builtin_memset(o, 0, sizeof *o);
    o->lcid = lcid;
    u32 hr = locale_name(lcid, o->name, COUNT(o->name));
    if (hr) return hr;
    if (!GetLocaleInfoW(lcid, 2, o->text, COUNT(o->text))) __builtin_memcpy(o->text, o->name, sizeof o->name);
    return 0;
}

// Detection
static u32 declared_page(const u8 *s, u32 n) {
    for (u32 j = 0; j + 8 < n && j < 4096; ++j) {
        static const char key[] = "charset=";
        u32 k = 0, m = 0;
        u16 name[50];
        while (k < 8 && (s[j + k] | 32) == (key[k] | 32)) ++k;
        if (k < 8) continue;
        for (j += 8; j < n && (s[j] == '"' || s[j] == '\'' || s[j] == ' ');) ++j;
        while (j < n && m < 49 && s[j] > ' ' && s[j] != '"' && s[j] != '\'' && s[j] != ';' && s[j] != '>') name[m++] = s[j++];
        return page_by_name(name, m);
    }
    return 0;
}
static u32 detect(u32 flags, u32 preferred, const u8 *s, u32 n, Detected *out, int *count) {
    u32 page = 0, high = 0, odd = 0, even = 0, bad = 0;
    int sure = 100;
    if (!out || !count || *count <= 0 || (!s && n)) return BAD_ARG;
    if (!n) return *count = 0, 1;
    if (n >= 3 && s[0] == 0xef && s[1] == 0xbb && s[2] == 0xbf) page = UTF8;
    else if (n >= 2 && s[0] == 0xff && s[1] == 0xfe) page = UTF16;
    else if (n >= 2 && s[0] == 0xfe && s[1] == 0xff) page = UTF16BE;
    else if (flags & 8) page = declared_page(s, n);
    if (!page) {
        for (u32 j = 0; j < n; ++j) high += s[j] > 127, (j & 1 ? &odd : &even)[0] += !s[j];
        const CodePage *utf8 = find_page(UTF8);
        for (u32 j = 0, c; j < n && high;) {
            int step = decode(utf8, s + j, n - j, &c);
            if (!step) break;
            bad |= c == 0xfffd;
            j += step;
        }
        if (odd > n / 8 && !even) page = UTF16;
        else if (even > n / 8 && !odd) page = UTF16BE;
        else if (!high) page = ASCII;
        else if (!bad) page = UTF8;
        else page = find_page(preferred) ? preferred : 1252, sure = 50;
    }
    out->language = 0;
    out->page = page;
    out->percent = 100;
    out->confidence = sure;
    *count = 1;
    return 0;
}

// Lists of code pages, locales and scripts share one enumerator.
enum { PAGES, LOCALES, SCRIPTS };
static const struct { u8 id; u32 page; const char *text; } scripts[] = {
    {3, 1252, "Latin Based"}, {5, 1253, "Greek"}, {6, 1251, "Cyrillic"}, {8, 1255, "Hebrew"}, {9, 1256, "Arabic"}, {19, 874, "Thai"}};
typedef struct { void *const *table; u32 refs, kind, pos; } List;
static u32 make_list(u32 kind, u32 pos, List **out);
static u32 list_add(List *l) { return __atomic_add_fetch(&l->refs, 1, __ATOMIC_RELAXED); }
static u32 list_release(List *l) {
    u32 refs = __atomic_sub_fetch(&l->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) free(l);
    return refs;
}
static u32 list_query(List *l, const void *iid, void **out) {
    if (!out || !iid) return POINTER;
    *out = NULL;
    if (!same(iid, id_unknown) && !same(iid, id_list[l->kind])) return NO_INTERFACE;
    list_add(l);
    *out = l;
    return 0;
}
static u32 list_clone(List *l, List **out) { return make_list(l->kind, l->pos, out); }
// Without a target the entry is only passed over.
static int list_step(List *l, void *out, u32 index) {
    if (l->kind == PAGES) {
        if (l->pos >= COUNT(code_pages)) return 0;
        if (out) page_info(code_pages + l->pos, (PageInfo *)out + index);
    } else if (l->kind == SCRIPTS) {
        if (l->pos >= COUNT(scripts)) return 0;
        if (out) {
            ScriptInfo *o = (ScriptInfo *)out + index;
            __builtin_memset(o, 0, sizeof *o);
            o->id = scripts[l->pos].id;
            o->page = scripts[l->pos].page;
            fill(o->text, scripts[l->pos].text);
            fill(o->fixed, "Courier New");
            fill(o->proportional, "Times New Roman");
        }
    } else {
        // pos counts language identifiers: ten bits of language, then the region.
        LocaleInfo item;
        for (;; ++l->pos) {
            if (l->pos >= 0x4000) return 0;
            u32 lcid = (l->pos & 63) << 10 | l->pos >> 6;
            if (lcid & 0x3ff && lcid >= 0x400 && !locale_info(lcid, &item)) break;
        }
        if (out) ((LocaleInfo *)out)[index] = item;
    }
    ++l->pos;
    return 1;
}
static u32 list_next(List *l, u32 want, void *out, u32 *got) {
    u32 n = 0;
    if (!out || (!got && want != 1)) return POINTER;
    while (n < want && list_step(l, out, n)) ++n;
    if (got) *got = n;
    return n < want;
}
static u32 list_reset(List *l) { return l->pos = 0; }
static u32 list_skip(List *l, u32 n) {
    while (n && list_step(l, NULL, 0)) --n;
    return n != 0;
}
static void *const list_table[] = {list_query, list_add, list_release, list_clone, list_next, list_reset, list_skip};
static u32 make_list(u32 kind, u32 pos, List **out) {
    if (!out) return POINTER;
    List *l = *out = malloc(sizeof *l);
    if (!l) return NOMEM;
    *l = (List){list_table, 1, kind, pos};
    return 0;
}

// IMLangConvertCharset
typedef struct { void *const *table; u32 refs, from, to, flags; } Converter;
static u32 converter_add(Converter *c) { return __atomic_add_fetch(&c->refs, 1, __ATOMIC_RELAXED); }
static u32 converter_release(Converter *c) {
    u32 refs = __atomic_sub_fetch(&c->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) free(c);
    return refs;
}
static u32 converter_query(Converter *c, const void *iid, void **out) {
    if (!out || !iid) return POINTER;
    *out = NULL;
    if (!same(iid, id_unknown) && !same(iid, id_convert)) return NO_INTERFACE;
    converter_add(c);
    *out = c;
    return 0;
}
static u32 converter_init(Converter *c, u32 from, u32 to, u32 flags) {
    c->from = from;
    c->to = to;
    c->flags = flags;
    return IsConvertINetStringAvailable(from, to);
}
static u32 converter_from(Converter *c, u32 *out) { return out ? *out = c->from, 0 : POINTER; }
static u32 converter_to(Converter *c, u32 *out) { return out ? *out = c->to, 0 : POINTER; }
static u32 converter_flags(Converter *c, u32 *out) { return out ? *out = c->flags, 0 : POINTER; }
static u32 converter_bytes(Converter *c, const u8 *src, u32 *used, u8 *dst, u32 *size) {
    return convert_bytes(c->from, c->to, c->flags, NULL, src, used, dst, size);
}
static u32 converter_wide(Converter *c, const u8 *src, u32 *used, u16 *dst, u32 *size) { return to_wide(c->from, c->flags, NULL, src, used, dst, size); }
static u32 converter_narrow(Converter *c, const u16 *src, u32 *used, u8 *dst, u32 *size) {
    return from_wide(c->to, c->flags, NULL, src, used, dst, size);
}
static void *const converter_table[] = {converter_query, converter_add, converter_release, converter_init, converter_from, converter_to,
                                        converter_flags, converter_bytes, converter_wide, converter_narrow};

// The object has no state, so one instance serves every version and caller.
static void *const table1[], *const table3[], *const factory_table[];
static Unknown version1 = {table1}, version3 = {table3}, factory = {factory_table};
static u32 keep(void *o) { return 2; }
static u32 object_query(void *o, const void *iid, void **out) {
    if (!out || !iid) return POINTER;
    *out = same(iid, id_v1) ? &version1 : same(iid, id_unknown) || same(iid, id_v2) || same(iid, id_v3) ? &version3 : NULL;
    return *out ? 0 : NO_INTERFACE;
}
static u32 page_count(void *o, u32 *out) { return out ? *out = COUNT(code_pages), 0 : BAD_ARG; }
static u32 get_page(void *o, u32 number, u32 language, PageInfo *out) {
    const CodePage *p = find_page(number);
    if (!out) return BAD_ARG;
    return p ? page_info(p, out), 0 : FAILED;
}
static u32 get_page1(void *o, u32 number, PageInfo *out) { return get_page(o, number, 0, out); }
static u32 get_family(void *o, u32 number, u32 *out) {
    const CodePage *p = find_page(number);
    if (!out) return BAD_ARG;
    *out = p ? p->family : 0;
    return p ? 0 : FAILED;
}
static u32 list_pages(void *o, u32 flags, u32 language, List **out) { return make_list(PAGES, 0, out); }
static u32 list_pages1(void *o, u32 flags, List **out) { return make_list(PAGES, 0, out); }
static u32 get_charset(void *o, const u16 *name, CharsetInfo *out) {
    if (!name || !out) return BAD_ARG;
    u32 n = length(name), page = n < 50 ? page_by_name(name, n) : 0;
    if (!page) return FAILED;
    __builtin_memset(out, 0, sizeof *out);
    out->page = find_page(page)->family;
    out->internet = page;
    __builtin_memcpy(out->name, name, n * 2);
    return 0;
}
static u32 convertible(void *o, u32 from, u32 to) { return IsConvertINetStringAvailable(from, to); }
static u32 convert1(void *o, u32 *mode, u32 from, u32 to, const u8 *src, u32 *used, u8 *dst, u32 *size) {
    return convert_bytes(from, to, 0, NULL, src, used, dst, size);
}
static u32 widen1(void *o, u32 *mode, u32 from, const u8 *src, u32 *used, u16 *dst, u32 *size) { return to_wide(from, 0, NULL, src, used, dst, size); }
static u32 narrow1(void *o, u32 *mode, u32 to, const u16 *src, u32 *used, u8 *dst, u32 *size) { return from_wide(to, 0, NULL, src, used, dst, size); }
static u32 convert_reset(void *o) { return 0; }
static u32 get_name(void *o, u32 lcid, u16 **out) {
    u16 name[85];
    if (!out) return BAD_ARG;
    *out = NULL;
    u32 hr = locale_name(lcid, name, COUNT(name));
    if (hr) return hr;
    *out = SysAllocStringLen(name, length(name));
    return *out ? 0 : NOMEM;
}
static u32 get_lcid(void *o, u32 *out, const u16 *name) { return locale_by_name(name, out); }
static u32 list_locales(void *o, u32 language, List **out) { return make_list(LOCALES, 0, out); }
static u32 list_locales1(void *o, List **out) { return make_list(LOCALES, 0, out); }
static u32 get_locale(void *o, u32 lcid, u32 language, LocaleInfo *out) { return out ? locale_info(lcid, out) : BAD_ARG; }
static u32 get_locale1(void *o, u32 lcid, LocaleInfo *out) { return get_locale(o, lcid, 0, out); }
static u32 make_converter(void *o, u32 from, u32 to, u32 flags, Converter **out) {
    if (!out) return BAD_ARG;
    *out = NULL;
    if (IsConvertINetStringAvailable(from, to)) return 1;
    Converter *c = *out = malloc(sizeof *c);
    if (!c) return NOMEM;
    *c = (Converter){converter_table, 1, from, to, flags};
    return 0;
}
static u32 convert_stream(void *o, u32 *mode, u32 flags, const u16 *fallback, u32 from, u32 to, Stream *in, Stream *out) {
    return ConvertINetStringInIStream(mode, flags, fallback, from, to, in, out);
}
static u32 widen2(void *o, u32 *mode, u32 from, const u8 *src, u32 *used, u16 *dst, u32 *size, u32 flags, const u16 *fallback) {
    return to_wide(from, flags, fallback, src, used, dst, size);
}
static u32 narrow2(void *o, u32 *mode, u32 to, const u16 *src, u32 *used, u8 *dst, u32 *size, u32 flags, const u16 *fallback) {
    return from_wide(to, flags, fallback, src, used, dst, size);
}
static u32 detect_stream(void *o, u32 flags, u32 preferred, Stream *in, Detected *out, int *count) {
    uint64_t start;
    u8 *data;
    u32 n = 0, got;
    if (!in) return BAD_ARG;
    u32 hr = in->ops->seek(in, 0, 1, &start);
    if (hr) return hr;
    if (!(data = malloc(32768))) return NOMEM;
    do {
        got = 0;
        hr = in->ops->read(in, data + n, 32768 - n, &got);
        n += got;
    } while ((int)hr >= 0 && got && n < 32768);
    if ((int)hr >= 0) hr = detect(flags, preferred, data, n, out, count);
    in->ops->seek(in, start, 0, NULL);
    free(data);
    return hr;
}
static u32 detect_bytes(void *o, u32 flags, u32 preferred, const u8 *src, int *size, Detected *out, int *count) {
    if (!src || !size) return BAD_ARG;
    return detect(flags, preferred, src, *size < 0 ? byte_length(src, UTF8) : (u32)*size, out, count);
}
static u32 validate(void *o, u32 page, uintptr_t window) { return !find_page(page); }
static u32 validate2(void *o, u32 page, uintptr_t window, u32 flags) { return !find_page(page); }
static u32 describe(void *o, u32 page, u32 lcid, u16 *out, int room) {
    const CodePage *p = find_page(page);
    int n = 0;
    if (!p) return FAILED;
    while (p->text[n]) ++n;
    if (!out || room <= n) return BAD_ARG;
    fill(out, p->text);
    return 0;
}
static u32 installable(void *o, u32 page) { return !find_page(page); }
static u32 set_source(void *o, u32 source) { return 0; }
static u32 script_count(void *o, u32 *out) { return out ? *out = COUNT(scripts), 0 : BAD_ARG; }
static u32 list_scripts(void *o, u32 flags, u32 language, List **out) { return make_list(SCRIPTS, 0, out); }
// Pages that hold the whole text, the preferred ones first.
static u32 outbound(void *o, u32 flags, const u16 *text, u32 n, const u32 *preferred, u32 preferred_count, u32 *out, u32 *count, const u16 *special) {
    u32 found = 0;
    if (!text || !n || !out || !count || (preferred_count && !preferred)) return BAD_ARG;
    if (n == ~0u) n = length(text);
    for (u32 j = 0; j < preferred_count + COUNT(code_pages) && found < *count; ++j) {
        if (j >= preferred_count && flags & 0x20) break;
        const CodePage *p = j < preferred_count ? find_page(preferred[j]) : code_pages + j - preferred_count;
        int fits = p != NULL;
        for (u32 k = 0; k < found; ++k) fits &= out[k] != p->number;
        for (u32 k = 0, c; fits && k < n;) {
            u8 piece[4];
            int step = decode(find_page(UTF16), (const u8 *)(text + k), (n - k) * 2, &c);
            int filtered = 0;
            for (const u16 *s = flags & 0x40 ? special : NULL; s && *s; ++s) filtered |= *s == c;
            if (!step) break;
            fits = filtered || encode(p, c, piece);
            k += step / 2;
        }
        if (fits) out[found++] = p->number;
    }
    *count = found;
    return found ? 0 : 1;
}
static u32 outbound_stream(void *o, u32 flags, Stream *in, const u32 *preferred, u32 preferred_count, u32 *out, u32 *count, const u16 *special) {
    u8 *data;
    u32 n;
    if (!in) return BAD_ARG;
    u32 hr = read_all(in, &data, &n);
    if (hr) return hr;
    hr = outbound(o, flags, (const u16 *)data, n / 2, preferred, preferred_count, out, count, special);
    free(data);
    return hr;
}
static void *const table1[] = {object_query, keep, keep, page_count, get_page1, get_family, list_pages1, get_charset, convertible, convert1,
                               widen1, narrow1, convert_reset, get_name, get_lcid, list_locales1, get_locale1, make_converter};
static void *const table3[] = {object_query, keep, keep, page_count, get_page, get_family, list_pages, get_charset, convertible, convert1,
                               widen1, narrow1, convert_reset, get_name, get_lcid, list_locales, get_locale, make_converter, convert_stream,
                               widen2, narrow2, detect_stream, detect_bytes, validate, describe, installable, set_source, script_count,
                               list_scripts, validate2, outbound, outbound_stream};
static u32 factory_query(void *o, const void *iid, void **out) {
    if (!out || !iid) return POINTER;
    *out = same(iid, id_unknown) || same(iid, id_factory) ? &factory : NULL;
    return *out ? 0 : NO_INTERFACE;
}
static u32 factory_create(void *o, void *outer, const void *iid, void **out) {
    if (out) *out = NULL;
    return outer ? NO_AGGREGATION : object_query(o, iid, out);
}
static u32 factory_lock(void *o, int lock) { return 0; }
static void *const factory_table[] = {factory_query, keep, keep, factory_create, factory_lock};
int wxe_mlang_class(const void *id) {
    static const u32 multi_language[] = {0x275c23e2, 0x11d03747, 0xaa00ea9f, 0x46863f00};
    return same(id, multi_language);
}
u32 wxe_mlang_factory(const void *iid, void **out) { return factory_query(&factory, iid, out); }
API MLangGetClassObject(const void *id, const void *iid, void **out) {
    if (out) *out = NULL;
    return !id || !wxe_mlang_class(id) ? NO_CLASS : factory_query(&factory, iid, out);
}
API MLangCanUnloadNow(void) { return 1; }
