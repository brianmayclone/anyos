// Formats messages. The one of musl uses X18 for numbers with a fraction,
// and only messages for us are printed that way here.
#include "runtime.h"
#include <math.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>

typedef struct {
    int left, zero, plus, space, form, width, precision;
} Style;

static size_t put(FILE *f, const char *text, size_t size) {
    return size ? fwrite(text, 1, size, f) : 0;
}

static int fill(FILE *f, char c, int count) {
    for (int i = 0; i < count; i++) put(f, &c, 1);
    return count > 0 ? count : 0;
}

// Sign or 0x, zeros, then the digits.
static int field(FILE *f, const Style *s, const char *before, const char *text, int size, int zeros) {
    int start = strlen(before), all = start + zeros + size, n = 0;
    if (s->zero && !s->left && s->width > all) zeros += s->width - all, all = s->width;
    if (!s->left) n += fill(f, ' ', s->width - all);
    put(f, before, start);
    fill(f, '0', zeros);
    put(f, text, size);
    if (s->left) n += fill(f, ' ', s->width - all);
    return n + all;
}

static int digits(char *end, uint64_t value, unsigned base, int large) {
    int n = 0;
    for (; value; value /= base) end[-++n] = (large ? "0123456789ABCDEF" : "0123456789abcdef")[value % base];
    return n;
}

static int number(FILE *f, Style s, uint64_t value, int negative, unsigned base, int large) {
    char room[24], *end = room + sizeof room;
    int size = digits(end, value, base, large);
    int least = s.precision < 0 ? 1 : s.precision;
    if (s.precision >= 0) s.zero = 0;
    const char *before = negative ? "-" : s.plus ? "+" : s.space ? " " : "";
    if (s.form && value && base == 16) before = large ? "0X" : "0x";
    if (s.form && base == 8 && least <= size) least = size + 1;
    return field(f, &s, before, end - size, size, least > size ? least - size : 0);
}

// Up to nine places behind the point. Large and tiny numbers get an exponent.
static int fraction(FILE *f, Style s, double value) {
    char room[64], *end = room + sizeof room;
    const char *before = signbit(value) ? "-" : s.plus ? "+" : s.space ? " " : "";
    value = fabs(value);
    if (!isfinite(value)) {
        s.zero = 0;
        return field(f, &s, before, isnan(value) ? "nan" : "inf", 3, 0);
    }
    int exponent = 0, places = s.precision < 0 ? 6 : s.precision > 9 ? 9 : s.precision, size = 0;
    if (value >= 1e9 || (value && value < 1e-4)) {
        for (; value >= 10; value /= 10) exponent++;
        for (; value < 1; value *= 10) exponent--;
        int n = digits(end, exponent < 0 ? -exponent : exponent, 10, 0);
        end[-n - 1] = exponent < 0 ? '-' : '+';
        end[-n - 2] = 'e';
        size = n + 2;
    }
    uint64_t unit = 1;
    for (int i = 0; i < places; i++) unit *= 10;
    uint64_t all = (uint64_t)(value * unit + 0.5), rest = all % unit;
    for (int i = 0; i < places; i++, rest /= 10) end[-++size] = '0' + rest % 10;
    if (places) end[-++size] = '.';
    int n = digits(end - size, all / unit, 10, 0);
    if (!n) end[-size - 1] = '0', n = 1;
    size += n;
    return field(f, &s, before, end - size, size, 0);
}

int vfprintf(FILE *restrict f, const char *restrict format, va_list original) {
    va_list list;
    va_copy(list, original);
    int all = 0;
    while (*format) {
        size_t plain = strcspn(format, "%");
        all += put(f, format, plain);
        format += plain;
        if (!*format++) break;
        Style s = {.precision = -1};
        for (;; format++) {
            if (*format == '-') s.left = 1;
            else if (*format == '0') s.zero = 1;
            else if (*format == '+') s.plus = 1;
            else if (*format == ' ') s.space = 1;
            else if (*format == '#') s.form = 1;
            else break;
        }
        for (int part = 0; part < 2; part++) {
            int *value = part ? &s.precision : &s.width;
            if (part && *format++ != '.') {
                format--;
                break;
            }
            *value = 0;
            if (*format == '*') *value = va_arg(list, int), format++;
            for (; *format >= '0' && *format <= '9'; format++) *value = *value * 10 + *format - '0';
        }
        if (s.width < 0) s.left = 1, s.width = -s.width;
        int size = 4;
        for (;; format++) {
            if (*format == 'h') size /= 2;
            else if (*format == 'l' || *format == 'z' || *format == 'j' || *format == 't') size = 8;
            else if (*format == 'L') size = 16;
            else break;
        }
        char kind = *format;
        if (!kind) break;
        format++;
        if (kind == 'd' || kind == 'i') {
            int64_t v = size == 8 ? va_arg(list, int64_t) : va_arg(list, int);
            if (size == 2) v = (int16_t)v;
            if (size == 1) v = (int8_t)v;
            all += number(f, s, v < 0 ? -(uint64_t)v : (uint64_t)v, v < 0, 10, 0);
        } else if (kind && strchr("uxXop", kind)) {
            uint64_t v = size == 8 || kind == 'p' ? va_arg(list, uint64_t) : va_arg(list, unsigned);
            if (size == 2) v = (uint16_t)v;
            if (size == 1) v = (uint8_t)v;
            s.plus = s.space = 0;
            if (kind == 'p') s.form = 1;
            all += number(f, s, v, 0, kind == 'u' ? 10 : kind == 'o' ? 8 : 16, kind == 'X');
        } else if (strchr("fFeEgGaA", kind)) {
            all += fraction(f, s, size == 16 ? (double)va_arg(list, long double) : va_arg(list, double));
        } else if (kind == 's') {
            const char *text = va_arg(list, const char *);
            if (!text) text = "(null)";
            s.zero = 0;
            all += field(f, &s, "", text, s.precision < 0 ? strlen(text) : strnlen(text, s.precision), 0);
        } else {
            char c = kind == 'c' ? va_arg(list, int) : kind;
            s.zero = 0;
            all += field(f, &s, "", &c, 1, 0);
        }
    }
    va_end(list);
    return ferror(f) ? -1 : all;
}

int swprintf(wchar_t *restrict out, size_t size, const wchar_t *restrict format, ...) {
    (void)out, (void)size, (void)format;
    return -1; // nobody prints wide text here
}
