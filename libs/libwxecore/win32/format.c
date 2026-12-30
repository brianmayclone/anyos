// SPDX-License-Identifier: MIT
// PE32 passes DWORDs (including unaligned pairs for 64-bit arguments).
// PE32+ uses one pointer-sized slot per argument, even for an int.
#ifdef _M_IX86
#include "runtime.h"
extern int *_errno(void);
extern void *malloc(size_t);
extern void free(void *);
int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
#else
#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
typedef uint8_t u8;
typedef uint16_t u16;
typedef uint32_t u32;
#define CRT __declspec(dllexport)
#define WIN(name, bytes) CRT
#define IMPORT __declspec(dllimport)
IMPORT int *_errno(void);
IMPORT uintptr_t GetProcessHeap(void);
IMPORT void *HeapAlloc(uintptr_t, u32, size_t);
IMPORT int HeapFree(uintptr_t, u32, void *);
IMPORT int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
IMPORT int WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
static void *malloc(size_t n) { return HeapAlloc(GetProcessHeap(), 0, n); }
static void free(void *p) { HeapFree(GetProcessHeap(), 0, p); }
#endif

#include "format_positions.h"
typedef uintptr_t Arg;
static uint64_t next64(const Arg **args) {
    uint64_t value = *(*args)++;
#ifdef _M_IX86
    value |= (uint64_t)*(*args)++ << 32;
#endif
    return value;
}

typedef struct {
    void *dest;
    size_t size;
    u32 used;
    int wide;
    const void *locale; // for the decimal point, NULL is the locale of the thread
    int invariant;
    const Arg *numbered; // the first argument if the format may name them (%2$s)
#ifdef _M_IX86
    Positions *positions;
    int checked_stream;
#endif
} Buffer;
#ifdef _M_IX86
#define WxeDecimalPoint(locale) '.'
#else
__declspec(dllimport) int WxeDecimalPoint(const void *locale);
#endif
static unsigned unit(const void *src, int wide, u32 i) {
    return wide ? ((const u16 *)src)[i] : ((const u8 *)src)[i];
}
static void put(Buffer *b, u32 i, unsigned v) {
    if (i >= b->size)
        return;
    if (b->wide)
        ((u16 *)b->dest)[i] = (u16)v;
    else
        ((u8 *)b->dest)[i] = (u8)v;
}
static void pad(Buffer *b, unsigned ch, int n) {
    if (n <= 0)
        return;
    u32 start = b->used;
    if ((u32)n > INT32_MAX - start) {
        b->used = INT32_MAX;
        return;
    }
    b->used += n;
    for (u32 j = start; j < b->used && j < b->size; j++)
        put(b, j, ch);
}
static u32 quotient(uint64_t *n, u32 radix) {
#ifdef _M_IX86
    u32 hi = (u32)(*n >> 32), q, r;
    __asm__ volatile("divl %4" : "=a"(q), "=d"(r) : "a"((u32)*n), "d"(hi % radix), "rm"(radix) : "cc");
    *n = ((uint64_t)(hi / radix) << 32) | q;
    return r;
#else
    u32 r = *n % radix;
    *n /= radix;
    return r;
#endif
}

// Integer input uses the same unit reader and 64/32 divide as formatting.
// Compute a cutoff once, then keep scanning past overflow for the end pointer.
static u32 int_digit(u32 ch) {
    if (ch >= '0' && ch <= '9')
        return ch - '0';
    ch |= 32;
    return ch >= 'a' && ch <= 'z' ? ch - 'a' + 10 : 36;
}
static u32 read_unit(const void *src, int wide, u32 index, u32 count) {
    return index < count ? unit(src, wide, index) : 0;
}
static uint64_t parse_integer(const void *src, u32 *end, int base, int wide, int bits, int sign, u32 count) {
    *end = 0;
    if (!src || base < 0 || base == 1 || base > 36) {
        *_errno() = 22;
        return 0;
    }
    u32 i = 0, c;
    while ((c = read_unit(src, wide, i, count)) == ' ' || (c >= 9 && c <= 13))
        ++i;
    int negative = c == '-';
    if (negative || c == '+')
        ++i;
    if ((!base || base == 16) && read_unit(src, wide, i, count) == '0' &&
        (read_unit(src, wide, i + 1, count) | 32) == 'x' && int_digit(read_unit(src, wide, i + 2, count)) < 16) {
        i += 2;
        base = 16;
    }
    if (!base)
        base = read_unit(src, wide, i, count) == '0' ? 8 : 10;
    uint64_t limit = bits == 32 ? UINT32_MAX : UINT64_MAX;
    if (sign)
        limit = (limit >> 1) + negative;
    uint64_t cutoff = limit, value = 0;
    u32 last = quotient(&cutoff, (u32)base);
    int overflow = 0;
    for (; (c = int_digit(read_unit(src, wide, i, count))) < (u32)base; ++i) {
        if (value > cutoff || (value == cutoff && c > last))
            overflow = 1;
        if (!overflow)
            value = value * (u32)base + c;
        *end = i + 1;
    }
    if (overflow) {
        *_errno() = 34;
        if (!sign)
            return limit;
        value = limit;
    }
    return negative ? 0 - value : value;
}

#define PARSE_INTEGER(name, type, ch, sign)                                             \
    CRT type name(const ch *s, ch **end, int base) {                                   \
        u32 count;                                                                       \
        uint64_t n = parse_integer(s, &count, base, sizeof(ch) == 2, sizeof(type) * 8, sign, UINT32_MAX); \
        if (end)                                                                         \
            *end = s ? (ch *)s + count : NULL;                                           \
        return (type)n;                                                                  \
    }
