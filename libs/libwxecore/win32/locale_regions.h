// SPDX-License-Identifier: MIT
// Regional formats beside the US defaults in nls.c. Numbers are strings
// too, so one row per LCTYPE serves both query forms.
typedef struct { u16 field; const u16 *de, *gb; } RegionField;
static const RegionField region_fields[] = {
    {0x02, L"Deutsch (Deutschland)", L"English (United Kingdom)"},
    {0x72, L"German (Germany)", L"English (United Kingdom)"},
    {0x73, L"Deutsch (Deutschland)", L"English (United Kingdom)"},
    {0x03, L"DEU", L"ENG"},
    {0x04, L"Deutsch", L"English"},
    {0x6f, L"Deutsch", L"English"},
    {0x1001, L"German", L"English"},
    {0x05, L"49", L"44"},
    {0x0a, L"49", L"44"},
    {0x06, L"Deutschland", L"United Kingdom"},
    {0x08, L"Deutschland", L"United Kingdom"},
    {0x1002, L"Germany", L"United Kingdom"},
    {0x07, L"DEU", L"GBR"},
    {0x68, L"DEU", L"GBR"},
    {0x67, L"deu", L"eng"},
    {0x0b, L"850", L"850"},
    {0x1004, L"1252", L"1252"},
    {0x1011, L"10000", L"10000"},
    {0x0c, L";", L","},      // list
    {0x0d, L"0", L"0"},      // metric
    {0x0e, L",", L"."},      // decimal
    {0x0f, L".", L","},      // thousands
    {0x10, L"3;0", L"3;0"},
    {0x11, L"2", L"2"},
    {0x12, L"1", L"1"},
    {0x13, L"0123456789", L"0123456789"},
    {0x1010, L"1", L"1"},
    {0x14, L"\x20ac", L"\xa3"},
    {0x15, L"EUR", L"GBP"},
    {0x1007, L"Euro", L"British Pound"},
    {0x1008, L"Euro", L"British Pound"},
    {0x16, L",", L"."},      // monetary decimal
    {0x17, L".", L","},
    {0x18, L"3;0", L"3;0"},
    {0x19, L"2", L"2"},
    {0x1a, L"2", L"2"},
    {0x1b, L"3", L"0"},      // 1,10 EUR and GBP 1.10
    {0x1c, L"8", L"1"},
    {0x1d, L".", L"/"},
    {0x1e, L":", L":"},
    {0x21, L"1", L"1"},      // day, month, year
    {0x23, L"1", L"1"},      // 24 hours
    {0x24, L"1", L"1"},
    {0x26, L"1", L"1"},
    {0x27, L"1", L"1"},
    {0x28, L"", L"AM"},
    {0x29, L"", L"PM"},
    {0x50, L"", L""},
    {0x51, L"-", L"-"},
    {0x54, L"0", L"1"},
    {0x55, L"1", L"0"},
    {0x56, L"0", L"1"},
    {0x57, L"1", L"0"},
    {0x100c, L"0", L"0"},    // Monday
    {0x100d, L"2", L"0"},
};
static const u16 *region_text(u32 id, u32 field) {
    int german = (id & 0x3ff) == 7;
    if (!german && id != 0x809) return NULL;
    for (unsigned i = 0; i < sizeof region_fields / sizeof *region_fields; ++i)
        if (region_fields[i].field == field) return german ? region_fields[i].de : region_fields[i].gb;
    return NULL;
}
