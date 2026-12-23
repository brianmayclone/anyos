// SPDX-License-Identifier: MIT
// OLEAUT32 conversions which need regional formats, floating-point text or
// the running object table. oleaut32.dll forwards its ordinals here.
#include "automation.h"
#define OLE __declspec(dllexport)

typedef struct { u16 year, month, weekday, day, hour, minute, second, ms; } SystemTime;
typedef struct { SystemTime st; u16 day_of_year; } Udate;
typedef struct { u32 a; u16 b, c; uint8_t d[8]; } Guid;
enum {
    VT_R4 = 4, VT_R8 = 5, VT_CY = 6, VT_DATE = 7, VT_ERROR = 10, VT_DECIMAL = 14, VT_I8 = 20, VT_UI8 = 21,
    BAD_ARG = 0x80070057u, NO_MEMORY = 0x8007000eu, MISMATCH = 0x80020005u, OVERFLOWED = 0x8002000au,
    NO_LIBRARY = 0x80029c4au, NOT_IMPLEMENTED = 0x80004001u, UNAVAILABLE = 0x800401e3u
};
extern void *malloc(size_t);
extern void free(void *);
double strtod(const char *, char **);
int __stdio_common_vsprintf(uint64_t, char *, size_t, const char *, void *, __builtin_va_list);
int GetLocaleInfoW(u32, u32, u16 *, int);
int GetDateFormatW(u32, u32, const SystemTime *, const u16 *, u16 *, int);
int GetTimeFormatW(u32, u32, const SystemTime *, const u16 *, u16 *, int);
int CompareStringW(u32, u32, const u16 *, int, const u16 *, int);
u32 GetRunningObjectTable(u32, void **);
u32 CreateClassMoniker(const Guid *, void **);
__declspec(dllimport) u32 WxeVariantChange(Variant *, const Variant *, u16, u16);

static int print(char *out, size_t n, const char *format, ...) {
    __builtin_va_list args;
    __builtin_va_start(args, format);
    int r = __stdio_common_vsprintf(2, out, n, format, NULL, args); // C99 return value
    __builtin_va_end(args);
    return r;
}
static u16 locale_char(u32 lcid, u32 field, u16 fallback) {
    u16 text[8];
    return GetLocaleInfoW(lcid ? lcid : 0x400, field, text, 8) > 1 ? text[0] : fallback;
}