PARSE_INTEGER(strtol, long, char, 1)
PARSE_INTEGER(strtoul, unsigned long, char, 0)
PARSE_INTEGER(strtoll, int64_t, char, 1)
PARSE_INTEGER(strtoull, uint64_t, char, 0)
PARSE_INTEGER(wcstol, long, u16, 1)
PARSE_INTEGER(wcstoul, unsigned long, u16, 0)
PARSE_INTEGER(wcstoll, int64_t, u16, 1)
PARSE_INTEGER(wcstoull, uint64_t, u16, 0)
#undef PARSE_INTEGER
CRT int64_t _strtoi64(const char *s, char **end, int base) { return strtoll(s, end, base); }
CRT uint64_t strtoumax(const char *s, char **end, int base) { return strtoull(s, end, base); }
CRT uint64_t _strtoui64(const char *s, char **end, int base) { return strtoull(s, end, base); }
CRT int64_t _wcstoi64(const u16 *s, u16 **end, int base) { return wcstoll(s, end, base); }
CRT uint64_t _wcstoui64(const u16 *s, u16 **end, int base) { return wcstoull(s, end, base); }
CRT int atoi(const char *s) { return strtol(s, NULL, 10); }
CRT long atol(const char *s) { return strtol(s, NULL, 10); }
CRT int64_t atoll(const char *s) { return strtoll(s, NULL, 10); }
CRT int64_t _atoi64(const char *s) { return strtoll(s, NULL, 10); }
CRT int _wtoi(const u16 *s) { return wcstol(s, NULL, 10); }
CRT long _wtol(const u16 *s) { return wcstol(s, NULL, 10); }
CRT int64_t _wtoi64(const u16 *s) { return wcstoll(s, NULL, 10); }

static int number(const void *fmt, int wide, u32 *at, const Arg **args) {
    int val = 0;
    if (unit(fmt, wide, *at) == '*') {
        ++*at;
        return (int)*(*args)++;
    }
    for (;;) {
        unsigned n = unit(fmt, wide, *at) - '0';
        if (n > 9)
            return val;
        if (val > INT32_MAX / 10 || (val == INT32_MAX / 10 && n > 7))
            return INT32_MIN;
        val = val * 10 + (int)n;
        ++*at;
    }
}
// The number in front of a '$', 0 if there is none.
static u32 position(const void *fmt, int wide, u32 *at) {
    u32 n = 0, i = *at;
    for (unsigned digit; (digit = unit(fmt, wide, i) - '0') <= 9; ++i)
        if (n <= 100) n = n * 10 + digit;
    if (!n || unit(fmt, wide, i) != '$') return 0;
    *at = i + 1;
    return n;
}
// A width or precision. With numbered arguments a '*' names one, too.
static unsigned argument_offset(const Buffer *b, unsigned n) {
#ifdef _M_IX86
    if (b->positions) return b->positions->offset[n - 1];
#else
    (void)b;
#endif
    return n - 1;
}
static int amount(const Buffer *b, const void *fmt, u32 *at, const Arg **args, int numbered) {
    if (!numbered || unit(fmt, b->wide, *at) != '*') return number(fmt, b->wide, at, args);
    ++*at;
    u32 n = position(fmt, b->wide, at);
#ifdef _M_IX86
    if (b->positions && b->positions->collecting)
        return record_type(b->positions, n, 'I') ? 0 : INT32_MIN;
#endif
    return n && n <= MOST_NUMBERED ? (int)b->numbered[argument_offset(b, n)] : INT32_MIN;
}
static int convert(int wide, const void *src, int n, void *dst, int cap) {
    return wide ? MultiByteToWideChar(0, 0, src, n, dst, cap)
                : WideCharToMultiByte(0, 0, src, n, dst, cap, NULL, NULL);
}
static int string(Buffer *b, const void *src, int wide, int one, int precision, int width, int left) {
    if (!src) {
        src = "(null)";
        wide = 0;
    }
    int n = one;
    if (!one)
        while (n < INT32_MAX && (precision < 0 || n < precision) && unit(src, wide, n))
            n++;
    void *owned = NULL;
    if (n && wide != b->wide) {
        int size = convert(b->wide, src, n, NULL, 0);
        if (size <= 0 || (owned = malloc((u32)size << b->wide)) == NULL)
            return 0;
        if (convert(b->wide, src, n, owned, size) != size) {
            free(owned);
            return 0;
        }
        src = owned;
        n = size;
        if (!one && precision >= 0 && n > precision)
            n = precision;
    }
    if (!left)
        pad(b, ' ', width - n);
    for (int j = 0; j < n && b->used < INT32_MAX; j++)
        put(b, b->used++, unit(src, b->wide, j));
    if (left)
        pad(b, ' ', width - n);
    if (owned)
        free(owned);
    return 1;
}

