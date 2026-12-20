// Verify the same locale and version data exposed on both Windows ABIs.
IMPORT uint64_t VerSetConditionMask(uint64_t, unsigned, unsigned char);
IMPORT int VerifyVersionInfoA(const unsigned *, unsigned, uint64_t);
IMPORT int VerifyVersionInfoW(const unsigned *, unsigned, uint64_t);
IMPORT int GetUserDefaultLocaleName(Unit *, int);
IMPORT unsigned LocaleNameToLCID(const Unit *, unsigned);
IMPORT int LCIDToLocaleName(unsigned, Unit *, int, unsigned);
IMPORT int GetUserPreferredUILanguages(unsigned, unsigned *, Unit *, unsigned *);
IMPORT int GetStringTypeA(unsigned, unsigned, const char *, int, Unit *);
IMPORT int GetStringTypeExA(unsigned, unsigned, const char *, int, Unit *);
IMPORT int GetStringTypeW(unsigned, const Unit *, int, Unit *);
IMPORT int GetLocaleInfoEx(const Unit *, unsigned, Unit *, int);
IMPORT int LCMapStringEx(const Unit *, unsigned, const Unit *, int, Unit *, int,
                         const void *, void *, intptr_t);
IMPORT int IdnToAscii(unsigned, const Unit *, int, Unit *, int);
IMPORT int IdnToUnicode(unsigned, const Unit *, int, Unit *, int);

IMPORT int GetUserGeoID(unsigned);
IMPORT int IsValidLocale(unsigned, unsigned);
IMPORT int ResolveLocaleName(const Unit *, Unit *, int);
IMPORT int EnumSystemLocalesW(int (*)(Unit *), unsigned);
IMPORT int EnumSystemLocalesEx(int (*)(Unit *, unsigned, intptr_t), unsigned, intptr_t, void *);

static unsigned locale_calls;
static int first_locale(Unit *name) {
    if (*name && !name[8]) ++locale_calls;
    return 0;
}
static int count_locale(Unit *name, unsigned flags, intptr_t param) {
    unsigned *count = (unsigned *)param;
    if (*name && !name[2] && (flags & 16)) ++*count;
    return *count < 3;
}

#ifdef _WIN64
IMPORT int GetThreadPreferredUILanguages(unsigned, unsigned *, Unit *, unsigned *);
IMPORT int SetThreadPreferredUILanguages(unsigned, const Unit *, unsigned *);
static unsigned mui_worker(void *arg) {
    (void)arg;
    unsigned count = 0, cap = 0;
    return !GetThreadPreferredUILanguages(0x48, &count, NULL, &cap) || count ||
           !SetThreadPreferredUILanguages(4, L"0409\0", &count) || count != 1;
}
static void test_thread_languages(void) {
    Unit out[32];
    unsigned count = 0, cap = 0, code, id;
    if (!SetThreadPreferredUILanguages(8, L"de-DE\0fr-FR\0de-DE\0", &count) || count != 2 ||
        !GetThreadPreferredUILanguages(0x44, &count, NULL, &cap) || count != 2 || cap != 11)
        ExitProcess(233);
    // Combined system and user fallback returns variable-length neutral
    // language names. The buffer must include the final extra NUL.
    unsigned need = 0;
    if (GetThreadPreferredUILanguages(0x18, &count, NULL, &need) ||
        GetThreadPreferredUILanguages(0x78, &count, NULL, &need) ||
        !GetThreadPreferredUILanguages(0x38, &count, NULL, &need) || count != 6 || need != 28)
        ExitProcess(2361);
    out[0] = 'X';
    --need;
    if (GetThreadPreferredUILanguages(0x38, &count, out, &need) || need != 28 || out[0] != 'X' ||
        !GetThreadPreferredUILanguages(0x38, &count, out, &need))
        ExitProcess(2362);
    for (unsigned i = 0; i < need; i++)
        if (out[i] != L"de-DE\0de\0fr-FR\0fr\0en-US\0en\0"[i]) ExitProcess(2363);
    need = 32;
    if (!GetThreadPreferredUILanguages(0x34, &count, out, &need) || count != 6 || need != 31 ||
        out[6] != '0' || out[8] != '7' || out[28] != '9' || out[29] || out[30])
        ExitProcess(2364);
    uintptr_t thread = CreateThread(NULL, 0, mui_worker, NULL, 0, &id);
    if (!thread || WaitForSingleObject(thread, 5000) || !GetExitCodeThread(thread, &code) ||
        code || !CloseHandle(thread)) ExitProcess(234);
    if (!GetThreadPreferredUILanguages(0x44, &count, out, &cap) || count != 2 ||
        out[3] != '7' || out[8] != 'C' || out[9] || out[10] ||
        GetThreadPreferredUILanguages(0x48, &count, out, &cap) || cap != 13 ||
        !GetThreadPreferredUILanguages(0x48, &count, out, &cap) || out[0] != 'd' ||
        out[6] != 'f' || out[12] || !SetThreadPreferredUILanguages(0, NULL, &count) || count ||
        !GetThreadPreferredUILanguages(0x48, &count, out, &cap) || count || out[0] || out[1])
        ExitProcess(235);
}
#endif

