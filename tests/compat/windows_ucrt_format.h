// SPDX-License-Identifier: MIT
// Win64 uses 32-bit long, 64-bit pointers and one eight-byte slot even
// for narrower printf arguments. Upper bits of narrow integers are unused.
#pragma once
IMPORT int *_errno(void);
IMPORT void *__acrt_iob_func(unsigned);
IMPORT int _get_stream_buffer_pointers(void *, char ***, char ***, int **);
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

IMPORT int __stdio_common_vfwprintf(uint64_t, void *, const Unit *, void *, const uintptr_t *);
IMPORT Unit fputwc(Unit, void *);
IMPORT int _wsopen_s(int *, const Unit *, int, int, int);
IMPORT int _read(int, void *, unsigned);
IMPORT int _write(int, const void *, unsigned);
IMPORT int _close(int);
IMPORT int64_t _lseeki64(int, int64_t, int);
IMPORT int getc(void *);
IMPORT char *fgets(char *, int, void *);
IMPORT int fgetc(void *);
IMPORT int ungetc(int, void *);
IMPORT int ftell(void *);
IMPORT int fseek(void *, int, int);
IMPORT int feof(void *);
IMPORT int _wfopen_s(void **, const Unit *, const Unit *);
IMPORT int fclose(void *);
IMPORT int fflush(void *);
IMPORT size_t fread(void *, size_t, size_t, void *);
IMPORT size_t fwrite(const void *, size_t, size_t, void *);
IMPORT int __stdio_common_vfprintf(uint64_t, void *, const char *, void *, const uintptr_t *);
IMPORT int DeleteFileW(const Unit *);

static int test_ucrt_format(void) {
    const Unit *file = L"wxe-ucrt-file.tmp";
    void *stream = (void *)1;
    const uintptr_t number[] = {42};
    char bytes[8];
    if (_wfopen_s(&stream, file, L"invalid") != 22 || stream ||
        _wfopen_s(&stream, file, L"wt") || !stream ||
        fwrite("xy", 1, 2, stream) != 2 ||
        __stdio_common_vfprintf(0, stream, "%d\n", NULL, number) != 3 ||
        fflush(stream) || fclose(stream))
        return 250;
    if (_wfopen_s(&stream, file, L"rt") || !stream ||
        fgets(bytes, 2, stream) != bytes || bytes[0] != 'x' || bytes[1] ||
        getc(stream) != 'y' || fgets(bytes, sizeof bytes, stream) != bytes ||
        bytes[0] != '4' || bytes[1] != '2' || bytes[2] != '\n' || bytes[3] ||
        fgets(bytes, sizeof bytes, stream) || !feof(stream) || fclose(stream))
        return 251;
    if (_wfopen_s(&stream, file, L"rb") || !stream ||
        fgetc(stream) != 'x' || ungetc('Q', stream) != 'Q' || ftell(stream) != 0 ||
        fgetc(stream) != 'Q' || fseek(stream, 0, 0) ||
        fread(bytes, 1, sizeof bytes, stream) != 6 || fgetc(stream) != -1 || !feof(stream) ||
        ungetc('!', stream) != '!' || feof(stream) || fgetc(stream) != '!' || fclose(stream) ||
        bytes[0] != 'x' || bytes[1] != 'y' || bytes[2] != '4' ||
        bytes[3] != '2' || bytes[4] != '\r' || bytes[5] != '\n' ||
        !DeleteFileW(file))
        return 251;
    if (_wfopen_s(&stream, file, L"wb") || !stream ||
        fputwc(0x20ac, stream) != 0x20ac ||
        __stdio_common_vfwprintf(0, stream, L"%d", NULL, number) != 2 || fclose(stream) ||
        _wfopen_s(&stream, file, L"rb") || !stream ||
        fread(bytes, 1, sizeof bytes, stream) != 6 || fclose(stream) ||
        (unsigned char)bytes[0] != 0xac || bytes[1] != 0x20 || bytes[2] != '4' ||
        bytes[3] || bytes[4] != '2' || bytes[5] || !DeleteFileW(file))
        return 252;
    int fd = 0;
    if (_wsopen_s(&fd, file, 0x8303, 0x40, 0x180) != 22 || fd != -1 ||
        _wsopen_s(&fd, file, 0x8301, 0x30, 0x180) || fd < 3 ||
        _write(fd, "abcd", 4) != 4 || _close(fd))
        return 253;
    if (_wsopen_s(&fd, file, 0x8000, 0x30, 0) || fd < 3 ||
        _lseeki64(fd, -3, 2) != 1 || _read(fd, bytes, 8) != 3 ||
        bytes[0] != 'b' || bytes[1] != 'c' || bytes[2] != 'd' ||
        _read(fd, bytes, 8) != 0 || _close(fd) || !DeleteFileW(file))
        return 254;
    char **base = NULL, **ptr = NULL;
    int *count = NULL;
    for (unsigned i = 0; i < 3; ++i) {
        void *s = __acrt_iob_func(i);
        char **old_base = base, **old_ptr = ptr;
        int *old_count = count;
        if (!s || _get_stream_buffer_pointers(s, &base, &ptr, &count) ||
            !base || !ptr || !count || base == ptr || *base || *ptr || *count ||
            base == old_base || ptr == old_ptr || count == old_count ||
            _get_stream_buffer_pointers(s, NULL, NULL, NULL))
            return 247;
        int *again = NULL;
        *count = 7;
        if (_get_stream_buffer_pointers(s, NULL, NULL, &again) || again != count || *again != 7)
            return 248;
        *count = 0;
    }
    *_errno() = 0;
    if (_get_stream_buffer_pointers(NULL, NULL, NULL, NULL) != 22 || *_errno() != 22)
        return 249;
    *_errno() = 0;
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
    // 2.5, 999.5, 1e-4, 1e-5, zero, 12.5, -2.5, 1e120 as binary64.
    static const uintptr_t numbers[] = {
        0x4004000000000000, 0x408f3c0000000000, 0x3f1a36e2eb1c432d, 0x3ee4f8b588e368f1,
        0x0000000000000000, 0x4029000000000000, 0xc004000000000000, 0x58d8c8dac6a0342a
    };
    static const Unit printed[] = L"2.5 1E+03 0.0001 1e-05 0.00 1.25e+01 -002.5 1E+120";
    if (__stdio_common_vswprintf_s(4, buf, 80, L"%g %.3G %g %g %#.3g %.2e %06g %G", NULL,
                                   numbers) != sizeof(printed) / 2 - 1 ||
        wcsncmp(buf, printed, 80))
        return 623;
    uint32_t binary32 = 0;
    uint64_t binary64 = 0;
    const uintptr_t floats[] = {(uintptr_t)&binary32, (uintptr_t)&binary64};
    if (__stdio_common_vsscanf(0, "16.0 -2.5e9", 9, "%f %lf", NULL, floats) != 2 ||
        binary32 != 0x41800000u || binary64 != 0xc004000000000000ULL ||
        __stdio_common_vswscanf(0, L"3.5 2e2 8.25", SIZE_MAX, L"%*g %E %3lf", NULL, floats) != 2 ||
        binary32 != 0x43480000u || binary64 != 0x4020666666666666ULL ||
        __stdio_common_vsscanf(0, "inf", 2, "%f", NULL, floats) != 0)
        return 627;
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
