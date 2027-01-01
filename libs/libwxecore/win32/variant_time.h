// SPDX-License-Identifier: MIT
// Dates of Automation, for both widths. The includer defines OLE_TIME.
#include "system_time.h"
// ---- Dates. Day zero is 30 December 1899. The fraction is always the time
// of day, so times before day zero grow away from it.
static int32_t civil_days(int32_t y, int m, int d) {
    y -= m <= 2;
    int32_t era = (y >= 0 ? y : y - 399) / 400, yoe = y - era * 400;
    return era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + (153 * (m + (m > 2 ? -3 : 9)) + 2) / 5 + d - 1 - 693899;
}
static void civil_date(int32_t days, SystemTime *t) {
    int32_t z = days + 693899, era = (z >= 0 ? z : z - 146096) / 146097;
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
    int32_t days = (int32_t)date;
    double part = date - (double)days;
    if (part < 0) part = -part;
    int32_t seconds = (int32_t)(part * 86400.0 + 0.5);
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
    int32_t days = civil_days(year, month, 1) + t->day - 1;
    double part = (t->hour * 3600 + t->minute * 60 + t->second) / 86400.0;
    *out = days < 0 ? (double)days - part : (double)days + part;
    return 1;
}
OLE_TIME(VariantTimeToSystemTime, 12)(double date, SystemTime *out) {
    Udate value;
    if (!out || !split_date(date, &value)) return 0;
    *out = value.st;
    return 1;
}
OLE_TIME(SystemTimeToVariantTime, 8)(const SystemTime *t, double *out) { return t && out && join_date(t, out); }

// Use the same calendar and clock preferences as the caller’s Win32 formatting APIs.
static u32 date_bstr(double date, u32 lcid, u32 flags, u16 **out) {
    Udate value;
    u16 text[160];
    int n = 0;
    if (!out) return 0x80070057u;
    *out = NULL;
    if ((flags & 3) == 3) return 0x80070057u; // time only and date only conflict
    if (!split_date(date, &value)) return 0x80020005u;
    int days = (int32_t)date != 0, time = value.st.hour || value.st.minute || value.st.second;
    int show_date = !(flags & 1) && (days || !time || (flags & 2)), show_time = !(flags & 2) && (time || (flags & 1));
    if (!lcid) lcid = 0x400;
    if (show_date) n = GetDateFormatW(lcid, 1, &value.st, NULL, text, 80);
    if (show_date && !n) return 0x80070057u;
    if (show_date && show_time) text[n - 1] = ' ';
    if (show_time && !GetTimeFormatW(lcid, 0, &value.st, NULL, text + n, 80)) return 0x80070057u;
    return (*out = SysAllocString(text)) ? 0 : 0x8007000eu;
}
