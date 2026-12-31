// SPDX-License-Identifier: MIT
// Both PE formats use the same SYSTEMTIME and FILETIME layouts. WXE's
// current local time zone is UTC, matching its CRT and the anyOS clock.
#include "dispatcher.h"
DISPATCH_IMPORT void __stdcall GetSystemTimeAsFileTime(int64_t *);
extern uint64_t __stdcall GetTickCount64(void);

typedef struct {
    u16 year, month, weekday, day, hour, minute, second, ms;
} Calendar;
typedef struct {
    int32_t bias;
    u16 standard[32];
    Calendar winter;
    int32_t standard_bias;
    u16 daylight[32];
    Calendar summer;
    int32_t daylight_bias;
} Zone;
_Static_assert(sizeof(Zone) == 172, "TIME_ZONE_INFORMATION");

static int invalid(void) {
    SetLastError(87);
    return 0;
}
static u32 days_before(u32 year) {
    u32 y = year - 1601;
    return y * 365 + y / 4 - y / 100 + y / 400;
}
static u32 length(u32 year, u32 month) {
    static const unsigned char days[] = {31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31};
    return days[month - 1] + (month == 2 && !(year % 4) && (year % 100 || !(year % 400)));
}
int WIN(SystemTimeToFileTime, 8) SystemTimeToFileTime(const Calendar *t, int64_t *out) {
    if (!t || !out || t->year < 1601 || t->year > 30827 || !t->month || t->month > 12 || !t->day ||
        t->day > length(t->year, t->month) || t->hour >= 24 || t->minute >= 60 || t->second >= 60 ||
        t->ms >= 1000)
        return invalid();
    u32 days = days_before(t->year) + t->day - 1;
    for (u32 m = 1; m < t->month; m++)
        days += length(t->year, m);
    u32 ms = ((t->hour * 60 + t->minute) * 60 + t->second) * 1000 + t->ms;
    *out = (days * INT64_C(86400000) + ms) * 10000;
    return 1;
}
// Freestanding i386 has no CRT 64-bit divide helper.
static uint64_t split(uint64_t n, u32 divisor, u32 *remainder) {
#ifdef _M_IX86
    u32 high = n >> 32, low;
    __asm__ volatile("divl %4"
                     : "=a"(low), "=d"(*remainder)
                     : "a"((u32)n), "d"(high % divisor), "rm"(divisor)
                     : "cc");
    return ((uint64_t)(high / divisor) << 32) | low;
#else
    *remainder = n % divisor;
    return n / divisor;
#endif
}

#ifdef _M_IX86
extern int __stdcall QueryPerformanceCounter(int64_t *);
uint64_t WIN(GetTickCount64, 0) GetTickCount64(void) {
    int64_t ticks;
    u32 remainder;
    return QueryPerformanceCounter(&ticks) ? split((uint64_t)ticks, 10000, &remainder) : 0;
}
#endif

__declspec(dllexport) int64_t _time64(int64_t *out) {
    int64_t ticks;
    u32 remainder;
    GetSystemTimeAsFileTime(&ticks);
    int64_t seconds = ticks < 116444736000000000LL
                          ? -1
                          : (int64_t)split((uint64_t)(ticks - 116444736000000000LL), 10000000, &remainder);
    if (out)
        *out = seconds;
    return seconds;
}
int WIN(FileTimeToSystemTime, 8) FileTimeToSystemTime(const int64_t *file, Calendar *out) {
    if (!file || !out || *file < 0)
        return invalid();
    u32 sub, ms;
    uint64_t total = split((uint64_t)*file, 10000, &sub);
    u32 days = (u32)split(total, 86400000, &ms);
    u32 year = 1601, end = 30829;
    while (end - year > 1) {
        u32 mid = (year + end) / 2;
        if (days_before(mid) <= days)
            year = mid;
        else
            end = mid;
    }
    u32 day = days - days_before(year), month = 1;
    while (day >= length(year, month)) {
        day -= length(year, month);
        month++;
    }
    *out = (Calendar){year,         month,           (days + 1) % 7, day + 1,
                      ms / 3600000, ms / 60000 % 60, ms / 1000 % 60, ms % 1000};
    return 1;
}
// DOS timestamps encode local time with two-second precision.
int WIN(FileTimeToDosDateTime, 12) FileTimeToDosDateTime(const int64_t *file, u16 *date, u16 *time) {
    Calendar t;
    if (!date || !time || !FileTimeToSystemTime(file, &t) || t.year < 1980 || t.year > 2107)
        return invalid();
    *date = ((t.year - 1980) << 9) | (t.month << 5) | t.day;
    *time = (t.hour << 11) | (t.minute << 5) | (t.second / 2);
    return 1;
}

