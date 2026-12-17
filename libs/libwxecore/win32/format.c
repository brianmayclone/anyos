// SPDX-License-Identifier: MIT
// UCRT buffer formatting for the i386 ABI. Each vararg is a DWORD or a
// pair of consecutive DWORDs, including unaligned 64-bit integers.
#include "runtime.h"
extern int *_errno(void);
extern void *malloc(size_t);
extern void free(void *);
int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);

typedef struct {
    void *dest;
    u32 size, used;
    int wide;
} Buffer;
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
    u32 hi = (u32)(*n >> 32), q, r;
    __asm__ volatile("divl %4" : "=a"(q), "=d"(r) : "a"((u32)*n), "d"(hi % radix), "rm"(radix) : "cc");
    *n = ((uint64_t)(hi / radix) << 32) | q;
    return r;
}
static int number(const void *fmt, int wide, u32 *at, const u32 **args) {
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

static int render(Buffer *b, const void *fmt, const u32 *args, u32 options) {
    u32 pos = 0;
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
        int width = number(fmt, wide, &pos, &args), precision = -1;
        if (width == INT32_MIN)
            return 0;
        if (width < 0) {
            left = 1;
            width = -width;
        }
        if (CUR == '.') {
            pos++;
            precision = number(fmt, wide, &pos, &args);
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
        } else if (CUR == 'j') {
            pos++;
            bytes = 8;
        } else if (CUR == 'z' || CUR == 't')
            pos++;
        ch = CUR;
        pos++;
        if (ch == 's' || ch == 'S' || ch == 'c' || ch == 'C') {
            int one = ch == 'c' || ch == 'C';
            if (text < 0)
                text = (wide && (options & 4)) ^ (ch == 'S' || ch == 'C');
            const void *value = one ? (const void *)args : PTR(*args);
            args++;
            if (!string(b, value, text, one, precision, width, left))
                return 0;
            continue;
        }
        int sign = ch == 'i' || ch == 'd';
        if (!sign && ch != 'u' && ch != 'o' && ch != 'x' && ch != 'X' && ch != 'p')
            return 0;
        uint64_t n = *args++;
        if (bytes == 8)
            n |= (uint64_t)*args++ << 32;
        else if (bytes == 1)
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
            precision = 8;
        if (sign && (negative || plus || space))
            prefix[count++] = negative ? '-' : plus ? '+' : ' ';
        if (alt && radix == 16 && n) {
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
        int padding = width - count - len - zeros;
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

static int format(uint64_t options, void *dst, u32 cap, u32 limit, const void *fmt, const u32 *args, int wide,
                  int secure) {
    Buffer b = {dst, cap, 0, wide};
    if (!fmt || (!dst && cap) || (secure && !cap) || (wide && cap > INT32_MAX)) {
        *_errno() = 22;
        return -1;
    }
    if (secure && limit < cap)
        b.size = limit + 1;
    if (!render(&b, fmt, args, (u32)options)) {
        put(&b, 0, 0);
        *_errno() = 22;
        return -1;
    }
    if (b.used < b.size) {
        put(&b, b.used, 0);
        return b.used;
    }
    if (secure) {
        if (limit == UINT32_MAX || limit < cap)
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

#define FORMAT(name, type, wide)                                                                             \
    CRT int __stdio_common_v##name(uint64_t opts, type *dst, u32 cap, const type *fmt, void *locale,         \
                                   const u32 *args) {                                                        \
        (void)locale;                                                                                        \
        return format(opts, dst, cap, 0, fmt, args, wide, 0);                                                \
    }                                                                                                        \
    CRT int __stdio_common_v##name##_s(uint64_t opts, type *dst, u32 cap, const type *fmt, void *locale,     \
                                       const u32 *args) {                                                    \
        (void)locale;                                                                                        \
        return format(opts, dst, cap, cap, fmt, args, wide, 1);                                              \
    }
FORMAT(sprintf, char, 0)
FORMAT(swprintf, u16, 1)
CRT int __stdio_common_vsnprintf_s(uint64_t opts, char *dst, u32 cap, u32 limit, const char *fmt,
                                   void *locale, const u32 *args) {
    (void)locale;
    return format(opts, dst, cap, limit, fmt, args, 0, 1);
}
CRT int __stdio_common_vsnwprintf_s(uint64_t opts, u16 *dst, u32 cap, u32 limit, const u16 *fmt, void *locale,
                                    const u32 *args) {
    (void)locale;
    return format(opts, dst, cap, limit, fmt, args, 1, 1);
}

// Secure CRT integer conversions use a sign only for signed decimal.
// In other bases the bit width is that of the source type.
static int int_string(uint64_t value, int negative, void *out, u32 cap, int radix, int wide) {
    if (!out || !cap)
        return *_errno() = 22;
    Buffer b = {out, cap, 0, wide};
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
CRT int _itow_s(int n, u16 *out, u32 cap, int base) {
    int neg = n < 0 && base == 10;
    return int_string(neg ? 0u - (u32)n : (u32)n, neg, out, cap, base, 1);
}
CRT int _ltow_s(int n, u16 *out, u32 cap, int base) { return _itow_s(n, out, cap, base); }
CRT int _ultow_s(u32 n, u16 *out, u32 cap, int base) { return int_string(n, 0, out, cap, base, 1); }
CRT int _i64tow_s(int64_t n, u16 *out, u32 cap, int base) {
    int neg = n < 0 && base == 10;
    return int_string(neg ? 0 - (uint64_t)n : (uint64_t)n, neg, out, cap, base, 1);
}
CRT int _ui64tow_s(uint64_t n, u16 *out, u32 cap, int base) { return int_string(n, 0, out, cap, base, 1); }
CRT int _itoa_s(int n, char *out, u32 cap, int base) {
    int neg = n < 0 && base == 10;
    return int_string(neg ? 0u - (u32)n : (u32)n, neg, out, cap, base, 0);
}
CRT int _ultoa_s(u32 n, char *out, u32 cap, int base) { return int_string(n, 0, out, cap, base, 0); }
CRT int _ui64toa_s(uint64_t n, char *out, u32 cap, int base) { return int_string(n, 0, out, cap, base, 0); }