// ---- Dates. Day zero is 30 December 1899. The fraction is always the time
// of day, so times before day zero grow away from it.
static int64_t civil_days(int64_t y, int m, int d) {
    y -= m <= 2;
    int64_t era = (y >= 0 ? y : y - 399) / 400, yoe = y - era * 400;
    return era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + (153 * (m + (m > 2 ? -3 : 9)) + 2) / 5 + d - 1 - 693899;
}
static void civil_date(int64_t days, SystemTime *t) {
    int64_t z = days + 693899, era = (z >= 0 ? z : z - 146096) / 146097;
    unsigned doe = (unsigned)(z - era * 146097);
    unsigned yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    unsigned doy = doe - (365 * yoe + yoe / 4 - yoe / 100), mp = (5 * doy + 2) / 153;
    t->day = (u16)(doy - (153 * mp + 2) / 5 + 1);
    t->month = (u16)(mp < 10 ? mp + 3 : mp - 9);
    t->year = (u16)(yoe + era * 400 + (t->month <= 2));
    t->weekday = (u16)(((days % 7) + 13) % 7); // day zero is a Saturday
}
static int split_date(double date, Udate *out) {
    if (!(date > -657435.0 && date < 2958466.0)) return 0;
    int64_t days = (int64_t)date;
    double part = date - (double)days;
    if (part < 0) part = -part;
    int64_t seconds = (int64_t)(part * 86400.0 + 0.5);
    if (seconds == 86400) { // rounding reaches midnight
        seconds = 0;
        ++days;
        if (days > 2958465) return 0;
    }
    *out = (Udate){0};
    civil_date(days, &out->st);
    out->st.hour = (u16)(seconds / 3600);
    out->st.minute = (u16)(seconds / 60 % 60);
    out->st.second = (u16)(seconds % 60);
    out->day_of_year = (u16)(days - civil_days(out->st.year, 1, 1) + 1);
    return 1;
}
static int join_date(const SystemTime *t, double *out) {
    int year = t->year;
    if (year < 30) year += 2000; // two-digit years
    else if (year < 100) year += 1900;
    if (year > 9999 || t->month > 12 || t->day > 31 || t->hour > 23 || t->minute > 59 || t->second > 59) return 0;
    // Month and day zero, and days past the end of a month, roll over.
    int month = t->month;
    if (!month) month = 12, --year;
    int64_t days = civil_days(year, month, 1) + t->day - 1;
    double part = (t->hour * 3600 + t->minute * 60 + t->second) / 86400.0;
    *out = days < 0 ? (double)days - part : (double)days + part;
    return 1;
}
OLE int VariantTimeToSystemTime(double date, SystemTime *out) {
    Udate value;
    if (!out || !split_date(date, &value)) return 0;
    *out = value.st;
    return 1;
}
OLE int SystemTimeToVariantTime(const SystemTime *t, double *out) { return t && out && join_date(t, out); }
OLE u32 VarUdateFromDate(double date, u32 flags, Udate *out) {
    (void)flags;
    return out && split_date(date, out) ? 0 : BAD_ARG;
}
OLE u32 VarDateFromUdateEx(const Udate *in, u32 lcid, u32 flags, double *out) {
    (void)lcid;
    if (!in || !out) return BAD_ARG;
    SystemTime t = in->st;
    if (flags & 4) { // VAR_VALIDDATE takes the day of the year
        if (!in->day_of_year || in->day_of_year > 366) return BAD_ARG;
        civil_date(civil_days(t.year, 1, 1) + in->day_of_year - 1, &t);
    }
    if (!join_date(&t, out)) return BAD_ARG;
    if (flags & 1) *out -= (double)(int64_t)*out;
    if (flags & 2) *out = (double)(int64_t)*out;
    return 0;
}
OLE u32 VarDateFromUdate(const Udate *in, u32 flags, double *out) { return VarDateFromUdateEx(in, 0, flags, out); }
OLE u32 GetAltMonthNames(u32 lcid, u16 ***out) {
    (void)lcid;
    if (!out) return BAD_ARG;
    *out = NULL; // Only Hijri, Polish and Russian have alternate names.
    return 0;
}
OLE u32 VarBstrFromDate(double date, u32 lcid, u32 flags, u16 **out) {
    Udate value;
    u16 text[160];
    int n = 0;
    if (!out) return BAD_ARG;
    *out = NULL;
    if (!split_date(date, &value)) return MISMATCH;
    int days = (int64_t)date != 0, time = value.st.hour || value.st.minute || value.st.second;
    int show_date = !(flags & 1) && (days || !time || (flags & 2)), show_time = !(flags & 2) && (time || (flags & 1));
    if (!lcid) lcid = 0x400;
    if (show_date) n = GetDateFormatW(lcid, 1, &value.st, NULL, text, 80);
    if (show_date && !n) return BAD_ARG;
    if (show_date && show_time) text[n - 1] = ' ';
    if (show_time && !GetTimeFormatW(lcid, 0, &value.st, NULL, text + n, 80)) return BAD_ARG;
    return (*out = SysAllocString(text)) ? 0 : NO_MEMORY;
}

