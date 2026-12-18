// SPDX-License-Identifier: MIT
// Win64 uses 32-bit long, 64-bit pointers and one eight-byte slot even
// for narrower printf arguments. Upper bits of narrow integers are unused.
#pragma once
IMPORT int *_errno(void);
IMPORT long wcstol(const Unit *, Unit **, int);
IMPORT int64_t wcstoll(const Unit *, Unit **, int);
IMPORT uint64_t strtoull(const char *, char **, int);
IMPORT int _itow_s(int, Unit *, size_t, int);
IMPORT char *strchr(const char *, int);
IMPORT int __stdio_common_vswprintf_s(uint64_t, Unit *, size_t, const Unit *, void *, const uintptr_t *);
IMPORT int __stdio_common_vsnwprintf_s(uint64_t, Unit *, size_t, size_t, const Unit *, void *, const uintptr_t *);
IMPORT int __stdio_common_vsnprintf_s(uint64_t, char *, size_t, size_t, const char *, void *, const uintptr_t *);
IMPORT int __stdio_common_vswscanf(uint64_t, const Unit *, size_t, const Unit *, void *, const uintptr_t *);
IMPORT int __stdio_common_vsscanf(uint64_t, const char *, size_t, const char *, void *, const uintptr_t *);

static int test_ucrt_format(void) {
    Unit *end, buf[80];
    char *tail, narrow[10];
    const Unit *empty = L"-X";
    const char *path = "one:two";
    if (wcstol(L" +0x2a!", &end, 0) != 42 || *end != '!' ||
        wcstol(empty, &end, 10) || end != empty ||
        wcstol(L"-2147483649x", &end, 10) != INT32_MIN || *end != 'x' || *_errno() != 34 ||
        wcstoll(L"-9223372036854775808", &end, 10) != INT64_MIN || *end ||
        strtoull("ffffffffffffffff.", &tail, 16) != UINT64_MAX || *tail != '.' ||
        strchr(path, ':') != path + 3 || strchr(path, 0) != path + 7 || strchr(path, '/'))
        return 243;
    if (_itow_s(INT32_MIN, buf, 80, 10) || wcsncmp(buf, L"-2147483648", 12) ||
        _itow_s(-1, buf, 9, 16) || wcsncmp(buf, L"ffffffff", 9) ||
        _itow_s(10, buf, 2, 10) != 34 || *buf)
        return 244;
    static const uintptr_t args[] = {(uintptr_t)L"abc", 0xaaaabbbb0000002a, 0x123456789ULL,
                                     0x4004000000000000, 0x123456789ULL, 0x123456789ULL};
    static const Unit expected[] = L"abc 42 123456789 2.50 0000000123456789 4886718345";
    if (__stdio_common_vswprintf_s(4, buf, 80, L"%s %u %I64x %.2f %p %zu", NULL, args) !=
            sizeof(expected) / 2 - 1 || wcsncmp(buf, expected, 80) ||
        __stdio_common_vsnwprintf_s(4, buf, 3, SIZE_MAX, L"%s", NULL, args) != -1 ||
        wcsncmp(buf, L"ab", 3) ||
        __stdio_common_vsnwprintf_s(4, buf, 3, UINT32_MAX, L"%s", NULL, args) != -1 ||
        *buf || *_errno() != 34 ||
        __stdio_common_vsnprintf_s(0, narrow, 10, SIZE_MAX, "%02u", NULL, args + 1) != 2 ||
        narrow[0] != '4' || narrow[1] != '2' || narrow[2])
        return 245;
    unsigned major = 0, minor = 0;
    uint64_t build = 0;
    const uintptr_t versions[] = {(uintptr_t)&major, (uintptr_t)&minor, (uintptr_t)&build,
                                  (uintptr_t)buf, 4};
    if (__stdio_common_vswscanf(3, L"16.2.4294967297:abc", SIZE_MAX, L"%u.%u.%I64u:%3[a-z]",
                                NULL, versions) != 4 ||
        major != 16 || minor != 2 || build != 4294967297ULL || wcsncmp(buf, L"abc", 4) ||
        __stdio_common_vswscanf(3, L"abcd", 4, L"%s", NULL, versions + 3) || *buf ||
        __stdio_common_vsscanf(0, "0xABC", 4, "%i", NULL, versions) != 1 || major != 0xab)
        return 246;
    return 0;
}
