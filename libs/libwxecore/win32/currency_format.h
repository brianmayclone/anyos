// SPDX-License-Identifier: MIT
// GetCurrencyFormat: the amount as GetNumberFormat writes it, with the sign
// and the symbol where the region puts them.
#pragma once
typedef struct {
    u32 digits, leading_zero, grouping;
    const u16 *decimal, *thousand;
    u32 negative, positive;
    const u16 *symbol;
} CurrencyFormat; // CURRENCYFMT
static int currency_text(u32 id, u32 flags, const u16 *value, const CurrencyFormat *format, u16 *out, int room) {
    // LOCALE_IPOSCURR and LOCALE_INEGCURR: n is the amount, $ the symbol.
    static const char *const above[] = {"$n", "n$", "$ n", "n $"};
    static const char *const below[] = {"($n)", "-$n", "$-n", "$n-", "(n$)", "-n$", "n-$", "n$-",
                                        "-n $", "-$ n", "n $-", "$ n-", "$ -n", "n- $", "($ n)", "(n $)"};
    u16 decimal[8], thousand[8], symbol[16], amount[300];
    CurrencyFormat own;
    if (!value || room < 0 || (room && !out) || (format && flags)) return SetLastError(87), 0;
    if (!format) {
        if (!locale_info(id, 0x16, decimal, 8) || !locale_info(id, 0x17, thousand, 8) || !locale_info(id, 0x14, symbol, 16)) return 0;
        own = (CurrencyFormat){locale_number(id, 0x19), locale_number(id, 0x12), locale_grouping(id),
                               decimal, thousand, locale_number(id, 0x1c), locale_number(id, 0x1b), symbol};
        format = &own;
    }
    if (format->negative > 15 || format->positive > 3 || !format->symbol) return SetLastError(87), 0;
    const NumberFormat plain = {format->digits, format->leading_zero, format->grouping, format->decimal, format->thousand, 1};
    if (!number_text(id, 0, value, &plain, amount, 300)) return 0;
    const int minus = amount[0] == '-'; // an amount that rounds to zero has none
    NumberText t = {out, 0, room};
    for (const char *p = minus ? below[format->negative] : above[format->positive]; *p; ++p) {
        if (*p == 'n') number_put(&t, amount + minus);
        else if (*p == '$') number_put(&t, format->symbol);
        else number_char(&t, (u16)*p);
    }
    if (t.used < room) out[t.used] = 0;
    else if (room) return SetLastError(122), 0;
    return t.used + 1;
}
int WIN(GetCurrencyFormatW, 24)
GetCurrencyFormatW(u32 id, u32 flags, const u16 *value, const CurrencyFormat *format, u16 *out, int room) {
    return currency_text(id, flags, value, format, out, room);
}
int WIN(GetCurrencyFormatEx, 24)
GetCurrencyFormatEx(const u16 *name, u32 flags, const u16 *value, const CurrencyFormat *format, u16 *out, int room) {
    const u32 id = LocaleNameToLCID(name, 0x08000000);
    return id ? currency_text(id, flags, value, format, out, room) : 0;
}
// The groups with a script that the fonts of the system have: Western and
// Central Europe, Baltic, Greek, Cyrillic, Turkic and Vietnamese.
int WIN(IsValidLanguageGroup, 8) IsValidLanguageGroup(u32 group, u32 flags) {
    return (flags == 1 || flags == 2) && ((group >= 1 && group <= 6) || group == 14);
}