static int is_space(u16 c) { return c == 32 || c == 0xa0 || c == 0x202f || (c >= 9 && c <= 13); }
static u16 upper(u16 c) { return (c >= 'a' && c <= 'z') || (c >= 0xe0 && c <= 0xfe && c != 0xf7) ? c - 32 : c; }
static int starts(const u16 *s, const u16 *word) {
    int n = 0;
    while (word[n]) {
        if (upper(s[n]) != upper(word[n])) return 0;
        ++n;
    }
    return n;
}
static int month_name(const u16 **s, u32 lcid) {
    const u32 tables[] = {lcid ? lcid : 0x400, 0x409};
    for (int k = 0; k < 2; ++k)
        for (int kind = 0x38; kind <= 0x44; kind += 12)
            for (int i = 0; i < 12; ++i) {
                u16 name[40];
                int n = GetLocaleInfoW(tables[k], (u32)(kind + i), name, 40) > 1 ? starts(*s, name) : 0;
                if (!n) continue;
                *s += n;
                if (**s == '.') ++*s;
                return i + 1;
            }
    return 0;
}
OLE u32 VarDateFromStr(const u16 *s, u32 lcid, u32 flags, double *out) {
    if (!out || !s) return out ? MISMATCH : BAD_ARG;
    int part[3] = {0}, digits[3] = {0}, n = 0, named = -1, time[3] = {0}, times = 0, half = 0;
    if (!lcid) lcid = 0x400;
    while (*s) {
        if (is_space(*s) || *s == ',') { ++s; continue; }
        if (*s >= '0' && *s <= '9') {
            int v = 0, w = 0;
            while (*s >= '0' && *s <= '9') {
                if (++w > 4) return MISMATCH;
                v = v * 10 + *s++ - '0';
            }
            if (*s == ':' || (times && times < 3 && s[-w - 1] == ':')) {
                if (times == 3) return MISMATCH;
                time[times++] = v;
                if (*s == ':') ++s;
                else if (times == 1) return MISMATCH;
                // Fractions of a second are not representable in the text form.
                if (times == 3 && *s == '.') for (++s; *s >= '0' && *s <= '9';) ++s;
                continue;
            }
            if (n == 3) return MISMATCH;
            digits[n] = w;
            part[n++] = v;
            if (*s == '.' || *s == '/' || *s == '-') ++s;
            else if ((*s == 'T' || *s == 't') && n == 3 && s[1] >= '0' && s[1] <= '9') ++s; // ISO 8601
            continue;
        }
        if ((upper(*s) == 'A' || upper(*s) == 'P') && upper(s[1]) == 'M' && times && !half) {
            half = upper(*s) == 'P' ? 2 : 1;
            s += 2;
            continue;
        }
        int month = named < 0 && n < 3 ? month_name(&s, lcid) : 0;
        if (!month) return MISMATCH;
        named = n;
        part[n++] = month;
        if (*s == '-' || *s == '/') ++s;
    }
    if (!n && !times) return MISMATCH;
    if (half) {
        if (time[0] < 1 || time[0] > 12) return MISMATCH;
        time[0] = time[0] % 12 + (half == 2 ? 12 : 0);
    }
    SystemTime t = {.year = 1899, .month = 12, .day = 30, .hour = (u16)time[0], .minute = (u16)time[1], .second = (u16)time[2]};
    if (n) {
        if (n == 1) return MISMATCH;
        u16 order[4] = {0};
        GetLocaleInfoW(lcid, 0x21, order, 4); // 0 month first, 1 day first, 2 year first
        int day, month, year = -1;
        if (named >= 0) {
            month = part[named];
            int first = named == 0 ? 1 : 0, second = 3 - named - first;
            int year_first = digits[first] > 2;
            day = part[year_first ? second : first];
            if (n == 3) year = part[year_first ? first : second];
            else if (year_first) year = part[first], day = 1;
        } else if (digits[0] > 2 || (order[0] == '2' && n == 3)) {
            if (n != 3) return MISMATCH;
            year = part[0], month = part[1], day = part[2];
        } else {
            int first = order[0] == '1' ? 1 : 0;
            day = part[!first], month = part[first];
            if (month > 12 && day <= 12) { int x = month; month = day; day = x; }
            if (n == 3) year = part[2];
        }
        if (year < 0) { // the current year
            __declspec(dllexport) void GetLocalTime(SystemTime *);
            SystemTime now;
            GetLocalTime(&now);
            year = now.year;
        }
        if (month < 1 || month > 12 || day < 1 || day > 31) return MISMATCH;
        t.year = (u16)year, t.month = (u16)month, t.day = (u16)day;
        SystemTime real = t;
        double check;
        if (!join_date(&t, &check)) return MISMATCH;
        civil_date(civil_days(year < 30 ? year + 2000 : year < 100 ? year + 1900 : year, month, day), &real);
        if (real.day != day) return MISMATCH; // 30 February
    }
    if (!join_date(&t, out)) return MISMATCH;
    if (flags & 1) *out -= (double)(int64_t)*out;
    if (flags & 2) *out = (double)(int64_t)*out;
    return 0;
}

