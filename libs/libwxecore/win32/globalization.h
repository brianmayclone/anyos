// SPDX-License-Identifier: MIT
// Immutable WinRT views of the guest's current NLS preferences. The WXE
// profile selects one UI language, calendar, clock and currency at a time.
int __stdcall GetUserPreferredUILanguages(u32, u32 *, u16 *, u32 *);
int __stdcall GetLocaleInfoEx(const u16 *, u32, u16 *, int);
long __stdcall RegGetValueW(uintptr_t, const u16 *, const u16 *, u32, u32 *, void *, u32 *);

static u32 preference_view(const u16 *text, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    StringObject *o = malloc(sizeof *o);
    if (!o) return NOMEM;
    o->base = (Object){methods(STRING_VIEW), 1, STRING_VIEW, NULL, NULL};
    u32 n = 0;
    while (text[n]) ++n;
    u32 hr = WindowsCreateString(text, n, &o->id);
    if (hr) { free(o); return hr; }
    *out = o;
    return 0;
}
static u32 __stdcall pref_at(StringObject *o, u32 index, void **out) {
    if (!out) return POINTER;
    *out = NULL;
    return index ? BOUNDS : WindowsDuplicateString(o->id, out);
}
static u32 __stdcall pref_size(Object *o, u32 *out) {
    (void)o;
    if (!out) return POINTER;
    *out = 1;
    return 0;
}
static u32 __stdcall pref_index(StringObject *o, void *value, u32 *index, u8 *found) {
    if (!index || !found) return POINTER;
    *index = *found = 0;
    u32 n, m;
    const u16 *a = WindowsGetStringRawBuffer(o->id, &n);
    const u16 *b = WindowsGetStringRawBuffer(value, &m);
    if (n != m) return 0;
    for (u32 i = 0; i < n; ++i) if (a[i] != b[i]) return 0;
    *found = 1;
    return 0;
}
static u32 __stdcall pref_many(StringObject *o, u32 start, u32 capacity, void **out, u32 *actual) {
    if (!actual || (capacity && !out)) return POINTER;
    *actual = 0;
    if (start > 1) return BOUNDS;
    if (start || !capacity) return 0;
    u32 hr = pref_at(o, 0, out);
    if (!hr) *actual = 1;
    return hr;
}
static u32 __stdcall pref_languages(Object *o, void **out) {
    (void)o;
    if (!out) return POINTER;
    *out = NULL;
    u16 name[7];
    u32 size = 7, count;
    if (!GetUserPreferredUILanguages(8, &count, name, &size) || count != 1) return NOT_IMPL;
    return preference_view(name, out);
}
static u32 __stdcall pref_calendar(Object *o, void **out) {
    (void)o;
    if (!out) return POINTER;
    *out = NULL;
    u16 calendar[2];
    if (!GetLocaleInfoEx(NULL, 0x20001009, calendar, 2) || calendar[0] != 1) return NOT_IMPL;
    return preference_view(L"GregorianCalendar", out);
}
static u32 __stdcall pref_clock(Object *o, void **out) {
    (void)o;
    if (!out) return POINTER;
    *out = NULL;
    u16 pattern[32];
    if (!GetLocaleInfoEx(NULL, 0x1003, pattern, 32)) return NOT_IMPL;
    return preference_view(pattern[0] == 'H' ? L"24HourClock" : L"12HourClock", out);
}
static u32 __stdcall pref_currency(Object *o, void **out) {
    (void)o;
    if (!out) return POINTER;
    *out = NULL;
    u16 currency[4];
    if (GetLocaleInfoEx(NULL, 0x15, currency, 4) != 4) return NOT_IMPL;
    return preference_view(currency, out);
}
static u32 __stdcall pref_region(Object *o, void **out) {
    (void)o;
    if (!out) return POINTER;
    *out = NULL;
    // A language preference does not establish a geographic location.
    u16 name[4];
    u32 bytes = sizeof name;
    if (RegGetValueW(0x80000001u, L"Control Panel\\International\\Geo", L"Name",
                     2, NULL, name, &bytes) || (bytes != 6 && bytes != 8)) return 0;
    u32 n = bytes / 2 - 1;
    if (name[n]) return 0;
    for (u32 i = 0; i < n; ++i)
        if (n == 2 ? name[i] < 'A' || name[i] > 'Z' : name[i] < '0' || name[i] > '9') return 0;
    return WindowsCreateString(name, n, out);
}
static u32 __stdcall pref_week(Object *o, u32 *out) {
    (void)o;
    if (!out) return POINTER;
    u16 first[2];
    if (!GetLocaleInfoEx(NULL, 0x2000100c, first, 2)) return NOT_IMPL;
    *out = (first[0] + 1) % 7; // NLS starts on Monday, WinRT on Sunday.
    return 0;
}