// Decimal formatting without x87/SSE state or a host CRT. A binary64
// value is an integer times 2^e. For negative e, multiply by 5^(-e) and
// shift the decimal point. Even the smallest subnormal needs at most
// 53 binary digits times 5^1074, under 770 decimal digits before rounding.
static int decimal(Buffer *b, uint64_t raw, u32 options, int precision, int width, int left,
                 int zero, int plus, int space, int alt, int conversion) {
    int upper = conversion >= 'A' && conversion <= 'Z';
    int general = conversion == 'g' || conversion == 'G';
    int scientific = conversion == 'e' || conversion == 'E';
    unsigned exponent = (raw >> 52) & 2047;
    uint64_t significand = raw & ((UINT64_C(1) << 52) - 1);
    char sign = raw >> 63 ? '-' : plus ? '+' : space ? ' ' : 0;
    if (exponent == 2047) {
        const char *name = significand ? (upper ? "NAN" : "nan") : (upper ? "INF" : "inf");
        int padding = width - 3 - !!sign;
        if (!left) pad(b, ' ', padding);
        if (sign) put(b, b->used++, sign);
        for (int i = 0; i < 3; ++i)
            put(b, b->used++, name[i]);
        if (left) pad(b, ' ', padding);
        return b->used < INT32_MAX;
    }
    int power = exponent ? (int)exponent - 1075 : -1074;
    if (exponent)
        significand |= UINT64_C(1) << 52;
    if (!significand)
        power = 0;
    while (power < 0 && !(significand & 1)) {
        ++power;
        significand >>= 1;
    }
    u8 digits[780];
    int count = 0, places = power < 0 ? -power : 0;
    do {
        digits[count++] = quotient(&significand, 10);
    } while (significand);
    unsigned factor = power < 0 ? 5 : 2;
    for (int i = power < 0 ? -power : power; i > 0; --i) {
        unsigned carry = 0;
        for (int j = 0; j < count; ++j) {
            unsigned product = digits[j] * factor + carry;
            digits[j] = product % 10;
            carry = product / 10;
        }
        if (carry)
            digits[count++] = carry;
    }
    if (precision < 0)
        precision = 6;
    // General format counts significant digits, scientific format counts
    // digits after the leading digit. Round before choosing the %g notation
    // because carrying into a new decade can change that choice.
    if (general && !precision)
        precision = 1;
    int cut = general ? count - precision
                      : scientific ? count - 1 - precision : places - precision;
    if (cut > 0 && cut <= count) {
        int next = digits[cut - 1];
        // STANDARD_ROUNDING selects ties-to-even. Older UCRT callers
        // round a halfway value away from zero.
        int up = next >= 5;
        if (next == 5 && (options & 0x20)) {
            up = cut < count && (digits[cut] & 1);
            for (int j = 0; j < cut - 1 && !up; ++j)
                up = digits[j] != 0;
        }
        if (up) {
            int j = cut;
            while (j < count && digits[j] == 9)
                digits[j++] = 0;
            if (j == count)
                digits[count++] = 1;
            else
                ++digits[j];
        }
    }
    int exp10 = count - places - 1;
    if (general)
        scientific = exp10 < -4 || exp10 >= precision;
    if (scientific)
        places = count - 1;
    if (general) {
        if (!alt) {
            int first = cut > 0 ? cut : 0;
            while (first < places && first < count && !digits[first])
                ++first;
            precision = places > first ? places - first : 0;
        } else {
            int64_t fraction = (int64_t)precision - (scientific ? 0 : exp10) - 1;
            if (fraction >= INT32_MAX)
                return 0;
            precision = (int)fraction;
        }
    }
    int magnitude = exp10 < 0 ? -exp10 : exp10;
    int suffix = scientific ? (magnitude >= 100 || (options & 0x10) ? 5 : 4) : 0;
    int point = precision || alt;
    int whole = count > places ? count - places : 1;
    if (precision >= INT32_MAX - whole - point - !!sign - suffix)
        return 0;
    int length = whole + point + !!sign + precision + suffix;
    int padding = width > length ? width - length : 0;
    if (b->used >= (u32)(INT32_MAX - length - padding))
        return 0;
    if (!left && !zero)
        pad(b, ' ', padding);
    if (sign)
        put(b, b->used++, sign);
    if (!left && zero)
        pad(b, '0', padding);
    for (int j = places + whole - 1; j >= places; --j)
        put(b, b->used++, '0' + (j < count ? digits[j] : 0));
    if (point)
        put(b, b->used++, b->invariant ? '.' : WxeDecimalPoint(b->locale));
    for (int j = 0; j < precision && j < places; ++j) {
        int index = places - j - 1;
        put(b, b->used++, '0' + (index < count ? digits[index] : 0));
    }
    if (precision > places)
        pad(b, '0', precision - places);
    if (scientific) {
        put(b, b->used++, upper ? 'E' : 'e');
        put(b, b->used++, exp10 < 0 ? '-' : '+');
        if (suffix == 5)
            put(b, b->used++, '0' + magnitude / 100);
        put(b, b->used++, '0' + magnitude / 10 % 10);
        put(b, b->used++, '0' + magnitude % 10);
    }
    if (left)
        pad(b, ' ', padding);
    return 1;
}

