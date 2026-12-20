// SPDX-License-Identifier: MIT
// Gregorian NLS data. Day-of-week fields start on Monday independently
// of the locale's preferred first weekday. Month 13 exists but is empty.
static const u16 *calendar_text(u32 id, u32 field) {
    static const u16 *const days[][7] = {
        {L"Monday",L"Tuesday",L"Wednesday",L"Thursday",L"Friday",L"Saturday",L"Sunday"},
        {L"Montag",L"Dienstag",L"Mittwoch",L"Donnerstag",L"Freitag",L"Samstag",L"Sonntag"},
        {L"Mon",L"Tue",L"Wed",L"Thu",L"Fri",L"Sat",L"Sun"},
        {L"Mo",L"Di",L"Mi",L"Do",L"Fr",L"Sa",L"So"},
        {L"Mo",L"Tu",L"We",L"Th",L"Fr",L"Sa",L"Su"}
    };
    static const u16 *const months[][13] = {
        {L"January",L"February",L"March",L"April",L"May",L"June",L"July",L"August",L"September",L"October",L"November",L"December",L""},
        {L"Januar",L"Februar",L"März",L"April",L"Mai",L"Juni",L"Juli",L"August",L"September",L"Oktober",L"November",L"Dezember",L""},
        {L"Jan",L"Feb",L"Mar",L"Apr",L"May",L"Jun",L"Jul",L"Aug",L"Sep",L"Oct",L"Nov",L"Dec",L""},
        {L"Jan",L"Feb",L"Mrz",L"Apr",L"Mai",L"Jun",L"Jul",L"Aug",L"Sep",L"Okt",L"Nov",L"Dez",L""}
    };
    int de = id == 0x407 || id == 7;
    int gb = id == 0x809;
    if (!de && !gb && id != 9 && id != 0x409 && id != 0x7f) return NULL;
    if (field >= 7 && field <= 13) return days[de][field-7];
    if (field >= 14 && field <= 20) return days[2+de][field-14];
    if (field >= 0x31 && field <= 0x37) return days[de ? 3 : 4][field-0x31];
    if (field >= 0x15 && field <= 0x21) return months[de][field-0x15];
    if (field >= 0x22 && field <= 0x2e) return months[2+de][field-0x22];
    switch (field) {
    case 1: return L"1";
    case 2: return de ? L"Gregorianischer Kalender" : L"Gregorian Calendar";
    case 5: return de ? L"dd.MM.yyyy" : gb ? L"dd/MM/yyyy" : id == 0x7f ? L"MM/dd/yyyy" : L"M/d/yyyy";
    case 6: return de ? L"dddd, d. MMMM yyyy" : gb ? L"dd MMMM yyyy" : L"dddd, MMMM d, yyyy";
    case 0x2f: return L"MMMM yyyy";
    case 0x38: return de ? L"d. MMMM" : gb ? L"d MMMM" : L"MMMM d";
    default: return NULL;
    }
}

int WIN(GetCalendarInfoEx, 28) GetCalendarInfoEx(const u16 *name, u32 calendar, const u16 *reserved,
        u32 type, u16 *out, int cap, u32 *value) {
    int numeric = !!(type & 0x20000000u);
    if (reserved || calendar != 1 || cap < 0 ||
        (numeric ? out || cap || !value : value || (!out && cap))) {
        SetLastError(87);
        return 0;
    }
    u32 id = LocaleNameToLCID(name, 0x08000000);
    if (!id) return 0;
    u32 field = type & 0xffff;
    if ((type & 0x0fff0000) || ((type & 0x10000000) && (field < 0x15 || field > 0x2e)) ||
        (numeric && field != 1)) {
        SetLastError(1004);
        return 0;
    }
    const u16 *text = calendar_text(id, field);
    if (!text) {
        SetLastError(1004);
        return 0;
    }
    if (numeric) {
        *value = calendar;
        return sizeof *value / sizeof *out;
    }
    int length = 0;
    while (text[length]) ++length;
    return locale_copy(text, length, out, cap);
}