int WIN(DosDateTimeToFileTime, 12) DosDateTimeToFileTime(u16 date, u16 time, int64_t *file) {
    Calendar t = {1980 + (date >> 9), (date >> 5) & 15, 0, date & 31,
                  time >> 11, (time >> 5) & 63, (time & 31) * 2, 0};
    return SystemTimeToFileTime(&t, file);
}

#ifdef _M_IX86
int WIN(SetFileTime, 16) SetFileTime(u32 h, const int64_t *created, const int64_t *access, const int64_t *modified) {
    return wxe_call(0x02d7, h, U(created), U(access), U(modified));
}
#endif

DISPATCH_IMPORT int *_errno(void);
typedef struct {
    int sec, min, hour, mday, mon, year, wday, yday, isdst;
} CrtTime;

__declspec(dllexport) int _gmtime64_s(CrtTime *out, const int64_t *seconds) {
    if (!out)
        return *_errno() = 22;
    if (!seconds || *seconds < 0 || *seconds > 32535215999LL) {
        *out = (CrtTime){-1, -1, -1, -1, -1, -1, -1, -1, -1};
        return *_errno() = 22;
    }
    int64_t ticks = (*seconds + 11644473600LL) * 10000000;
    Calendar t;
    FileTimeToSystemTime(&ticks, &t);
    int yday = t.day - 1;
    for (u32 m = 1; m < t.month; ++m)
        yday += length(t.year, m);
    *out = (CrtTime){t.second, t.minute, t.hour, t.day, t.month - 1, t.year - 1900, t.weekday, yday, 0};
    return 0;
}
#ifndef _M_IX86
// The two CRT conversions share one result per thread. WXE reserves
// bytes 0xf80..0xfa3 of the Win64 TEB page for this scratch buffer.
__declspec(dllexport) CrtTime *_gmtime64(const int64_t *seconds) {
    uintptr_t teb;
    __asm__("movq %%gs:0x30, %0" : "=r"(teb));
    CrtTime *result = (CrtTime *)(teb + 0xf80);
    return _gmtime64_s(result, seconds) ? NULL : result;
}

__declspec(dllexport) CrtTime *_localtime64(const int64_t *seconds) {
    return _gmtime64(seconds);
}

#endif

// WXE local time follows UTC, without daylight saving transitions.
// Programs of msvcrt.dll read these variables themselves.
__declspec(dllexport) long _timezone, _dstbias;
__declspec(dllexport) int _daylight;
static char standard_name[] = "UTC", daylight_name[] = "UTC";
__declspec(dllexport) char *_tzname[] = {standard_name, daylight_name};

__declspec(dllexport) long *__timezone(void) { return &_timezone; }
#ifdef _M_IX86
__declspec(dllexport) long *__dstbias(void) { return &_dstbias; }
#endif
__declspec(dllexport) int *__daylight(void) { return &_daylight; }
__declspec(dllexport) char **__tzname(void) { return _tzname; }
__declspec(dllexport) void _tzset(void) {
    _timezone = 0;
#ifdef _M_IX86
    _dstbias = 0;
#endif
    _daylight = 0;
    _tzname[0] = standard_name;
    _tzname[1] = daylight_name;
}

__declspec(dllexport) double _difftime64(int64_t end, int64_t start) {
    if (end < 0 || start < 0) {
#ifdef _M_IX86
        extern void _invalid_parameter_noinfo(void);
        _invalid_parameter_noinfo();
#endif
        *_errno() = 22;
        return 0;
    }
    return (double)(end - start);
}

