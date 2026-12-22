// SPDX-License-Identifier: MIT
// Date and time pictures. Names and default patterns come from the same
// regional tables as GetLocaleInfo.
typedef struct { u16 year, month, weekday, day, hour, minute, second, ms; } DateParts;
__declspec(dllexport) void GetLocalTime(DateParts *);
typedef struct { u16 text[256]; int n, mark; } Picture;

// Days since 1 March 0000 of the proleptic Gregorian calendar.
static int date_days(int y, int m, int d) {
    y -= m <= 2;
    int era = y / 400, yoe = y - era * 400;
    return era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + (153 * (m + (m > 2 ? -3 : 9)) + 2) / 5 + d - 1;
}
static int date_valid(const DateParts *t) {
    static const u8 length[] = {31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31};
    if (t->year < 1601 || t->month < 1 || t->month > 12 || !t->day) return 0;
    int leap = t->month == 2 && !(t->year % 4) && (t->year % 100 || !(t->year % 400));
    return t->day <= length[t->month - 1] + leap;
}
static void picture_text(Picture *p, const u16 *s) {
    while (s && *s && p->n < 255) p->text[p->n++] = *s++;
}
static void picture_number(Picture *p, unsigned value, int width) {
    u16 digits[6];
    int n = 5;
    digits[5] = 0;
    do digits[--n] = (u16)('0' + value % 10); while (value /= 10);
    while (5 - n < width) digits[--n] = '0';
    picture_text(p, digits + n);
}
// A removed field takes the separator in front of it along.
static int format_picture(u32 id, const u16 *s, const DateParts *t, int time, u32 flags, Picture *p) {
    p->n = p->mark = 0;
    // 1 January 0001 is a Monday, 306 days after the epoch above.
    int weekday = time ? 0 : (date_days(t->year, t->month, t->day) - 306) % 7;
    while (*s) {
        u16 c = *s;
        if (c == '\'') {
            for (++s; *s && (*s != '\'' || s[1] == '\''); ++s) {
                if (*s == '\'') ++s;
                picture_text(p, (u16[]){*s, 0});
            }
            if (*s) ++s;
            continue;
        }
        int run = 1, drop = 0;
        while (s[run] == c) ++run;
        const char *fields = time ? "hHmst" : "dMyg";
        int field = 0;
        for (const char *f = fields; *f; ++f) field |= *f == (char)c && c < 128;
        if (!field) {
            picture_text(p, (u16[]){c, 0});
            ++s;
            continue;
        }
        s += run;
        switch (c) {
        case 'd':
            if (run > 2) picture_text(p, calendar_text(id, (run > 3 ? 7 : 14) + weekday));
            else picture_number(p, t->day, run);
            break;
        case 'M':
            if (run > 2) picture_text(p, calendar_text(id, (run > 3 ? 0x15 : 0x22) + t->month - 1));
            else picture_number(p, t->month, run);
            break;
        case 'y': picture_number(p, run > 2 ? t->year : t->year % 100, run > 2 ? 4 : run); break;
        case 'g': picture_text(p, L"A.D."); break;
        case 'h': case 'H': {
            int twelve = c == 'h' && !(flags & 8);
            picture_number(p, twelve ? (t->hour % 12 ? t->hour % 12 : 12) : t->hour, run > 1 ? 2 : 1);
            break;
        }
        case 'm':
            if (flags & 1) drop = 1;
            else picture_number(p, t->minute, run > 1 ? 2 : 1);
            break;
        case 's':
            if (flags & 3) drop = 1;
            else picture_number(p, t->second, run > 1 ? 2 : 1);
            break;
        case 't': {
            u16 marker[16];
            if ((flags & 4) || !locale_info(id, t->hour < 12 ? 0x28 : 0x29, marker, 16) || !*marker) drop = 1;
            else {
                if (run == 1) marker[1] = 0;
                picture_text(p, marker);
            }
        }
        }
        if (drop) p->n = p->mark;
        p->mark = p->n;
    }
    p->text[p->n] = 0;
    return p->n;
}
static u32 format_locale(u32 id) {
    return !id || id == 0x400 ? user_language(0) : id == 0x800 ? 0x409 : id;
}
static int date_text(u32 id, u32 flags, const DateParts *t, const u16 *format, u16 *out, int cap) {
    DateParts now;
    Picture p;
    id = format_locale(id);
    u32 kinds = flags & 0x8b;
    if (cap < 0 || (cap && !out) || (format && kinds) || (kinds & (kinds - 1))) {
        SetLastError(kinds ? 1004 : 87);
        return 0;
    }
    if (!t) GetLocalTime(&now), t = &now;
    if (!date_valid(t)) return SetLastError(87), 0;
    if (!format) format = calendar_text(id, kinds == 2 ? 6 : kinds == 8 ? 0x2f : kinds == 0x80 ? 0x38 : 5);
    if (!format) return SetLastError(87), 0;
    return locale_copy(p.text, format_picture(id, format, t, 0, flags, &p), out, cap);
}
static int time_text(u32 id, u32 flags, const DateParts *t, const u16 *format, u16 *out, int cap) {
    DateParts now;
    Picture p;
    u16 standard[32];
    id = format_locale(id);
    if (cap < 0 || (cap && !out)) return SetLastError(87), 0;
    if (!t) GetLocalTime(&now), t = &now;
    if (t->hour > 23 || t->minute > 59 || t->second > 59) return SetLastError(87), 0;
    if (!format && !locale_info(id, 0x1003, standard, 32)) return SetLastError(87), 0;
    return locale_copy(p.text, format_picture(id, format ? format : standard, t, 1, flags, &p), out, cap);
}
int WIN(GetDateFormatW, 24)
GetDateFormatW(u32 id, u32 flags, const DateParts *t, const u16 *format, u16 *out, int cap) {
    return date_text(id, flags, t, format, out, cap);
}
int WIN(GetTimeFormatW, 24)
GetTimeFormatW(u32 id, u32 flags, const DateParts *t, const u16 *format, u16 *out, int cap) {
    return time_text(id, flags, t, format, out, cap);
}
int WIN(GetDateFormatEx, 28) GetDateFormatEx(const u16 *name, u32 flags, const DateParts *t, const u16 *format,
                                             u16 *out, int cap, const u16 *calendar) {
    if (calendar) return SetLastError(87), 0;
    u32 id = LocaleNameToLCID(name, 0);
    return id ? date_text(id, flags, t, format, out, cap) : 0;
}
int WIN(GetTimeFormatEx, 24)
GetTimeFormatEx(const u16 *name, u32 flags, const DateParts *t, const u16 *format, u16 *out, int cap) {
    u32 id = LocaleNameToLCID(name, 0);
    return id ? time_text(id, flags, t, format, out, cap) : 0;
}