// Run in a disposable WXE profile. Never overwrite an existing preference.
static void test_ui_preference(void) {
    TestKey user = (TestKey)(int32_t)0x80000001u, desktop;
    unsigned count = 0, size = 6;
    Unit language[6];
    if (RegCreateKeyExW(user, L"Control Panel\\Desktop", 0, NULL, 0, 3, NULL, &desktop, NULL) ||
        RegGetValueW(desktop, NULL, L"PreferredUILanguages", 0, NULL, NULL, NULL) != 2 ||
        RegSetValueExW(desktop, L"PreferredUILanguages", 0, 7, L"de-DE\0", 14))
        ExitProcess(231);
    int ok = GetUserPreferredUILanguages(4, &count, language, &size) && count == 1 && size == 6 &&
        language[0] == '0' && language[1] == '4' && language[2] == '0' &&
        language[3] == '7' && !language[4] && !language[5];
    if (RegDeleteValueW(desktop, L"PreferredUILanguages") || RegCloseKey(desktop) || !ok)
        ExitProcess(232);
}

IMPORT const Unit *CharNextW(const Unit *);
IMPORT const Unit *CharPrevW(const Unit *, const Unit *);
IMPORT const char *CharNextA(const char *);
IMPORT const char *CharPrevA(const char *, const char *);
IMPORT const char *CharNextExA(uint16_t, const char *, unsigned);
IMPORT const char *CharPrevExA(uint16_t, const char *, const char *, unsigned);

static void test_traversal(void) {
    const Unit *w = L"a\u0301\u0302\U0001f308";
    const char *a = "A\xc3\xa4\xf0\x9f\x8c\x88";
    const char *bad = "\xf0\x9f";
    if (CharNextW(w) != w + 3 || CharNextW(w + 3) != w + 5 || CharNextW(w + 5) != w + 5 ||
        CharPrevW(w, w + 5) != w + 3 || CharPrevW(w, w + 3) != w || CharPrevW(w, w) != w ||
        CharNextA(a) != a + 1 || CharPrevA(a, a + 1) != a || CharPrevA(a, a) != a ||
        CharNextExA(65001, a + 1, 0) != a + 3 || CharPrevExA(65001, a, a + 7, 0) != a + 3 ||
        CharNextExA(1252, a + 1, 0) != a + 2 || CharPrevExA(1252, a, a + 7, 0) != a + 6 ||
        CharNextExA(65001, bad, 0) != bad + 1 || CharNextExA(65001, bad + 2, 0) != bad + 2)
        ExitProcess(239);
}