// ---- Numbers
static u32 number_text(double value, int precision, u32 lcid, u32 flags, u16 **out) {
    char raw[40], ascii[48];
    u16 text[48];
    if (!out) return BAD_ARG;
    *out = NULL;
    if (value != value || value - value != 0) return OVERFLOWED;
    if (value == 0) value = 0; // no negative zero
    print(raw, sizeof raw, "%.*e", precision - 1, value);
    char *e = raw;
    while (*e != 'e') ++e;
    int exponent = 0, n = 0, digits = 0;
    for (char *p = e + 2; *p; ++p) exponent = exponent * 10 + *p - '0';
    if (e[1] == '-') exponent = -exponent;
    char significant[20];
    for (char *p = raw; p < e; ++p) if (*p >= '0' && *p <= '9') significant[digits++] = *p;
    while (digits > 1 && significant[digits - 1] == '0') --digits;
    if (value < 0) ascii[n++] = '-';
    if (exponent < -4 || exponent >= precision) {
        ascii[n++] = significant[0];
        if (digits > 1) ascii[n++] = '.';
        for (int i = 1; i < digits; ++i) ascii[n++] = significant[i];
        n += print(ascii + n, sizeof ascii - (size_t)n, "E%c%02d", exponent < 0 ? '-' : '+', exponent < 0 ? -exponent : exponent);
    } else {
        if (exponent < 0) {
            ascii[n++] = '0';
            ascii[n++] = '.';
            for (int i = -1; i > exponent; --i) ascii[n++] = '0';
        }
        for (int i = 0; i < digits || i <= exponent; ++i) {
            if (i && i == exponent + 1) ascii[n++] = '.';
            ascii[n++] = i < digits ? significant[i] : '0';
        }
    }
    // LOCALE_NOUSEROVERRIDE keeps the locale, only the invariant form ignores it.
    u16 point = flags & 0x8 ? '.' : locale_char(lcid, 0x0e, '.');
    for (int i = 0; i < n; ++i) text[i] = ascii[i] == '.' ? point : (u16)ascii[i];
    return (*out = SysAllocStringLen(text, (u32)n)) ? 0 : NO_MEMORY;
}
OLE u32 VarBstrFromR8(double v, u32 lcid, u32 flags, u16 **out) { return number_text(v, 15, lcid, flags, out); }
OLE u32 VarBstrFromR4(float v, u32 lcid, u32 flags, u16 **out) { return number_text(v, 7, lcid, flags, out); }
static u32 integer_text(uint64_t magnitude, int negative, u16 **out) {
    u16 text[24];
    int n = 24;
    if (!out) return BAD_ARG;
    do text[--n] = (u16)('0' + magnitude % 10); while (magnitude /= 10);
    if (negative) text[--n] = '-';
    return (*out = SysAllocStringLen(text + n, (u32)(24 - n))) ? 0 : NO_MEMORY;
}
OLE u32 VarBstrFromI4(int32_t v, u32 lcid, u32 flags, u16 **out) {
    (void)lcid, (void)flags;
    return integer_text(v < 0 ? 0 - (uint64_t)(int64_t)v : (uint64_t)v, v < 0, out);
}
OLE u32 VarBstrFromBool(int16_t v, u32 lcid, u32 flags, u16 **out) {
    (void)lcid;
    if (!out) return BAD_ARG;
    (void)flags;
    return (*out = SysAllocString(v ? L"True" : L"False")) ? 0 : NO_MEMORY;
}
OLE u32 VarR8FromI4(int32_t v, double *out) { return out ? (*out = v, 0) : BAD_ARG; }
OLE u32 VarR8FromBool(int16_t v, double *out) { return out ? (*out = v ? -1 : 0, 0) : BAD_ARG; }
OLE u32 VarR4FromR8(double v, float *out) {
    if (!out) return BAD_ARG;
    if (v > 3.4028235677973366e38 || v < -3.4028235677973366e38) return OVERFLOWED;
    *out = (float)v;
    return 0;
}
OLE u32 VarR8FromStr(const u16 *s, u32 lcid, u32 flags, double *out) {
    char text[340];
    int n = 0, digits = 0, point = 0, exponent = 0, negative = 0;
    if (!out) return BAD_ARG;
    if (!s) return MISMATCH;
    u16 decimal = flags & 0x8 ? '.' : locale_char(lcid, 0x0e, '.');
    u16 group = flags & 0x8 ? ',' : locale_char(lcid, 0x0f, ',');
    while (is_space(*s)) ++s;
    if (*s == '+' || *s == '-') negative = *s++ == '-';
    while (is_space(*s)) ++s;
    for (; *s && n < 330; ++s) {
        if (*s >= '0' && *s <= '9') ++digits, text[n++] = (char)*s;
        else if (*s == decimal && !point && !exponent) point = 1, text[n++] = '.';
        else if (*s == group && digits && !point && !exponent && s[1] >= '0' && s[1] <= '9') continue;
        else if ((*s | 32) == 'e' && digits && !exponent) {
            exponent = 1;
            text[n++] = 'e';
            if (s[1] == '+' || s[1] == '-') text[n++] = (char)*++s;
            if (s[1] < '0' || s[1] > '9') return MISMATCH;
        } else break;
    }
    while (is_space(*s)) ++s;
    if (*s == '-' && !negative) negative = 1, ++s; // trailing sign
    while (is_space(*s)) ++s;
    if (*s || !digits) return MISMATCH;
    text[n] = 0;
    double v = strtod(text, NULL);
    if (v - v != 0) return OVERFLOWED;
    *out = negative ? -v : v;
    return 0;
}
OLE u32 VarBoolFromStr(const u16 *s, u32 lcid, u32 flags, int16_t *out) {
    double v;
    if (!out) return BAD_ARG;
    if (!s) return MISMATCH;
    int yes = starts(s, L"true"), no = starts(s, L"false");
    if ((yes && !s[yes]) || (no && !s[no]) || (s[0] == '#' && upper(s[1]) == 'T') || (s[0] == '#' && upper(s[1]) == 'F')) {
        *out = yes || (s[0] == '#' && upper(s[1]) == 'T') ? -1 : 0;
        return 0;
    }
    u32 hr = VarR8FromStr(s, lcid, flags, &v);
    if (!hr) *out = v != 0 ? -1 : 0;
    return hr;
}