static int render(Buffer *b, const void *fmt, const Arg *args, u32 options, int user32) {
    enum { UNDECIDED, IN_ORDER, NUMBERED };
    u32 pos = 0, kind = b->numbered ? UNDECIDED : IN_ORDER;
    int wide = b->wide;
#define CUR unit(fmt, wide, pos)
    while (CUR && b->used < INT32_MAX) {
        unsigned ch = CUR;
        pos++;
        if (ch != '%') {
            put(b, b->used++, ch);
            continue;
        }
        if (CUR == '%') {
            pos++;
            put(b, b->used++, '%');
            continue;
        }
        if (!args)
            return 0;
        // The first conversion decides, the others have to be alike.
        u32 index = 0;
        if (b->numbered) {
            u32 n = position(fmt, wide, &pos), now = n ? NUMBERED : IN_ORDER;
            if (n > MOST_NUMBERED || (kind && kind != now)) return 0;
            kind = now;
            index = n;
#ifdef _M_IX86
            if (!index && b->positions && b->positions->collecting) return 1;
#endif
        }
        int left = 0, zero = 0, plus = 0, space = 0, alt = 0;
        for (;;) {
            if (CUR == '-')
                left = 1;
            else if (CUR == '0')
                zero = 1;
            else if (CUR == '+')
                plus = 1;
            else if (CUR == ' ')
                space = 1;
            else if (CUR == '#')
                alt = 1;
            else
                break;
            pos++;
        }
        int width = amount(b, fmt, &pos, &args, index != 0), precision = -1;
        if (width == INT32_MIN)
            return 0;
        if (width < 0) {
            left = 1;
            width = -width;
        }
        if (CUR == '.') {
            pos++;
            precision = amount(b, fmt, &pos, &args, index != 0);
            if (precision == INT32_MIN)
                return 0;
            if (precision < 0)
                precision = -1;
        }
        int bytes = 4, text = -1;
        if (CUR == 'h') {
            pos++;
            text = 0;
            bytes = 2;
            if (CUR == 'h') {
                pos++;
                bytes = 1;
            }
        } else if (CUR == 'l' || CUR == 'w') {
            pos++;
            text = 1;
            if (CUR == 'l') {
                pos++;
                bytes = 8;
            }
        } else if (CUR == 'I') {
            pos++;
            if (CUR == '6' && unit(fmt, wide, pos + 1) == '4') {
                bytes = 8;
                pos += 2;
            } else if (CUR == '3' && unit(fmt, wide, pos + 1) == '2')
                pos += 2;
            else
                bytes = sizeof(void *);
        } else if (CUR == 'j') {
            pos++;
            bytes = 8;
        } else if (CUR == 'z' || CUR == 't') {
            bytes = sizeof(void *);
            pos++;
        } else if (CUR == 'T' && !user32) { // characters of the function's width
            pos++;
            text = wide;
        } else if (CUR == 'L' && !user32) { // long double is a double
            pos++;
        }
        ch = CUR;
        pos++;
        if (text < 0 && (ch == 's' || ch == 'S' || ch == 'c' || ch == 'C'))
            text = (wide && (options & 4)) ^ (ch == 'S' || ch == 'C');
        int floating = ch == 'f' || ch == 'F' || ch == 'g' || ch == 'G' || ch == 'e' || ch == 'E';
#ifdef _M_IX86
        if (b->positions && b->positions->collecting) {
            u8 type;
            if (floating) type = 'D';
            else if (ch == 's' || ch == 'S') type = text ? 'W' : 'S';
            else if (ch == 'p') type = 'P';
            else if (ch == 'c' || ch == 'C') type = 'I';
            else if (ch == 'd' || ch == 'i' || ch == 'o' || ch == 'x' || ch == 'X' || ch == 'u')
                type = bytes == 8 ? 'Q' : 'I';
            else return 0;
            if (!record_type(b->positions, index, type)) return 0;
            continue;
        }
#endif
        if (index) args = b->numbered + argument_offset(b, index);
        if (floating) {
            uint64_t raw = next64(&args);
            if (!decimal(b, raw, options, precision, width, left, zero, plus, space, alt, ch))
                return 0;
            continue;
        }
        if (ch == 's' || ch == 'S' || ch == 'c' || ch == 'C') {
            int one = ch == 'c' || ch == 'C';
            const void *value = one ? (const void *)args : (const void *)*args;
            args++;
#ifdef _M_IX86
            if (!value && b->checked_stream) return 0;
#endif
            if (!string(b, value, text, one, precision, width, left))
                return 0;
            continue;
        }
        int sign = ch == 'i' || ch == 'd';
        if (!sign && ch != 'u' && ch != 'o' && ch != 'x' && ch != 'X' && ch != 'p')
            return 0;
        if (ch == 'p')
            bytes = sizeof(void *);
        uint64_t n = bytes == 8 ? next64(&args) : (u32)*args++;
        if (bytes == 1)
            n = (u8)n;
        else if (bytes == 2)
            n = (u16)n;
        int negative = 0;
        if (sign) {
            int64_t value = bytes == 1   ? (int8_t)n
                            : bytes == 2 ? (int16_t)n
                            : bytes == 4 ? (int32_t)n
                                         : (int64_t)n;
            negative = value < 0;
            n = negative ? 0 - (uint64_t)value : (uint64_t)value;
        }
        u32 radix = ch == 'o' ? 8 : ch == 'X' || ch == 'x' || ch == 'p' ? 16 : 10;
        const char *alphabet = ch == 'x' ? "0123456789abcdef" : "0123456789ABCDEF";
        char digits[24], prefix[2];
        int len = 0, count = 0;
        if (ch == 'p')
            precision = 2 * sizeof(void *);
        if (sign && (negative || plus || space))
            prefix[count++] = negative ? '-' : plus ? '+' : ' ';
        // USER32 counts the hexadecimal prefix outside the requested
        // digit width. CRT printf includes it and suppresses it for zero.
        int user_hex = user32 && alt && (ch == 'x' || ch == 'X');
        if (alt && radix == 16 && (n || user_hex)) {
            prefix[count++] = '0';
            prefix[count++] = ch == 'x' ? 'x' : 'X';
        }
        if (n || precision != 0)
            do {
                digits[len++] = alphabet[quotient(&n, radix)];
            } while (n);
        if (alt && radix == 8 && (!len || digits[len - 1] != '0') && precision <= len)
            precision = len + 1;
        int zeros = precision > len ? precision - len : 0;
        int padding = width - (user_hex ? 0 : count) - len - zeros;
        if (padding > 0 && zero && !left && precision < 0) {
            zeros += padding;
            padding = 0;
        }
        if (!left)
            pad(b, ' ', padding);
        for (int i = 0; i < count && b->used < INT32_MAX; i++)
            put(b, b->used++, prefix[i]);
        pad(b, '0', zeros);
        while (len && b->used < INT32_MAX)
            put(b, b->used++, digits[--len]);
        if (left)
            pad(b, ' ', padding);
    }
#undef CUR
    return b->used < INT32_MAX;
}

#define NUMBERED_ARGUMENTS (UINT64_C(1) << 63) // ours, not one of the CRT's options
static int format(uint64_t options, void *dst, size_t cap, size_t limit, const void *fmt, const Arg *args, int wide,
                  int secure, int user32, const void *locale) {
    Buffer b = {.dest = dst, .size = cap, .wide = wide, .locale = locale, .invariant = user32,
                .numbered = options & NUMBERED_ARGUMENTS ? args : NULL};
    if (!fmt || (!dst && cap) || (secure && !cap) || (wide && cap > SIZE_MAX / 2)) {
        *_errno() = 22;
        return -1;
    }
    if (secure && limit < cap)
        b.size = limit + 1;
#ifdef _M_IX86
    Positions positions;
    if (b.numbered) {
        positions = (Positions){.collecting = 1};
        Buffer probe = {.wide = wide, .numbered = args, .positions = &positions};
        if (!render(&probe, fmt, args, (u32)options, user32) || !finish_positions(&positions)) {
            put(&b, 0, 0);
            *_errno() = 22;
            return -1;
        }
        b.positions = &positions;
    }
    b.checked_stream = (options >> 62) & 1;
#endif
    if (!render(&b, fmt, args, (u32)options, user32)) {
        put(&b, 0, 0);
        *_errno() = 22;
        return -1;
    }
    if (b.used < b.size) {
        put(&b, b.used, 0);
        return b.used;
    }
    if (secure) {
        if (limit == SIZE_MAX || limit < cap)
            put(&b, b.size - 1, 0);
        else {
            put(&b, 0, 0);
            *_errno() = 34;
        }
        return -1;
    }
    if (b.size && !(options & 1))
        put(&b, b.size - 1, 0);
    if (!b.size || (options & 2) || ((options & 1) && b.used == b.size))
        return b.used;
    return -1;
}