static void test_locale(void) {
    test_traversal();
    test_ui_preference();
#ifdef _WIN64
    test_thread_languages();
#endif
    Unit units[40], decoded[40];
    unsigned count = 0, size = 0, number;
    if (GetUserGeoID(99) != -1 || GetLastError() != 87 || !IsValidLocale(0x407, 1) ||
        ResolveLocaleName(L"de", units, 6) != 6 || LocaleNameToLCID(units, 0) != 0x407 ||
        !EnumSystemLocalesW(first_locale, 2) || locale_calls != 1 ||
        EnumSystemLocalesW(first_locale, 3) || GetLastError() != 1004 ||
        !EnumSystemLocalesEx(count_locale, 16, (intptr_t)&count, NULL) || count != 3)
        ExitProcess(208);
    if (GetUserDefaultLocaleName(units, 6) != 6 || LocaleNameToLCID(units, 0) != 0x409 ||
        LCIDToLocaleName(0x407, units, 6, 0) != 6 || LocaleNameToLCID(units, 0) != 0x407 ||
        !GetUserPreferredUILanguages(8, &count, NULL, &size) || count != 1 || size != 7 ||
        !GetUserPreferredUILanguages(8, &count, units, &size) || units[5] || units[6] ||
        GetLocaleInfoEx(L"de-DE", 0x20000001, (Unit *)&number, 2) != 2 || number != 0x407)
        ExitProcess(198);
    number = ~0u;
    if (GetLocaleInfoEx(L"en-US", 0x20000070, NULL, 0) != 2 ||
        GetLocaleInfoEx(L"en-US", 0x20000070, (Unit *)&number, 1) || GetLastError() != 122 ||
        number != ~0u || GetLocaleInfoEx(L"en-US", 0x20000070, (Unit *)&number, 2) != 2 || number ||
        GetLocaleInfoEx(L"de-DE", 0x70, units, 2) != 2 || units[0] != '0' || units[1] ||
        GetLocaleInfoEx(L"ja-JP", 0x20000070, (Unit *)&number, 2) != 2 || number != 2 ||
        GetLocaleInfoEx(L"zh-TW", 0x70, units, 2) != 2 || units[0] != '2' || units[1] ||
        GetLocaleInfoEx(L"zz-ZZ", 0x70, units, 2) || GetLastError() != 87)
        ExitProcess(3170);
    static const struct { const Unit *locale; unsigned field; const Unit *value; } patterns[] = {
        {L"en-US", 0x79, L"h:mm tt"}, {L"en-GB", 0x79, L"HH:mm"},
        {L"de-DE", 0x1003, L"HH:mm:ss"}, {L"de-DE", 0x1f, L"dd.MM.yyyy"},
        {L"en-GB", 0x20, L"dd MMMM yyyy"}, {L"en-US", 0x1006, L"MMMM yyyy"},
        {L"de-DE", 0x78, L"d. MMMM"}, {L"en-US", 0x2a, L"Monday"},
        {L"de-DE", 0x37, L"So"}, {L"en-US", 0x60, L"Mo"},
        {L"de-DE", 0x3a, L"März"}, {L"en-GB", 0x4f, L"Dec"},
        {L"en-US", 0x100e, L""}, {L"de-DE", 0x100f, L""},
    };
    for (unsigned i = 0; i < sizeof patterns / sizeof *patterns; ++i) {
        const Unit *locale = patterns[i].locale, *expected = patterns[i].value;
        unsigned field = patterns[i].field;
        int n = 1;
        while (expected[n - 1]) ++n;
        if (GetLocaleInfoEx(locale, field, NULL, 0) != n ||
            (n > 1 && (GetLocaleInfoEx(locale, field, units, n - 1) || GetLastError() != 122)) ||
            GetLocaleInfoEx(locale, field, units, n) != n)
            ExitProcess(3180 + i);
        for (int j = 0; j < n; ++j) if (units[j] != expected[j]) ExitProcess(3200 + i);
    }
    units[4] = 0xcafe;
    if (!GetStringTypeA(0x407, 1, "A3 \xdf", 4, units) || !(units[0] & 1) || !(units[1] & 4) ||
        !(units[2] & 8) || !(units[3] & 2) || units[4] != 0xcafe ||
        !GetStringTypeExA(0x409, 1, "a", -1, units) || !(units[1] & 32) ||
        GetStringTypeA(0x407, 1, "a", 0, units) || GetLastError() != 87 ||
        GetStringTypeExA(0x407, 0, "a", 1, units) || GetLastError() != 1004)
        ExitProcess(199);
    if (!GetStringTypeW(1, L"A3 ß", -1, units) || !(units[0] & 1) || !(units[1] & 4) ||
        !(units[2] & 8) || !(units[3] & 2) ||
        GetStringTypeW(2, L"A", 1, units) || GetLastError() != 1004 ||
        LCMapStringEx(L"tr-TR", 0x01000200, L"i", 1, units, 1, NULL, NULL, 0) != 1 ||
        units[0] != 0x130 || LCMapStringEx(NULL, 0x100, L"AB", 2, units, 1, NULL, NULL, 0) ||
        GetLastError() != 122)
        ExitProcess(199);
    if (IdnToAscii(2, L"bücher.example", -1, units, 40) != 22 ||
        IdnToUnicode(2, units, -1, decoded, 40) != 15 || decoded[1] != 0xfc ||
        IdnToAscii(2, L"a..b", -1, units, 40) || GetLastError() != 123)
        ExitProcess(200);

    unsigned ver[71];
    ver[0] = sizeof ver;
    uint64_t mask = VerSetConditionMask(VerSetConditionMask(0, 2, 3), 1, 3);
    if (!GetVersionExW(ver) || !VerifyVersionInfoW(ver, 3, mask))
        ExitProcess(201);
    void (*device)(uint64_t *, unsigned *, unsigned *) =
        GetProcAddress(LoadLibraryA("ntdll.dll"), "RtlGetDeviceFamilyInfoEnum");
    if (!device) ExitProcess(3500);
    uint64_t version = 0;
    unsigned family = 0, form = 0;
    device(&version, &family, &form);
    if (family != 3 || form != 3 || version != ((uint64_t)ver[1] << 48 |
            (uint64_t)ver[2] << 32 | (uint64_t)ver[3] << 16)) ExitProcess(3501);
    family = form = 0;
    device(NULL, &family, NULL);
    device(NULL, NULL, &form);
    device(NULL, NULL, NULL);
    if (family != 3 || form != 3) ExitProcess(3502);
    unsigned ansi[39];
    ansi[0] = sizeof ansi;
    if (!GetVersionExA(ansi) || !VerifyVersionInfoA(ansi, 3, mask))
        ExitProcess(201);
    ++ansi[1];
    if (VerifyVersionInfoA(ansi, 3, mask) || GetLastError() != 1150)
        ExitProcess(202);
    ansi[0] = 148;
    if (VerifyVersionInfoA(ansi, 3, mask) || GetLastError() != 87)
        ExitProcess(202);
    ++ver[1];
    if (VerifyVersionInfoW(ver, 3, mask) || GetLastError() != 1150 ||
        VerifyVersionInfoW(ver, 3, 0) || GetLastError() != 87)
        ExitProcess(202);
}