// ---- VARIANT coercion. The shared code handles strings and integers up to
// 32 bits. This layer adds real, 64-bit, currency, date and decimal values.
typedef struct { u16 reserved; uint8_t scale, sign; u32 high; uint64_t low; } Decimal;
_Static_assert(sizeof(Decimal) == 16, "DECIMAL");
static double half_even(double v) {
    if (v >= 4503599627370496.0 || v <= -4503599627370496.0) return v;
    double whole = (double)(int64_t)v, rest = v - whole;
    if (rest < 0) rest = -rest;
    if (rest > .5 || (rest == .5 && ((int64_t)whole & 1))) whole += v < 0 ? -1 : 1;
    return whole;
}
static int wide_type(u16 t) {
    return t == VT_R4 || t == VT_R8 || t == VT_CY || t == VT_DATE || t == VT_DECIMAL || t == VT_I8 || t == VT_UI8;
}
typedef struct { int exact, negative; uint64_t magnitude; double real; } Number;
static u32 read_variant(const Variant *v, u32 lcid, u16 target, Number *n) {
    int64_t i;
    *n = (Number){0};
    switch (v->type) {
    case VT_EMPTY: i = 0; break;
    case VT_BOOL: i = v->boolean ? -1 : 0; break;
    case VT_I1: i = (int8_t)v->bits; break;
    case VT_UI1: i = (uint8_t)v->bits; break;
    case VT_I2: i = (int16_t)v->bits; break;
    case VT_UI2: i = (u16)v->bits; break;
    case VT_INT: case VT_I4: i = v->number; break;
    case VT_UINT: case VT_UI4: i = (u32)v->bits; break;
    case VT_I8: i = (int64_t)v->bits; break;
    case VT_UI8:
        *n = (Number){1, 0, v->bits, (double)v->bits};
        return 0;
    case VT_R4: { float f; __builtin_memcpy(&f, &v->bits, 4); n->real = f; return 0; }
    case VT_R8: case VT_DATE: __builtin_memcpy(&n->real, &v->bits, 8); return 0;
    case VT_CY: n->real = (double)(int64_t)v->bits / 10000.0; return 0;
    case VT_DECIMAL: {
        const Decimal *d = (const Decimal *)v;
        double value = (double)d->high * 18446744073709551616.0 + (double)d->low;
        double power = 1;
        for (int k = 0; k < d->scale; ++k) power *= 10;
        *n = (Number){!d->scale && !d->high, d->sign >> 7, d->low, (d->sign >> 7 ? -value : value) / power};
        return 0;
    }
    case VT_BSTR: {
        u32 hr = target == VT_DATE ? VarDateFromStr(v->string, lcid, 0, &n->real) : MISMATCH;
        return hr ? VarR8FromStr(v->string, lcid, 0, &n->real) : 0;
    }
    default: return MISMATCH;
    }
    *n = (Number){1, i < 0, i < 0 ? 0 - (uint64_t)i : (uint64_t)i, (double)i};
    return 0;
}
static u32 write_integer(const Number *n, u16 target, uint64_t *out) {
    uint64_t magnitude = n->magnitude;
    int negative = n->negative;
    if (!n->exact) {
        double v = half_even(n->real);
        negative = v < 0;
        if (negative) v = -v;
        if (!(v < 18446744073709551616.0)) return OVERFLOWED;
        magnitude = (uint64_t)v;
    }
    uint64_t max;
    int is_signed = 0;
    switch (target) {
    case VT_I1: max = 127, is_signed = 1; break;
    case VT_UI1: max = 255; break;
    case VT_I2: max = 32767, is_signed = 1; break;
    case VT_UI2: max = 65535; break;
    case VT_I4: case VT_INT: max = 0x7fffffff, is_signed = 1; break;
    case VT_UI4: case VT_UINT: max = UINT32_MAX; break;
    case VT_I8: max = INT64_MAX, is_signed = 1; break;
    default: max = UINT64_MAX; break;
    }
    if (magnitude > max + (is_signed && negative) || (negative && magnitude && !is_signed)) return OVERFLOWED;
    *out = negative ? 0 - magnitude : magnitude;
    return 0;
}
static u32 currency_text(int64_t v, u32 lcid, u16 **out) {
    uint64_t m = v < 0 ? 0 - (uint64_t)v : (uint64_t)v;
    u16 text[28];
    int n = 28;
    unsigned part = (unsigned)(m % 10000), places = 4;
    while (places && part % 10 == 0) part /= 10, --places;
    for (unsigned i = 0; i < places; ++i, part /= 10) text[--n] = (u16)('0' + part % 10);
    if (places) text[--n] = locale_char(lcid, 0x0e, '.');
    m /= 10000;
    do text[--n] = (u16)('0' + m % 10); while (m /= 10);
    if (v < 0) text[--n] = '-';
    return (*out = SysAllocStringLen(text + n, (u32)(28 - n))) ? 0 : NO_MEMORY;
}
static u32 convert_wide(Variant *out, const Variant *v, u32 lcid, u16 flags, u16 target) {
    Number n;
    u32 hr = read_variant(v, lcid, target, &n);
    if (hr) return hr;
    *out = (Variant){.type = target};
    switch (target) {
    case VT_BSTR:
        if (v->type == VT_DATE) return VarBstrFromDate(n.real, lcid, 0, &out->string);
        if (v->type == VT_CY) return currency_text((int64_t)v->bits, lcid, &out->string);
        if (n.exact) return integer_text(n.magnitude, n.negative, &out->string);
        return number_text(n.real, v->type == VT_R4 ? 7 : 15, lcid, 0, &out->string);
    case VT_BOOL: out->boolean = n.real != 0 ? -1 : 0; return 0;
    case VT_R4: {
        float f;
        hr = VarR4FromR8(n.real, &f);
        __builtin_memcpy(&out->bits, &f, 4);
        return hr;
    }
    case VT_DATE:
        if (!(n.real > -657435.0 && n.real < 2958466.0)) return OVERFLOWED;
        __builtin_memcpy(&out->bits, &n.real, 8);
        return 0;
    case VT_R8: __builtin_memcpy(&out->bits, &n.real, 8); return 0;
    case VT_CY: {
        double scaled = half_even(n.real * 10000.0);
        if (!(scaled > -9223372036854775808.0 && scaled < 9223372036854775808.0)) return OVERFLOWED;
        out->bits = (uint64_t)(int64_t)scaled;
        return 0;
    }
    case VT_DECIMAL: {
        Decimal d = {.reserved = VT_DECIMAL, .low = n.magnitude, .sign = n.negative ? 128 : 0};
        if (!n.exact) {
            // Fifteen digits are exact in a double. Move the point behind them.
            double m = n.real < 0 ? -n.real : n.real;
            if (m >= 18446744073709551616.0) return OVERFLOWED;
            d.sign = n.real < 0 ? 128 : 0;
            double scaled = m;
            while (d.scale < 28 && scaled < 1e14 && scaled != (double)(uint64_t)scaled) {
                double power = 1;
                for (int k = 0; k <= d.scale; ++k) power *= 10;
                scaled = m * power;
                ++d.scale;
            }
            d.low = (uint64_t)half_even(scaled);
            while (d.scale && d.low % 10 == 0) d.low /= 10, --d.scale;
        }
        __builtin_memcpy(out, &d, sizeof d);
        return 0;
    }
    case VT_I1: case VT_UI1: case VT_I2: case VT_UI2: case VT_I4: case VT_UI4: case VT_INT: case VT_UINT:
    case VT_I8: case VT_UI8: return write_integer(&n, target, &out->bits);
    }
    (void)flags;
    return MISMATCH;
}
typedef struct { Variant *args; int32_t *ids; u32 count, named; } Params;
// An object converts through its default property.
static u32 default_value(void *object, u32 lcid, Variant *out) {
    static const Guid none;
    Params no_args = {0};
    if (!object) return MISMATCH;
    u32 (*invoke)(void *, int32_t, const Guid *, u32, u16, Params *, Variant *, void *, u32 *) =
        (*(void ***)object)[6];
    VariantInit(out);
    return invoke(object, 0, &none, lcid, 2 | 1, &no_args, out, NULL, NULL) ? MISMATCH : 0;
}
OLE u32 WxeVariantChangeTypeEx(Variant *dest, const Variant *src, u32 lcid, u16 flags, u16 target) {
    if (!dest || !src) return BAD_ARG;
    Variant v = {0}, next = {0}, result = {0};
    u32 hr = VariantCopyInd(&v, src);
    if (!hr && v.type == VT_DISPATCH && target != VT_DISPATCH && target != VT_UNKNOWN) {
        if (flags & 1) hr = MISMATCH; // VARIANT_NOVALUEPROP
        else if (!(hr = default_value(v.object, lcid, &next))) {
            VariantClear(&v);
            v = next;
        }
    }
    if (!hr) {
        int wide = v.type != target && (wide_type(v.type) || wide_type(target)) && target != VT_EMPTY && target != VT_NULL;
        hr = wide ? convert_wide(&result, &v, lcid, flags, target) : WxeVariantChange(&result, &v, flags, target);
        // "1,50" converts to an integer through its real value.
        if (hr == MISMATCH && !wide && v.type == VT_BSTR && target != VT_BSTR)
            hr = convert_wide(&result, &v, lcid, flags, target);
    }
    VariantClear(&v);
    if (!hr && !(hr = VariantClear(dest))) *dest = result;
    else VariantClear(&result);
    return hr;
}
OLE u32 WxeVariantChangeType(Variant *dest, const Variant *src, u16 flags, u16 target) {
    return WxeVariantChangeTypeEx(dest, src, 0x400, flags, target);
}