#include <stdarg.h>
// USER32 formats at most 1024 characters. A longer text is cut.
static int user_format(void *dst, const void *fmt, const Arg *args, int wide) {
    enum { CAPACITY = sizeof(void *) == 8 ? 1025 : 1024 };
    int n = format(wide ? 4 : 0, dst, CAPACITY, 0, fmt, args, wide, 0, 1, NULL);
    if (n >= 0 || !dst || !fmt) return n;
    for (n = 0; wide ? ((u16 *)dst)[n] : ((char *)dst)[n];) ++n;
    return n;
}
int WIN(wvsprintfW, 12) wvsprintfW(u16 *dst, const u16 *fmt, const Arg *args) {
    return user_format(dst, fmt, args, 1);
}
int WIN(wvsprintfA, 12) wvsprintfA(char *dst, const char *fmt, const Arg *args) {
    return user_format(dst, fmt, args, 0);
}
#ifdef _M_IX86
// USER32 variadic functions use cdecl, unlike their va_list counterparts.
CRT int wsprintfW(u16 *dst, const u16 *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int n = wvsprintfW(dst, fmt, (const Arg *)ap);
    va_end(ap);
    return n;
}
CRT int wsprintfA(char *dst, const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int n = wvsprintfA(dst, fmt, (const Arg *)ap);
    va_end(ap);
    return n;
}
#endif

#define FORMAT(name, type, wide)                                                                            \
    CRT int __stdio_common_v##name(uint64_t opts, type *dst, size_t cap, const type *fmt, void *locale,     \
                                   const Arg *args) {                                                       \
        return format(opts, dst, cap, 0, fmt, args, wide, 0, 0, locale); \
    }                                                                                                       \
    CRT int __stdio_common_v##name##_s(uint64_t opts, type *dst, size_t cap, const type *fmt, void *locale, \
                                       const Arg *args) {                                                   \
        return format(opts, dst, cap, cap, fmt, args, wide, 1, 0, locale); \
    }
#ifdef _M_IX86
CRT int sprintf(char *dst, const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int n = format(0, dst, SIZE_MAX, 0, fmt, (const Arg *)ap, 0, 0, 0, NULL);
    va_end(ap);
    return n;
}
#endif
// Legacy Microsoft snprintf semantics allow an exact fit without a terminator.
CRT int _vsnprintf(char *dst, size_t cap, const char *fmt, const Arg *args) {
    return format(1, dst, cap, 0, fmt, args, 0, 0, 0, NULL);
}
CRT int _snprintf(char *dst, size_t cap, const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int n = _vsnprintf(dst, cap, fmt, (const Arg *)ap);
    va_end(ap);
    return n;
}
CRT int _vscprintf(const char *fmt, const Arg *args) {
    return format(0, NULL, 0, 0, fmt, args, 0, 0, 0, NULL);
}
FORMAT(sprintf, char, 0)
FORMAT(swprintf, u16, 1)
// The _p family accepts numbered arguments in addition to ordinary formats.
CRT int __stdio_common_vsprintf_p(uint64_t opts, char *dst, size_t cap, const char *fmt, void *locale, const Arg *args) {
    return format(opts | NUMBERED_ARGUMENTS, dst, cap, 0, fmt, args, 0, 0, 0, locale);
}
CRT int __stdio_common_vswprintf_p(uint64_t opts, u16 *dst, size_t cap, const u16 *fmt, void *locale, const Arg *args) {
    return format(opts | NUMBERED_ARGUMENTS, dst, cap, 0, fmt, args, 1, 0, 0, locale);
}
CRT int __stdio_common_vsnprintf_s(uint64_t opts, char *dst, size_t cap, size_t limit, const char *fmt,
                                   void *locale, const Arg *args) {
    return format(opts, dst, cap, limit, fmt, args, 0, 1, 0, locale);
}
CRT int __stdio_common_vsnwprintf_s(uint64_t opts, u16 *dst, size_t cap, size_t limit, const u16 *fmt, void *locale,
                                    const Arg *args) {
    return format(opts, dst, cap, limit, fmt, args, 1, 1, 0, locale);
}

// Secure CRT integer conversions use a sign only for signed decimal.
// In other bases the bit width is that of the source type.
static int int_string(uint64_t value, int negative, void *out, size_t cap, int radix, int wide) {
    if (!out || !cap)
        return *_errno() = 22;
    Buffer b = {.dest = out, .size = cap, .wide = wide};
    put(&b, 0, 0);
    if (radix < 2 || radix > 36)
        return *_errno() = 22;
    char digits[65];
    u32 n = 0;
    do {
        digits[n++] = "0123456789abcdefghijklmnopqrstuvwxyz"[quotient(&value, radix)];
    } while (value);
    if (negative)
        digits[n++] = '-';
    if (n >= cap)
        return *_errno() = 34;
    for (u32 i = 0; i < n; i++)
        put(&b, i, digits[n - 1 - i]);
    put(&b, n, 0);
    return 0;
}
CRT int _itow_s(int n, u16 *out, size_t cap, int base) {
    int neg = n < 0 && base == 10;
    return int_string(neg ? 0u - (u32)n : (u32)n, neg, out, cap, base, 1);
}
CRT int _ltow_s(int n, u16 *out, size_t cap, int base) { return _itow_s(n, out, cap, base); }
CRT int _ultow_s(u32 n, u16 *out, size_t cap, int base) { return int_string(n, 0, out, cap, base, 1); }
CRT int _i64tow_s(int64_t n, u16 *out, size_t cap, int base) {
    int neg = n < 0 && base == 10;
    return int_string(neg ? 0 - (uint64_t)n : (uint64_t)n, neg, out, cap, base, 1);
}
CRT int _ui64tow_s(uint64_t n, u16 *out, size_t cap, int base) { return int_string(n, 0, out, cap, base, 1); }
CRT int _itoa_s(int n, char *out, size_t cap, int base) {
    int neg = n < 0 && base == 10;
    return int_string(neg ? 0u - (u32)n : (u32)n, neg, out, cap, base, 0);
}
CRT int _ultoa_s(u32 n, char *out, size_t cap, int base) { return int_string(n, 0, out, cap, base, 0); }
CRT int _i64toa_s(int64_t n, char *out, size_t cap, int base) {
    int neg = n < 0 && base == 10;
    return int_string(neg ? 0 - (uint64_t)n : (uint64_t)n, neg, out, cap, base, 0);
}
CRT int _ui64toa_s(uint64_t n, char *out, size_t cap, int base) { return int_string(n, 0, out, cap, base, 0); }