#ifndef _M_IX86
// Normalize the month before counting days. The other fields can spill
// into adjacent days, so work in signed seconds until the final bounds check.
__declspec(dllexport) int64_t _mktime64(CrtTime *t) {
    if (t) {
        int64_t year = (int64_t)t->year + 1900 + t->mon / 12;
        int month = t->mon % 12;
        if (month < 0) {
            month += 12;
            year--;
        }
        if (year >= 1969 && year <= 3001) {
            int64_t days = (int64_t)days_before(year) - days_before(1970) + t->mday - 1;
            for (int i = 1; i <= month; i++)
                days += length(year, i);
            int64_t seconds = ((days * 24 + t->hour) * 60 + t->min) * 60 + t->sec;
            if (seconds >= 0 && seconds <= 32535215999LL && !_gmtime64_s(t, &seconds))
                return seconds;
        }
    }
    *_errno() = 22;
    return -1;
}
// The zone above is UTC, so both directions agree.
__declspec(dllexport) int64_t _mkgmtime64(CrtTime *t) { return _mktime64(t); }
#endif

__declspec(dllexport) int _localtime64_s(CrtTime *out, const int64_t *seconds) {
    // Same UTC zone as GetLocalTime and GetTimeZoneInformation below.
    return _gmtime64_s(out, seconds);
}

#include "strftime.h"

void WIN(GetSystemTime, 4) GetSystemTime(Calendar *out) {
    int64_t ticks = 0;
    GetSystemTimeAsFileTime(&ticks);
    FileTimeToSystemTime(&ticks, out);
}
void WIN(GetLocalTime, 4) GetLocalTime(Calendar *out) { GetSystemTime(out); }
// The names under which time_zones.rs lists the zone in the registry.
#define UTC_NAME L"Coordinated Universal Time"
u32 WIN(GetTimeZoneInformation, 4) GetTimeZoneInformation(Zone *out) {
    if (!out) {
        invalid();
        return UINT32_MAX;
    }
    *out = (Zone){.standard = UTC_NAME, .daylight = UTC_NAME};
    return 0; // TIME_ZONE_ID_UNKNOWN, no daylight adjustment
}
typedef struct {
    Zone zone;
    u16 key[128];
    uint8_t disabled;
} DynamicZone;
_Static_assert(sizeof(DynamicZone) == 432, "DYNAMIC_TIME_ZONE_INFORMATION");

u32 WIN(GetDynamicTimeZoneInformation, 4) GetDynamicTimeZoneInformation(DynamicZone *out) {
    if (!out) {
        invalid();
        return UINT32_MAX;
    }
    *out = (DynamicZone){.zone = {.standard = UTC_NAME, .daylight = UTC_NAME},
                         .key = L"UTC", .disabled = 1};
    return 0;
}
int WIN(GetTimeZoneInformationForYear, 12)
GetTimeZoneInformationForYear(u16 year, const DynamicZone *zone, Zone *out) {
    (void)year; // no zone here has rules that change with the year
    if (!out) return invalid();
    if (zone) *out = zone->zone;
    else GetTimeZoneInformation(out);
    return 1;
}
static int adjust(const Zone *zone, const Calendar *in, Calendar *out, int direction) {
    int64_t ticks;
    if (!SystemTimeToFileTime(in, &ticks))
        return 0;
    if (zone) {
        if (zone->summer.month || zone->winter.month) {
            SetLastError(50);
            return 0;
        }
        int64_t delta = (int64_t)zone->bias * direction * 600000000;
        if ((delta > 0 && ticks > INT64_MAX - delta) || ticks < -delta)
            return invalid();
        ticks += delta;
    }
    return FileTimeToSystemTime(&ticks, out);
}
int WIN(TzSpecificLocalTimeToSystemTime, 12)
    TzSpecificLocalTimeToSystemTime(const Zone *zone, const Calendar *in, Calendar *out) {
    return adjust(zone, in, out, 1);
}
int WIN(SystemTimeToTzSpecificLocalTime, 12)
    SystemTimeToTzSpecificLocalTime(const Zone *zone, const Calendar *in, Calendar *out) {
    return adjust(zone, in, out, -1);
}
int WIN(FileTimeToLocalFileTime, 8) FileTimeToLocalFileTime(const int64_t *in, int64_t *out) {
    if (!in || !out || *in < 0)
        return invalid();
    *out = *in;
    return 1;
}
int WIN(LocalFileTimeToFileTime, 8) LocalFileTimeToFileTime(const int64_t *in, int64_t *out) {
    return FileTimeToLocalFileTime(in, out);
}
int WIN(QueryUnbiasedInterruptTime, 4) QueryUnbiasedInterruptTime(uint64_t *out) {
    if (!out)
        return invalid();
    *out = GetTickCount64() * 10000;
    return 1;
}
// The performance counter runs at 10 MHz, the unit of interrupt time. The
// guest is never suspended, so biased and unbiased time are the same.
extern int __stdcall QueryPerformanceCounter(int64_t *);
void WIN(QueryUnbiasedInterruptTimePrecise, 4) QueryUnbiasedInterruptTimePrecise(uint64_t *out) {
    QueryPerformanceCounter((int64_t *)out);
}
void WIN(QueryInterruptTimePrecise, 4) QueryInterruptTimePrecise(uint64_t *out) {
    QueryPerformanceCounter((int64_t *)out);
}
void WIN(QueryInterruptTime, 4) QueryInterruptTime(uint64_t *out) {
    *out = GetTickCount64() * 10000;
}