OLE u32 VarBstrCat(const u16 *a, const u16 *b, u16 **out) {
    if (!out) return BAD_ARG;
    u32 n = SysStringByteLen(a), m = SysStringByteLen(b);
    u16 *s = SysAllocStringByteLen(NULL, n + m);
    if (!s) return NO_MEMORY;
    if (n) __builtin_memcpy(s, a, n);
    if (m) __builtin_memcpy((char *)s + n, b, m);
    *out = s;
    return 0;
}
OLE u32 VarBstrCmp(const u16 *a, const u16 *b, u32 lcid, u32 flags) {
    u32 n = SysStringLen(a), m = SysStringLen(b);
    if (!n || !m) return n == m ? 1 : n ? 2 : 0; // VARCMP_EQ, GT, LT
    int order = CompareStringW(lcid ? lcid : 0x400, flags, a, (int)n, b, (int)m);
    return order ? (u32)order - 1 : BAD_ARG;
}
OLE u32 VarCmp(const Variant *a, const Variant *b, u32 lcid, u32 flags) {
    if (!a || !b) return BAD_ARG;
    Variant x = {0}, y = {0};
    Number p, q;
    u32 hr = VariantCopyInd(&x, a);
    if (!hr) hr = VariantCopyInd(&y, b);
    if (hr) goto done;
    if (x.type == VT_NULL || y.type == VT_NULL) hr = 3; // VARCMP_NULL
    else if (x.type == VT_BSTR || y.type == VT_BSTR) {
        int strings = (x.type == VT_BSTR || x.type == VT_EMPTY) && (y.type == VT_BSTR || y.type == VT_EMPTY);
        // A number always sorts before a string.
        hr = strings ? VarBstrCmp(x.type == VT_BSTR ? x.string : NULL, y.type == VT_BSTR ? y.string : NULL, lcid, flags)
                     : x.type == VT_BSTR ? 2 : 0;
    } else if (!(hr = read_variant(&x, lcid, 0, &p)) && !(hr = read_variant(&y, lcid, 0, &q))) {
        if (p.exact && q.exact && p.negative == q.negative)
            hr = p.magnitude == q.magnitude ? 1 : (p.magnitude < q.magnitude) != p.negative ? 0 : 2;
        else hr = p.real < q.real ? 0 : p.real > q.real ? 2 : 1;
    }
done:
    VariantClear(&x);
    VariantClear(&y);
    return hr;
}