#ifdef _M_IX86
static uintptr_t WxeFindResource(uintptr_t module, uintptr_t kind, uintptr_t name, u32 *len) {
    return wxe_call(0x2a2, module, kind, name, U(len));
}
#else
IMPORT uintptr_t WxeFindResource(uintptr_t, uintptr_t, uintptr_t, u32 *);
IMPORT void SetLastError(u32);
#endif
// FormatMessage works in UTF-16 code units. A va_list starts with a
// pointer to the first argument. An argument array points there directly.
// Both arguments and resource addresses use the caller's full pointer width.
enum {
    ALLOCATE = 0x100,
    IGNORE_INSERTS = 0x200,
    FROM_STRING = 0x400,
    FROM_MODULE = 0x800,
    FROM_SYSTEM = 0x1000,
    ARG_ARRAY = 0x2000,
    MSG_CAP = 65535
};
static const u16 *system_text(u32 id) {
    switch (id) {
    case 0:
        return L"The operation completed successfully.\r\n";
    case 1:
        return L"Incorrect function.\r\n";
    case 2:
        return L"The system cannot find the file specified.\r\n";
    case 3:
        return L"The system cannot find the path specified.\r\n";
    case 5:
        return L"Access is denied.\r\n";
    case 6:
        return L"The handle is invalid.\r\n";
    case 8:
        return L"Not enough memory resources are available to process this command.\r\n";
    case 13:
        return L"The data is invalid.\r\n";
    case 14:
        return L"Not enough storage is available to complete this operation.\r\n";
    case 31:
        return L"A device attached to the system is not functioning.\r\n";
    case 50:
        return L"The request is not supported.\r\n";
    case 87:
        return L"The parameter is incorrect.\r\n";
    case 112:
        return L"There is not enough space on the disk.\r\n";
    case 120:
        return L"This function is not supported on this system.\r\n";
    case 122:
        return L"The data area passed to a system call is too small.\r\n";
    case 126:
        return L"The specified module could not be found.\r\n";
    case 127:
        return L"The specified procedure could not be found.\r\n";
    case 259:
        return L"No more data is available.\r\n";
    case 317:
        return L"The system cannot find the message text.\r\n";
    case 995:
        return L"The I/O operation has been aborted.\r\n";
    case 1223:
        return L"The operation was canceled by the user.\r\n";
    case 1460:
        return L"This operation returned because the timeout period expired.\r\n";
    default:
        return NULL;
    }
}

// Read the conventional RT_MESSAGETABLE #1. Validate every variable-size
// entry inside the resource before following the next offset.
static u32 message_word(uintptr_t address) {
    u32 value;
    __builtin_memcpy(&value, (const void *)address, sizeof value);
    return value;
}
static const u16 *module_text(uintptr_t module, u32 id) {
    u32 size = 0;
    uintptr_t table = WxeFindResource(module, 11, 1, &size);
    if (!table || size < 4 || table > UINTPTR_MAX - size || (table & 3))
        return NULL;
    u32 count = message_word(table);
    if (count > 4096 || count > (size - 4) / 12)
        return NULL;
    for (u32 j = 0; j < count; ++j) {
        uintptr_t block = table + 4 + 12 * j;
        u32 lo = message_word(block), hi = message_word(block + 4), off = message_word(block + 8);
        if (id < lo || id > hi)
            continue;
        if (off < 4 + 12 * count || id - lo > 65535)
            return NULL;
        for (u32 k = 0; k <= id - lo; ++k) {
            if (off > size - 4 || off % 4)
                return NULL;
            u32 record = message_word(table + off), len = record & 65535;
            if (len < 4 || len > size - off)
                return NULL;
            if (k == id - lo) {
                if (record >> 16 != 1)
                    return NULL;
                const u16 *s = (const u16 *)(table + off + 4);
                for (u32 i = 0; i < (len - 4) / 2; ++i)
                    if (!s[i])
                        return s;
                return NULL;
            }
            off += len;
        }
    }
    return NULL;
}

static int message(Buffer *b, const u16 *s, u32 flags, const Arg *args, int ansi) {
    u32 p = 0;
    while (p < MSG_CAP && b->used < MSG_CAP) {
        u16 ch = s[p++];
        if (!ch)
            return 1;
        if ((flags & 255) == 255 && (ch == '\r' || ch == '\n')) {
            if (ch == '\r' && s[p] == '\n')
                ++p;
            if (p < MSG_CAP && s[p])
                put(b, b->used++, ' ');
            continue;
        }
        if (ch != '%' || flags & IGNORE_INSERTS) {
            put(b, b->used++, ch);
            continue;
        }
        if (p >= MSG_CAP || !s[p])
            return 0;
        ch = s[p++];
        if (ch == '0')
            return 1;
        if (ch < '1' || ch > '9') {
            if (ch == 'n')
                put(b, b->used++, '\r');
            put(b, b->used++, ch == 'n' ? '\n' : ch == 'r' ? '\r' : ch == 't' ? '\t' : ch);
            continue;
        }
        if (!args || p >= MSG_CAP)
            return 0;
        u32 slot = ch - '0';
        if (s[p] >= '0' && s[p] <= '9')
            slot = slot * 10 + s[p++] - '0';
        const Arg *values = flags & ARG_ARRAY ? args : (const Arg *)*args;
        if (!values || p >= MSG_CAP)
            return 0;
        // A printf specification between exclamation marks: flags, width,
        // precision, size and one type. Floating point is not part of it.
        u16 spec[32] = {'%', 's', 0};
        if (s[p] == '!') {
            u32 i = 1;
            for (++p; p < MSG_CAP && s[p] && s[p] != '!' && s[p] != '%' && i < 31; ++p)
                spec[i++] = s[p];
            if (p >= MSG_CAP || s[p] != '!' || i == 1)
                return 0;
            ++p;
            spec[i] = 0;
            static const char types[] = "sScCdiuxXop";
            for (u32 k = 1; k < i; ++k) {
                u32 t = 0;
                while (types[t] && types[t] != (char)spec[k])
                    ++t;
                if (!types[t] != (k + 1 < i))
                    return 0;
            }
        }
        if (!render(b, spec, values + slot - 1, ansi ? 0 : 4, 0))
            return 0;
    }
    return 0;
}

extern u16 __stdcall GetUserDefaultUILanguage(void);
static u32 failed(u32 error) {
    SetLastError(error);
    return 0;
}

