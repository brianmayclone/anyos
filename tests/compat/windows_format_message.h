// SPDX-License-Identifier: MIT
// Same argument-array, va_list and PE message resource tests on both ABIs.
#pragma once
static int test_format_message(uintptr_t loaded) {
#ifdef _WIN64
    uintptr_t module = GetModuleHandleA("kernel32.dll");
    typedef unsigned (*Format)(unsigned, const void *, unsigned, unsigned, void *, unsigned,
                               const uintptr_t *);
    Format FormatMessageA = GetProcAddress(module, "FormatMessageA");
    Format FormatMessageW = GetProcAddress(module, "FormatMessageW");
    if (!FormatMessageA || !FormatMessageW || loaded <= UINT32_MAX)
        return 0;
#endif
    uint16_t *text = 0, line[48];
    uintptr_t args[] = {42, (uintptr_t)L"ok"}, va = (uintptr_t)args;
    if (FormatMessageW(0x1300, 0, 5, 0x409, &text, 0, 0) != 19 || !text ||
        text[0] != 'A' || text[18] != '\n' || text[19] || LocalFree(text) ||
        FormatMessageW(0x1000, 0, 5, 0, line, 19, 0) || GetLastError() != 122 ||
        FormatMessageW(0x1000, 0, 0xdead, 0, line, 48, 0) || GetLastError() != 317)
        return 0;
    // A caller reporting a failed lookup must be able to describe 317 itself.
    if (!FormatMessageW(0x1000, 0, GetLastError(), 0, line, 48, 0) ||
        FormatMessageW(0x1000, 0, 1, 0, line, 48, 0) != 21 ||
        line[0] != 'I' || line[19] != '\r' || line[20] != '\n' || line[21])
        return 0;
    if (FormatMessageW(0x2400, L"%1!04X! %2%%%n%0end", 0, 0, line, 48, args) != 10 ||
        line[0] != '0' || line[3] != 'A' || line[5] != 'o' || line[7] != '%' ||
        line[9] != '\n' || line[10] || FormatMessageW(0x400, L"%2", 0, 0, line, 48, &va) != 2 ||
        line[0] != 'o' || line[1] != 'k' || line[2])
        return 0;
    if (FormatMessageW(0x2400, L"%2!ls! %1!8.8x!", 0, 0, line, 48, args) != 11 ||
        line[1] != 'k' || line[3] != '0' || line[9] != '2' || line[10] != 'a' || line[11])
        return 0;
    char *ansi = 0, small[8];
    uintptr_t values[] = {(uintptr_t)"\xc3\xa4", 10};
    small[5] = '!';
    if (FormatMessageA(0x1300, 0, 5, 0, &ansi, 0, 0) != 19 || !ansi ||
        ansi[0] != 'A' || ansi[18] != '\n' || ansi[19] || LocalFree(ansi) ||
        FormatMessageA(0x2400, "%1%2!02X!", 0, 0, small, 4, values) || GetLastError() != 122 ||
        FormatMessageA(0x2400, "%1%2!02X!", 0, 0, small, 5, values) != 4 ||
        (unsigned char)small[0] != 0xc3 || (unsigned char)small[1] != 0xa4 || small[2] != '0' ||
        small[3] != 'A' || small[4] || small[5] != '!' ||
        FormatMessageA(0x800, (void *)loaded, 42, 0, small, 8, 0) != 3 ||
        small[0] != 'A' || small[1] != 'B' || small[2] != 'C' || small[3])
        return 0;
    return FormatMessageW(0x800, (void *)loaded, 42, 0, line, 48, 0) == 3 &&
           line[0] == 'A' && line[1] == 'B' && line[2] == 'C' && !line[3];
}
