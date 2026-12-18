// SPDX-License-Identifier: MIT
#include <stddef.h>
// Both Windows ABIs use nine 32-bit fields for struct tm.
__declspec(dllimport) size_t wcsftime(uint16_t *, size_t, const uint16_t *, const int *);

static int time_matches(const int *tm, const uint16_t *fmt, const uint16_t *expected) {
    uint16_t buf[96];
    size_t n = wcsftime(buf, 96, fmt, tm);
    if (!n || n >= 96 || buf[n])
        return 0;
    for (size_t i = 0; i < n; ++i)
        if (!expected[i] || buf[i] != expected[i])
            return 0;
    return !expected[n];
}

static int test_wcsftime(void) {
    static const int leap[] = {5, 6, 0, 29, 1, 124, 4, 59, 0};
    static const int first[] = {59, 58, 23, 1, 0, 121, 5, 0, 0};
    static const int last[] = {0, 0, 12, 31, 11, 118, 1, 364, 0};
    static const int invalid[] = {0, 0, 24, 1, 0, 125, 3, 0, 0};
    uint16_t buf[6];
    buf[5] = 0xabab;
    if (wcsftime(buf, 5, L"%Y", leap) != 4 || buf[4] || buf[5] != 0xabab)
        return 0;
    buf[4] = 0xcdcd;
    if (wcsftime(buf, 4, L"%Y", leap) || buf[0] || buf[4] != 0xcdcd ||
        wcsftime(buf, 6, L"%H", invalid) || wcsftime(buf, 6, L"%", leap))
        return 0;
    return time_matches(leap, L"%F %T %j %a %b %#m %% \u2603", L"2024-02-29 00:06:05 060 Thu Feb 2 % \u2603") &&
           time_matches(first, L"%G-W%V-%u %r", L"2020-W53-5 11:58:59 PM") &&
           time_matches(last, L"%G-W%V-%u %z %Z", L"2019-W01-1 +0000 UTC") &&
           time_matches(leap, L"%#x %I %p", L"Thursday, February 29, 2024 12 AM");
}