static u32 format_message(u32 flags, const void *source, u32 id, u32 lang, u16 *dst, u32 cap,
                          const Arg *args, int ansi) {
    if (!dst || (flags & ~0x3fffu) || !(flags & (FROM_MODULE | FROM_SYSTEM | FROM_STRING)) ||
        ((flags & FROM_STRING) && (!source || (flags & (FROM_MODULE | FROM_SYSTEM)))))
        return failed(87);
    if ((flags & 255) && (flags & 255) != 255)
        return failed(50);
    if (!(flags & FROM_STRING) && lang && lang != 0x400 && lang != 0x800 && lang != 0x409 &&
        lang != GetUserDefaultUILanguage())
        return failed(1815);
    const u16 *s = flags & FROM_STRING ? source : NULL;
    if (flags & FROM_MODULE)
        s = module_text((uintptr_t)source, id);
    if (!s && flags & FROM_SYSTEM)
        s = system_text(id);
    if (!s)
        return failed(317);
    Buffer b = {.wide = 1};
    if (!message(&b, s, flags, args, ansi))
        return failed(b.used >= MSG_CAP ? 234 : 87);
    u32 len = b.used;
    if (flags & ALLOCATE) {
        if (cap > MSG_CAP)
            return failed(234);
        if (cap <= len)
            cap = len + 1;
        b.dest = malloc(2 * cap);
        if (!b.dest)
            return failed(8);
    } else {
        if (cap <= len)
            return failed(122);
        b.dest = dst;
    }
    b.size = len + 1;
    b.used = 0;
    if (!message(&b, s, flags, args, ansi) || b.used != len) {
        if (flags & ALLOCATE)
            free(b.dest);
        return failed(87);
    }
    put(&b, len, 0);
    if (flags & ALLOCATE)
        *(void **)dst = b.dest;
    return len;
}

u32 WIN(FormatMessageW, 28)
    FormatMessageW(u32 flags, const void *source, u32 id, u32 lang, u16 *dst, u32 cap, const Arg *args) {
    return format_message(flags, source, id, lang, dst, cap, args, 0);
}

u32 WIN(FormatMessageA, 28)
    FormatMessageA(u32 flags, const void *source, u32 id, u32 lang, char *dst, u32 cap, const Arg *args) {
    if (!dst || ((flags & FROM_STRING) && !source))
        return failed(87);
    if ((flags & ALLOCATE) && cap > MSG_CAP)
        return failed(234);

    // Keep resources and inserts in UTF-16 until we know the exact byte
    // count including the terminator in the process ANSI code page.
    u16 *input = NULL, *text = NULL;
    if (flags & FROM_STRING) {
        u32 n = 0;
        while (n < MSG_CAP && ((const char *)source)[n])
            ++n;
        if (n == MSG_CAP)
            return failed(234);
        input = malloc((n + 1) * sizeof(u16));
        if (!input)
            return failed(8);
        if (!MultiByteToWideChar(0, 0, source, n + 1, input, n + 1)) {
            free(input);
            return failed(1113);
        }
        source = input;
    }
    u32 len = format_message(flags | ALLOCATE, source, id, lang, (u16 *)&text, 0, args, 1);
    free(input);
    if (!text)
        return 0;
    int bytes = WideCharToMultiByte(0, 0, text, len + 1, NULL, 0, NULL, NULL);
    if (bytes <= 0 || bytes > MSG_CAP || (!(flags & ALLOCATE) && cap < (u32)bytes)) {
        free(text);
        return failed(bytes <= 0 ? 1113 : bytes > MSG_CAP ? 234 : 122);
    }
    char *result = dst;
    if (flags & ALLOCATE) {
        result = malloc(cap > (u32)bytes ? cap : (u32)bytes);
        if (!result) {
            free(text);
            return failed(8);
        }
    }
    int written = WideCharToMultiByte(0, 0, text, len + 1, result, bytes, NULL, NULL);
    free(text);
    if (written != bytes) {
        if (flags & ALLOCATE)
            free(result);
        return failed(1113);
    }
    if (flags & ALLOCATE)
        *(char **)dst = result;
    return bytes - 1;
}

// scanf arguments are pointers, plus unsigned capacities following
// character destinations for the secure CRT. Input need not end in a NUL.
static int scan_space(unsigned c) { return c == ' ' || (c >= 9 && c <= 13); }
static int scan_set(const void *fmt, int wide, u32 begin, u32 end, unsigned c) {
    int invert = unit(fmt, wide, begin) == '^';
    begin += invert;
    while (begin < end) {
        unsigned lo = unit(fmt, wide, begin++), hi = lo;
        if (end - begin >= 2 && unit(fmt, wide, begin) == '-') {
            hi = unit(fmt, wide, begin + 1);
            begin += 2;
        }
        if ((lo <= c && c <= hi) || (hi <= c && c <= lo))
            return !invert;
    }
    return invert;
}
static void scan_store(void *ptr, uint64_t value, int bytes) {
    // Includes unaligned destinations in packed Windows structures.
    for (int j = 0; j < bytes; ++j) {
        ((u8 *)ptr)[j] = value;
        value >>= 8;
    }
}
extern uint64_t wxe_scan_number(const void *, u32, int, int, u32 *);