// ---- Active objects are class monikers in the running object table.
static void drop(void *o) { if (o) ((u32 (*)(void *))(*(void ***)o)[2])(o); }
OLE u32 RegisterActiveObject(void *object, const Guid *id, u32 flags, u32 *cookie) {
    void *table = NULL, *name = NULL;
    if (!object || !id || !cookie || flags > 1) return BAD_ARG;
    *cookie = 0;
    u32 hr = GetRunningObjectTable(0, &table);
    if (!hr) hr = CreateClassMoniker(id, &name);
    if (!hr) // A strong registration keeps the object alive.
        hr = ((u32 (*)(void *, u32, void *, void *, u32 *))(*(void ***)table)[3])(table, !flags, object, name, cookie);
    drop(name);
    drop(table);
    return hr;
}
OLE u32 RevokeActiveObject(u32 cookie, void *reserved) {
    void *table = NULL;
    if (reserved) return BAD_ARG;
    u32 hr = GetRunningObjectTable(0, &table);
    if (!hr) hr = ((u32 (*)(void *, u32))(*(void ***)table)[4])(table, cookie);
    drop(table);
    return hr;
}
OLE u32 GetActiveObject(const Guid *id, void *reserved, void **out) {
    void *table = NULL, *name = NULL;
    if (!id || !out) return BAD_ARG;
    (void)reserved;
    *out = NULL;
    u32 hr = GetRunningObjectTable(0, &table);
    if (!hr) hr = CreateClassMoniker(id, &name);
    if (!hr && ((u32 (*)(void *, void *, void **))(*(void ***)table)[6])(table, name, out)) {
        *out = NULL;
        hr = UNAVAILABLE;
    }
    drop(name);
    drop(table);
    return hr;
}