// C locale, using the same UTC zone as GetTimeZoneInformation above.
// Always reserve one UTF-16 code unit for the terminator.
typedef struct {
    u16 *dst;
    size_t pos, capacity;
} TimeText;

static int put_unit(TimeText *text, u16 unit) {
    if (text->pos >= text->capacity - 1)
        return 0;
    text->dst[text->pos++] = unit;
    return 1;
}

static int put_number(TimeText *text, unsigned n, unsigned width, u16 padding) {
    u16 digits[10];
    unsigned used = 0;
    do {
        digits[used++] = '0' + n % 10;
        n /= 10;
    } while (n);
    while (used < width)
        digits[used++] = padding;
    while (used)
        if (!put_unit(text, digits[--used]))
            return 0;
    return 1;
}

// The Thursday of the requested week determines its ISO year.
static void iso_week(const CrtTime *t, int *year, int *week) {
    int y = t->year + 1900, thu = t->yday + 3 - (t->wday + 6) % 7;
    int days = 337 + length(y, 2);
    if (thu < 0) {
        --y;
        thu += 337 + length(y, 2);
    } else if (thu >= days) {
        ++y;
        thu -= days;
    }
    *year = y;
    *week = 1 + thu / 7;
}

// Composite expansions below are constant and acyclic. A capacity failure
// returns zero, an invalid directive or field returns -1.
static int format_time(TimeText *out, const u16 *fmt, const CrtTime *t, int unpadded) {
    static const char *const days[] = {
        "Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"};
    static const char *const months[] = {"January", "February", "March", "April", "May", "June",
        "July", "August", "September", "October", "November", "December"};
    while (*fmt) {
        u16 c = *fmt++;
        if (c != '%') {
            if (!put_unit(out, c))
                return 0;
            continue;
        }
        int alt = *fmt == '#';
        if (alt)
            ++fmt;
        c = *fmt++;
        const char *name = NULL;
        const u16 *sub = NULL;
        int n = 0, max = 0, min = 0, width = 2, limit = 32;
        int strip = alt || unpadded;
        switch (c) {
        case '%': case 't': case 'n':
            if (!put_unit(out, c == 'n' ? '\n' : c == 't' ? '\t' : '%'))
                return 0;
            continue;
        case 'a': case 'A':
            if ((unsigned)t->wday > 6) return -1;
            name = days[t->wday];
            if (c == 'a') limit = 3;
            break;
        case 'b': case 'B': case 'h':
            if ((unsigned)t->mon > 11) return -1;
            name = months[t->mon];
            if (c != 'B') limit = 3;
            break;
        case 'c': case 'x':
            if (alt)
                sub = c == 'c' ? L"%A, %B %#d, %Y, %T" : L"%A, %B %#d, %Y";
            else
                sub = c == 'c' ? L"%m/%d/%y %T" : L"%m/%d/%y";
            strip = 0;
            break;
        case 'D': sub = L"%m/%d/%y"; break;
        case 'F': sub = L"%Y-%m-%d"; break;
        case 'R': sub = L"%H:%M"; break;
        case 'r': sub = L"%I:%M:%S %p"; break;
        case 'X': strip = 0; sub = L"%H:%M:%S"; break;
        case 'T': sub = L"%H:%M:%S"; break;
        case 'z': name = "+0000"; break;
        case 'Z': name = "UTC"; break;
        case 'd': case 'e': n = t->mday; min = 1; max = 31; break;
        case 'H': n = t->hour; max = 23; break;
        case 'I': case 'p':
            if ((unsigned)t->hour > 23) return -1;
            if (c == 'p')
                name = t->hour < 12 ? "AM" : "PM";
            else {
                n = (t->hour + 11) % 12 + 1;
                max = 12;
            }
            break;
        case 'M': n = t->min; max = 59; break;
        case 'S': n = t->sec; max = 59; break;
        case 'j':
            if ((unsigned)t->yday > 365) return -1;
            n = t->yday + 1; max = 366; width = 3;
            break;
        case 'm':
            if ((unsigned)t->mon > 11) return -1;
            n = t->mon + 1; max = 12;
            break;
        case 'u': case 'w':
            if ((unsigned)t->wday > 6) return -1;
            n = c == 'u' && !t->wday ? 7 : t->wday;
            width = 1; max = 7;
            break;
        case 'U': case 'W':
            if ((unsigned)t->wday > 6 || (unsigned)t->yday > 365) return -1;
            n = (t->yday + 7 - (c == 'U' ? t->wday : (t->wday + 6) % 7)) / 7;
            max = 53;
            break;
        case 'g': case 'G': case 'V': {
            if ((unsigned)t->wday > 6 || (unsigned)t->yday > 365 || (unsigned)t->year > 8099)
                return -1;
            int y, w;
            iso_week(t, &y, &w);
            n = c == 'g' ? y % 100 : c == 'G' ? y : w;
            max = 9999;
            if (c == 'G') width = 4;
            if (c != 'V') strip = 0;
            break;
        }
        case 'y': case 'Y': case 'C':
            if ((unsigned)t->year > 8099) return -1;
            n = 1900 + t->year;
            if (c == 'C') n /= 100;
            if (c == 'y') n %= 100;
            if (c == 'Y') width = 4;
            max = 9999;
            break;
        default: return -1;
        }
        if (name) {
            for (int i = 0; i < limit && name[i]; ++i)
                if (!put_unit(out, name[i]))
                    return 0;
        } else if (sub) {
            int ok = format_time(out, sub, t, strip);
            if (ok != 1) return ok;
        } else {
            if (n < min || n > max) return -1;
            if (!put_number(out, n, strip ? 0 : width, c == 'e' ? ' ' : '0'))
                return 0;
        }
    }
    return 1;
}

__declspec(dllexport) size_t wcsftime(u16 *dst, size_t count, const u16 *fmt, const CrtTime *t) {
    TimeText text = {dst, 0, count};
    int result = dst && count && fmt && t ? format_time(&text, fmt, t, 0) : -1;
    if (result < 0)
        *_errno() = 22;
    if (dst && count)
        dst[result == 1 ? text.pos : 0] = 0;
    return result == 1 ? text.pos : 0;
}

#ifdef _WIN64
// MSVC's time_put facet passes a fifth locale snapshot. WXE has one
// immutable C time locale, so both calls use the same bounded formatter.
__declspec(dllexport) size_t _Wcsftime(u16 *dst, size_t count, const u16 *fmt,
                                       const CrtTime *t, const void *names) {
    (void)names;
    return wcsftime(dst, count, fmt, t);
}
#endif