// How far the text was read, and whether more text could change the result.
typedef struct { u32 used; int open; } Reach;
// "1e", "1e+" and "0x" may still become a longer number.
static int number_open(const void *src, int wide, u32 n, u32 available) {
    if (available - n > 2) return 0;
    for (; n < available; ++n) {
        unsigned c = unit(src, wide, n);
        if (c != 'e' && c != 'E' && c != 'x' && c != 'X' && c != '+' && c != '-' && c != '.') return 0;
    }
    return 1;
}
static int scan(uint64_t options, const void *src, size_t count, const void *fmt,
                void *locale, const Arg *args, int wide, Reach *reach) {
    int assignments = 0, matched = 0, open = 0;
    u32 pos = 0, at = 0;
    if (!src || !fmt || locale || (options & ~UINT64_C(7)))
        goto invalid;
    if (count > UINT32_MAX)
        count = UINT32_MAX;
#define FMT unit(fmt, wide, at)
#define INPUT unit(src, wide, pos)
    while (FMT) {
        unsigned c = FMT;
        ++at;
        if (scan_space(c)) {
            while (pos < count && scan_space(INPUT))
                ++pos;
            open |= pos == count;
            continue;
        }
        if (c != '%' || FMT == '%') {
            if (c == '%')
                ++at;
            if (pos == count || !INPUT)
                goto eof;
            if (INPUT != c)
                break;
            ++pos;
            continue;
        }
        int skip = FMT == '*';
        at += skip;
        u32 width = 0;
        int limited = FMT >= '0' && FMT <= '9';
        while (FMT >= '0' && FMT <= '9') {
            unsigned digit = FMT - '0';
            ++at;
            if (width > (INT32_MAX - digit) / 10)
                goto invalid;
            width = width * 10 + digit;
        }
        if (limited && !width)
            goto invalid;
        int long_float = FMT == 'l' || FMT == 'L';
        int bytes = 4, text = -1;
        if (FMT == 'h') {
            ++at;
            text = 0;
            bytes = FMT == 'h' ? 1 : 2;
            at += bytes == 1;
        } else if (FMT == 'L') {
            ++at;
        } else if (FMT == 'l' || FMT == 'w') {
            ++at;
            text = 1;
            if (FMT == 'l') {
                ++at;
                bytes = 8;
            }
        } else if (FMT == 'I') {
            ++at;
            if (FMT == '6' && unit(fmt, wide, at + 1) == '4') {
                bytes = 8;
                at += 2;
            } else if (FMT == '3' && unit(fmt, wide, at + 1) == '2')
                at += 2;
            else
                bytes = sizeof(void *);
        } else if (FMT == 'z' || FMT == 't' || FMT == 'j') {
            bytes = FMT == 'j' ? 8 : sizeof(void *);
            ++at;
        } else if (FMT == 'T') {
            ++at;
            text = wide;
        }
        c = FMT;
        ++at;
        if (!c)
            goto invalid;
        if (text < 0)
            text = (wide && (options & 2)) ^ (c == 'C' || c == 'S');
        if (c == 'C' || c == 'S')
            c += 'a' - 'A';
        u32 set = 0, end = 0;
        if (c == '[') {
            set = at;
            at += FMT == '^';
            at += FMT == ']';
            while (FMT && FMT != ']')
                ++at;
            if (!FMT)
                goto invalid;
            end = at++;
        }
        if (c != 'c' && c != '[' && c != 'n')
            while (pos < count && scan_space(INPUT))
                ++pos;
        if (c != 'n' && (pos == count || !INPUT))
            goto eof;
        u32 available = count - pos;
        if (limited && width < available)
            available = width;
        const int whole = available == count - pos && !(limited && width == available);
        void *dst = NULL;
        if (!skip) {
            if (!args || !*args)
                goto invalid;
            dst = (void *)*args++;
        }
        if (c == 'n') {
            if (dst)
                scan_store(dst, pos, bytes);
            continue;
        }
        const u8 *start = (const u8 *)src + ((size_t)pos << wide);
        u32 n = 0;
        if (c == 's' || c == 'c' || c == '[') {
            if (c == 'c' && !limited)
                width = 1;
            while (n < available && (c != 'c' || n < width)) {
                unsigned ch = unit(start, wide, n);
                if (!ch || (c == 's' && scan_space(ch)) || (set && !scan_set(fmt, wide, set, end, ch)))
                    break;
                ++n;
            }
            open |= whole && n == available && c != 'c';
            if (c == 'c' && n != width)
                goto eof;
            if (!n)
                break;
            if (dst) {
                if (n > INT32_MAX)
                    goto invalid;
                u32 cap = options & 1 ? (u32)*args++ : UINT32_MAX;
                int units = text == wide ? (int)n : convert(text, start, n, NULL, 0);
                if (units <= 0)
                    goto invalid;
                Buffer b = {.dest = dst, .size = cap, .wide = text};
                if ((u32)units > cap || ((u32)units == cap && c != 'c')) {
                    if (c != 'c')
                        put(&b, 0, 0);
                    *_errno() = 34;
                    break;
                }
                if (text == wide)
                    __builtin_memcpy(dst, start, (size_t)n << wide);
                else if (convert(text, start, n, dst, units) != units)
                    goto invalid;
                if (c != 'c')
                    put(&b, units, 0);
            }
        } else if (c == 'f' || c == 'F' || c == 'e' || c == 'E' ||
                   c == 'g' || c == 'G' || c == 'a' || c == 'A') {
            uint64_t bits = wxe_scan_number(start, available, wide, !long_float, &n);
            open |= whole && number_open(start, wide, n, available);
            if (!n)
                break;
            if (dst)
                scan_store(dst, bits, long_float ? 8 : 4);
        } else {
            int base;
            switch (c) {
            case 'i': base = 0; break;
            case 'u': case 'd': base = 10; break;
            case 'o': base = 8; break;
            case 'p': bytes = sizeof(void *); base = 16; break;
            case 'x': case 'X': base = 16; break;
            default: goto invalid;
            }
            uint64_t value = parse_integer(start, &n, base, wide, bytes == 8 ? 64 : 32,
                                           c == 'd' || c == 'i', available);
            open |= whole && number_open(start, wide, n, available);
            if (!n)
                break;
            if (dst)
                scan_store(dst, value, bytes);
        }
        pos += n;
        matched = 1;
        assignments += !skip;
    }
#undef FMT
#undef INPUT
    if (reach) *reach = (Reach){pos, open};
    return assignments;
eof:
    if (reach) *reach = (Reach){pos, 1};
    return matched ? assignments : -1;
invalid:
    if (reach) *reach = (Reach){pos, 0};
    *_errno() = 22;
    return matched ? assignments : -1;
}
CRT int __stdio_common_vsscanf(uint64_t options, const char *src, size_t count,
                               const char *fmt, void *locale, const Arg *args) {
    return scan(options, src, count, fmt, locale, args, 0, NULL);
}
// For streams, crt_stream64.c.
int wxe_scan(uint64_t options, const char *src, size_t count, const char *fmt, void *locale, const Arg *args, Reach *reach) {
    return scan(options, src, count, fmt, locale, args, 0, reach);
}
CRT int __stdio_common_vswscanf(uint64_t options, const u16 *src, size_t count,
                                const u16 *fmt, void *locale, const Arg *args) {
    return scan(options, src, count, fmt, locale, args, 1, NULL);
}
