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
CRT int64_t _time64(int64_t *out) {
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
#endif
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
#ifdef _M_IX86
extern int *_errno(void);
typedef struct {
    int sec, min, hour, mday, mon, year, wday, yday, isdst;
} CrtTime;

CRT int _gmtime64_s(CrtTime *out, const int64_t *seconds) {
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
CRT int _localtime64_s(CrtTime *out, const int64_t *seconds) {
    // Same UTC zone as GetLocalTime and GetTimeZoneInformation below.
    return _gmtime64_s(out, seconds);
}
#endif

void WIN(GetSystemTime, 4) GetSystemTime(Calendar *out) {
    int64_t ticks = 0;
    GetSystemTimeAsFileTime(&ticks);
    FileTimeToSystemTime(&ticks, out);
}
void WIN(GetLocalTime, 4) GetLocalTime(Calendar *out) { GetSystemTime(out); }
u32 WIN(GetTimeZoneInformation, 4) GetTimeZoneInformation(Zone *out) {
    if (!out) {
        invalid();
        return UINT32_MAX;
    }
    *out = (Zone){.standard = L"UTC", .daylight = L"UTC"};
    return 0; // TIME_ZONE_ID_UNKNOWN, no daylight adjustment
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