// ---- Type information supplied by the caller
OLE u32 DispGetIDsOfNames(void *info, const u16 **names, u32 count, int32_t *ids) {
    if (!info) return BAD_ARG;
    return ((u32 (*)(void *, const u16 **, u32, int32_t *))(*(void ***)info)[10])(info, names, count, ids);
}
OLE u32 DispInvoke(void *self, void *info, int32_t id, u16 flags, Params *params, Variant *result, void *exception,
                   u32 *argument) {
    if (!info) return BAD_ARG;
    return ((u32 (*)(void *, void *, int32_t, u16, Params *, Variant *, void *, u32 *))(*(void ***)info)[11])(
        info, self, id, flags, params, result, exception, argument);
}

// ---- NDR wire form of a BSTR: FLAGGED_WORD_BLOB behind its conformance
OLE u32 BSTR_UserSize(u32 *flags, u32 start, u16 **s) {
    (void)flags;
    return ((start + 3) & ~3u) + 12 + ((SysStringByteLen(*s) + 1) & ~1u);
}
OLE uint8_t *BSTR_UserMarshal(u32 *flags, uint8_t *at, u16 **s) {
    (void)flags;
    at = (uint8_t *)(((uintptr_t)at + 3) & ~(uintptr_t)3);
    u32 bytes = SysStringByteLen(*s), units = (bytes + 1) / 2;
    u32 head[3] = {units, *s ? bytes : UINT32_MAX, units};
    __builtin_memcpy(at, head, 12);
    if (bytes) __builtin_memcpy(at + 12, *s, units * 2);
    return at + 12 + units * 2;
}
OLE uint8_t *BSTR_UserUnmarshal(u32 *flags, uint8_t *at, u16 **s) {
    (void)flags;
    at = (uint8_t *)(((uintptr_t)at + 3) & ~(uintptr_t)3);
    u32 head[3];
    __builtin_memcpy(head, at, 12);
    if (head[0] != head[2] || head[2] > 0x3fffffff || (head[1] != UINT32_MAX && (head[1] + 1) / 2 != head[2])) return NULL;
    SysFreeString(*s);
    *s = head[1] == UINT32_MAX ? NULL : SysAllocStringByteLen((const char *)at + 12, head[1]);
    return at + 12 + head[2] * 2;
}
OLE void BSTR_UserFree(u32 *flags, u16 **s) {
    (void)flags;
    SysFreeString(*s);
    *s = NULL;
}

// ---- Type libraries
#include "typelib_own.h"
u32 GetModuleFileNameW(uintptr_t, u16 *, u32);

static u32 tl_types(TypeObject *lib) {
    u32 count;
    __builtin_memcpy(&count, lib->data + 20, 4);
    return count;
}
static u32 tl_by_id(TypeObject *lib, const void *iid, TypeObject **out) {
    return own_type_info(0, lib->data, iid, out);
}
static void *const type_lib_methods[13] = {
    to_query, to_add, to_release, tl_types, to_none2, to_none2, tl_by_id, to_none1, to_none1,
    to_none5, to_none3, to_none5, to_none1
};

// Only the running program's own library is available. Another file fails as
// an unreadable one, so callers do not continue with an empty pointer.
OLE u32 LoadTypeLibEx(const u16 *path, u32 kind, void **out) {
    static const Guid none = {0};
    u16 own[260];
    if (!path || !out || kind > 2) return BAD_ARG;
    *out = NULL;
    u32 n = GetModuleFileNameW(0, own, 260);
    if (!n || n >= 260) return NO_LIBRARY;
    for (u32 i = 0; i <= n; ++i)
        if (!ti_same(own[i], path[i])) return NO_LIBRARY;
    return to_make(0, type_lib_methods, &none, (TypeObject **)out) ? NO_LIBRARY : 0;
}
OLE u32 LoadTypeLib(const u16 *path, void **out) { return LoadTypeLibEx(path, 0, out); }
OLE u32 RegisterTypeLib(void *library, const u16 *path, const u16 *help) {
    (void)help;
    return library && path ? 0x8002801cu : BAD_ARG; // TYPE_E_REGISTRYACCESS
}
OLE u32 QueryPathOfRegTypeLib(const Guid *id, u16 major, u16 minor, u32 lcid, u16 **path) {
    (void)major, (void)minor, (void)lcid;
    if (!id || !path) return BAD_ARG;
    *path = NULL;
    return 0x8002801du; // TYPE_E_LIBNOTREGISTERED
}
OLE u32 OleCreatePictureIndirect(const void *desc, const Guid *id, int own, void **out) {
    (void)desc, (void)id, (void)own;
    if (!out) return BAD_ARG;
    *out = NULL;
    return NOT_IMPLEMENTED;
}
OLE u32 OleCreateFontIndirect(const void *desc, const Guid *id, void **out) {
    (void)desc, (void)id;
    if (!out) return BAD_ARG;
    *out = NULL;
    return NOT_IMPLEMENTED;
}
