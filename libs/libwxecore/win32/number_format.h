// SPDX-License-Identifier: MIT
// Numbers with the separators, digits and signs of a locale.
typedef struct {
    u32 digits, leading_zero, grouping;
    const u16 *decimal, *thousand;
    u32 negative;
} NumberFormat;

static u32 locale_number(u32 id, u32 type) {
    u16 text[16];
    u32 value = 0;
    if (!locale_info(id, type, text, 16)) return 0;
    for (const u16 *p = text; *p >= '0' && *p <= '9'; ++p) value = value * 10 + *p - '0';
    return value;
}
// "3;2;0" is written 32, and "3" without repetition 30.
static u32 locale_grouping(u32 id) {
    u16 text[16];
    u32 value = 0;
    if (!locale_info(id, 0x10, text, 16)) return 0;
    const u16 *p = text;
    for (; *p; ++p) {
        if (*p == '0') return value;
        if (*p > '0' && *p <= '9') value = value * 10 + *p - '0';
    }
    return value * 10;
}

typedef struct { u16 *out; int used, room; } NumberText;
static void number_put(NumberText *t, const u16 *text) {
    for (; *text; ++text, ++t->used)
        if (t->used < t->room) t->out[t->used] = *text;
}
static void number_char(NumberText *t, u16 c) { number_put(t, (u16[]){c, 0}); }

// A separator goes before the digit with LEFT digits to its right, itself included.
static int group_starts(u32 grouping, u32 left) {
    u32 sizes[10], n = 0, at = 0;
    int repeat = grouping % 10 != 0;
    for (; grouping && n < 10; grouping /= 10) sizes[n++] = grouping % 10;
    if (!repeat && n) sizes[0] = 0;
    // The digits were read from the right, the groups count from there too.
    for (u32 i = n; i-- > 0;) {
        if (!sizes[i]) return 0;
        at += sizes[i];
        if (at == left) return 1;
        if (at > left) return 0;
    }
    if (!n) return 0;
    while (at < left) at += sizes[0];
    return at == left;
}

static int number_text(u32 id, u32 flags, const u16 *value, const NumberFormat *format, u16 *out, int room) {
    enum { DIGITS = 256 };
    u16 digit[DIGITS + 1], decimal[8], thousand[8];
    NumberFormat own;
    if (!value || room < 0 || (room && !out) || (format && flags)) return SetLastError(87), 0;
    if (!format) {
        if (!locale_info(id, 0x0e, decimal, 8) || !locale_info(id, 0x0f, thousand, 8)) return 0;
        own = (NumberFormat){locale_number(id, 0x11), locale_number(id, 0x12), locale_grouping(id),
                             decimal, thousand, locale_number(id, 0x1010)};
        format = &own;
    }
    if (format->digits > 9 || format->leading_zero > 1 || format->negative > 4 || !format->decimal ||
        !format->thousand) return SetLastError(87), 0;
    int minus = *value == '-', whole = 0, n = 0, point = 0;
    if (minus) ++value;
    while (*value == '0') ++value;
    digit[n++] = '0'; // takes the carry
    for (; *value; ++value) {
        if (*value == '.' && !point) {
            point = 1;
            whole = n;
        } else if (*value >= '0' && *value <= '9') {
            if (n >= DIGITS - 10) return SetLastError(87), 0;
            digit[n++] = *value;
        } else {
            return SetLastError(87), 0;
        }
    }
    if (!point) whole = n;
    int end = whole + (int)format->digits;
    if (n > end) {
        if (digit[end] >= '5') {
            int i = end - 1;
            for (; digit[i] == '9'; --i) digit[i] = '0';
            ++digit[i];
        }
    } else {
        while (n < end) digit[n++] = '0';
    }
    int first = digit[0] == '0', zero = 1;
    for (int i = 0; i < end; ++i) zero &= digit[i] == '0';
    if (zero) minus = 0;

    NumberText t = {out, 0, room};
    if (minus) number_put(&t, format->negative == 0 ? L"(" : format->negative == 1 ? L"-" :
                              format->negative == 2 ? L"- " : L"");
    if (first == whole && (format->leading_zero || !format->digits)) number_char(&t, '0');
    for (int i = first; i < whole; ++i) {
        if (i > first && group_starts(format->grouping, (u32)(whole - i))) number_put(&t, format->thousand);
        number_char(&t, digit[i]);
    }
    if (format->digits) number_put(&t, format->decimal);
    for (int i = whole; i < end; ++i) number_char(&t, digit[i]);
    if (minus) number_put(&t, format->negative == 0 ? L")" : format->negative == 3 ? L"-" :
                              format->negative == 4 ? L" -" : L"");
    if (t.used < room) out[t.used] = 0;
    else if (room) return SetLastError(122), 0;
    return t.used + 1;
}

int WIN(GetNumberFormatW, 24)
GetNumberFormatW(u32 id, u32 flags, const u16 *value, const NumberFormat *format, u16 *out, int room) {
    return number_text(id, flags, value, format, out, room);
}
int WIN(GetNumberFormatEx, 24)
GetNumberFormatEx(const u16 *name, u32 flags, const u16 *value, const NumberFormat *format, u16 *out, int room) {
    u32 id = LocaleNameToLCID(name, 0x08000000);
    return id ? number_text(id, flags, value, format, out, room) : 0;
}
