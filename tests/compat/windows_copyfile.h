// SPDX-License-Identifier: MIT
// Same Win32 ABI test for PE32 and PE32+. Only use files we created.
#pragma once
#include <stdint.h>
#define COPY_API __declspec(dllimport) __stdcall
COPY_API int CopyFileW(const uint16_t *, const uint16_t *, int);
COPY_API unsigned GetTempPathW(unsigned, uint16_t *);
COPY_API unsigned GetTempFileNameW(const uint16_t *, const uint16_t *, unsigned, uint16_t *);
COPY_API uintptr_t CreateFileW(const uint16_t *, unsigned, unsigned, void *, unsigned, unsigned, uintptr_t);
COPY_API int WriteFile(uintptr_t, const void *, unsigned, unsigned *, void *);
COPY_API int ReadFile(uintptr_t, void *, unsigned, unsigned *, void *);
COPY_API int DeleteFileW(const uint16_t *);
COPY_API int CreateDirectoryW(const uint16_t *, const void *);
COPY_API int RemoveDirectoryW(const uint16_t *);
#undef COPY_API

enum { COPY_PAYLOAD_BYTES = 2 * 131072 + 23 };

// Distinguish adjacent 64 KiB blocks as well as positions inside them.
static unsigned char copy_pattern(unsigned offset) {
    return (unsigned char)(offset ^ (offset >> 8) ^ (offset >> 16));
}

#ifndef _M_IX86
static int storage_query(uintptr_t file) {
    int (*control)(uintptr_t, unsigned, void *, unsigned, void *, unsigned, unsigned *, void *) =
        GetProcAddress(GetModuleHandleA("kernel32.dll"), "DeviceIoControl");
    unsigned in[3] = {7, 0, 0}, out[4] = {0, 0, 42, 43}, n = 77;
    const unsigned query = 0x002d1400;
    if (!control || control(UINTPTR_MAX, query, in, 12, out, 12, &n, NULL) ||
        GetLastError() != 6 || n || control(file, query, in, 8, out, 12, &n, NULL) ||
        GetLastError() != 87 || control(file, query, in, 12, out, 7, &n, NULL) ||
        GetLastError() != 122 || n || out[0])
        return 0;
    if (!control(file, query, in, 12, out, 8, &n, NULL))
        return GetLastError() == 50 && !n && !out[0]; // unreported rotation rate
    if (n != 8 || out[0] != 12 || out[1] != 12 || out[2] != 42 ||
        !control(file, query, in, 12, out, 12, &n, NULL) || n != 12 ||
        out[0] != 12 || out[1] != 12 || out[2] > 1 || out[3] != 43)
        return 0;
    in[1] = 1; // PropertyExistsQuery
    return control(file, query, in, 12, NULL, 0, &n, NULL) && !n;
}

static int file_ids(const uint16_t *src, const uint16_t *dst) {
    int (*query)(uintptr_t,unsigned,void *,unsigned) =
        GetProcAddress(GetModuleHandleA("kernel32.dll"), "GetFileInformationByHandleEx");
    int (*legacy)(uintptr_t,void *) =
        GetProcAddress(GetModuleHandleA("kernel32.dll"), "GetFileInformationByHandle");
    uintptr_t a = CreateFileW(src, 0x80000000u, 1, 0, 3, 0, 0);
    uintptr_t b = CreateFileW(src, 0x80000000u, 1, 0, 3, 0, 0);
    uintptr_t c = CreateFileW(dst, 0x80000000u, 1, 0, 3, 0, 0);
    uint64_t x[3] = {99}, y[3], z[3];
    int (*volume)(const uint16_t *, uint16_t *, unsigned, unsigned *, unsigned *,
                  unsigned *, uint16_t *, unsigned) =
        GetProcAddress(GetModuleHandleA("kernel32.dll"), "GetVolumeInformationW");
    int ok = 0;
    uint64_t standard[4];
    standard[3] = 123;
    unsigned basic[11];
    basic[0] = 99;
    basic[10] = 123;
    unsigned info[13], serial, repeated, limit, flags;
    uint16_t label[12], format[7] = {'?',0,0,0,0,'?', '!'};
    if (!volume || volume(L"Q:\\", NULL, 0, NULL, NULL, NULL, NULL, 0) ||
        volume(L"C:\\", NULL, 0, NULL, NULL, NULL, format, 5) ||
        GetLastError() != 234 || format[0] != '?' ||
        !volume(L"C:\\", label, 12, &serial, &limit, &flags, format, 6) ||
        !volume(L"\\\\?\\C:\\", NULL, 0, &repeated, NULL, NULL, NULL, 0) ||
        serial != repeated || limit != 255 || (flags & 6) != 6 ||
        format[0] != 'e' || format[1] != 'x' || format[2] != 'F' ||
        format[3] != 'A' || format[4] != 'T' || format[5] || format[6] != '!')
        goto failed;

    ok = storage_query(a) && query && legacy && !query(a,18,x,23) && GetLastError() == 24 && x[0] == 99 &&
        query(a,18,x,24) && query(b,18,y,24) && query(c,18,z,24) &&
        serial == x[0] && x[0] == y[0] && x[0] == z[0] && x[1] && x[1] == y[1] && x[1] != z[1] &&
        !x[2] && !y[2] && !z[2] && legacy(a,info) && info[7] == x[0] && info[12] == x[1] &&
        !query(a, 1, standard, 23) && GetLastError() == 24 &&
        query(a, 1, standard, 24) && standard[3] == 123 && standard[2] == 1 &&
        standard[1] == COPY_PAYLOAD_BYTES && standard[0] >= standard[1] &&
        !query(a, 0, basic, 39) && GetLastError() == 24 && basic[0] == 99 &&
        query(a, 0, basic, 40) && basic[10] == 123 && basic[8] == info[0] &&
        basic[2] == info[3] && basic[3] == info[4] &&
        basic[4] == info[5] && basic[5] == info[6];
failed:
    if (a != UINTPTR_MAX) CloseHandle(a);
    if (b != UINTPTR_MAX) CloseHandle(b);
    if (c != UINTPTR_MAX) CloseHandle(c);
    return ok;
}
#endif

static int copy_contents(const uint16_t *path, unsigned bytes) {
    uintptr_t h = CreateFileW(path, 0x80000000u, 1, 0, 3, 0, 0);
    if (h == UINTPTR_MAX)
        return 0;
    unsigned char data[1024];
    unsigned pos = 0, n;
    int ok = 0;
    while (ReadFile(h, data, sizeof data, &n, 0)) {
        if (!n) {
            ok = pos == bytes;
            break;
        }
        if (n > bytes - pos || n > sizeof data)
            break;
        for (unsigned i = 0; i < n; i++, pos++)
            if (data[i] != copy_pattern(pos))
                goto done;
    }
done:
    return CloseHandle(h) && ok;
}

static int test_symbolic_link(const uint16_t *src, const uint16_t *dst, unsigned bytes) {
    uintptr_t module = GetModuleHandleA("kernel32.dll");
    unsigned char (__stdcall *create)(const uint16_t *, const uint16_t *, unsigned) =
        GetProcAddress(module, "CreateSymbolicLinkW");
    unsigned (__stdcall *attrs)(const uint16_t *) = GetProcAddress(module, "GetFileAttributesW");
    if (!create || !attrs || !DeleteFileW(dst) || create(dst, src, 4) || GetLastError() != 87 ||
        create(dst, L"C:\\..\\outside", 0) || create(dst, L"\\\\host\\share\\name", 0))
        return 0;
    if (!create(dst, src, 0) || create(dst, src, 0) || GetLastError() != 183 ||
        attrs(dst) != 0x400 || !copy_contents(dst, bytes) || !DeleteFileW(dst) ||
        !copy_contents(src, bytes))
        return 0;
    const uint16_t *base = src;
    for (const uint16_t *p = src; *p; ++p)
        if (*p == '\\') base = p + 1;
    return create(dst, base, 2) && copy_contents(dst, bytes) && DeleteFileW(dst) &&
           create(dst, L"missing-target.tmp", 0) && attrs(dst) == 0x400 && DeleteFileW(dst);
}

static int empty_directory(const uint16_t *dir) {
    uintptr_t module = GetModuleHandleA("kernel32.dll");
    uintptr_t (__stdcall *first)(const uint16_t *, void *) = GetProcAddress(module, "FindFirstFileW");
    int (__stdcall *next)(uintptr_t, void *) = GetProcAddress(module, "FindNextFileW");
    uint16_t pattern[263];
    unsigned n = 0, seen = 0, record[148];
    while (n < 260 && dir[n]) { pattern[n] = dir[n]; ++n; }
    pattern[n++] = '\\';
    pattern[n++] = '*';
    pattern[n] = 0;
    if (!first || !next) return 0;
    uintptr_t h = first(pattern, record);
    if (h == UINTPTR_MAX) return 0;
    do {
        const uint16_t *name = (const uint16_t *)(record + 11);
        unsigned bit = name[0] != '.' ? 0 : !name[1] ? 1 :
                       name[1] == '.' && !name[2] ? 2 : 0;
        if (!(record[0] & 16) || !bit || (seen & bit)) {
            FindClose(h);
            return 0;
        }
        seen |= bit;
    } while (next(h, record));
    unsigned error = GetLastError();
    return FindClose(h) && seen == 3 && error == 18;
}

static int test_remove_directory(void) {
    uint16_t base[260], dir[260], file[260];
    if (!GetTempPathW(260, base) || !GetTempFileNameW(base, L"DIR", 0, dir))
        return 0;
    if (RemoveDirectoryW(dir) || GetLastError() != 267 || !DeleteFileW(dir) ||
        !CreateDirectoryW(dir, 0) || !empty_directory(dir) || !GetTempFileNameW(dir, L"SUB", 0, file))
        return 0;
    return !RemoveDirectoryW(dir) && GetLastError() == 145 && copy_contents(file, 0) &&
           DeleteFileW(file) && RemoveDirectoryW(dir) &&
           !RemoveDirectoryW(dir) && GetLastError() == 3;
}

// The copy has the write time of its source, not the time of copying.
static int copy_keeps_time(const uint16_t *src, const uint16_t *dst) {
    uintptr_t module = GetModuleHandleA("kernel32.dll");
    int (__stdcall *set)(uintptr_t, const void *, const void *, const uint64_t *) =
        (void *)GetProcAddress(module, "SetFileTime");
    int (__stdcall *get)(const uint16_t *, unsigned, void *) =
        (void *)GetProcAddress(module, "GetFileAttributesExW");
    const uint64_t old = 126227808000000000ull; // 2001-01-01
    unsigned a[9], b[9];
    uintptr_t h = CreateFileW(src, 0x40000000u, 0, 0, 3, 0, 0);
    if (h == UINTPTR_MAX || !set || !get) return 0;
    int ok = set(h, 0, 0, &old);
    return CloseHandle(h) && ok && CopyFileW(src, dst, 0) && get(src, 0, a) && get(dst, 0, b) &&
           a[5] == (unsigned)old && a[6] == (unsigned)(old >> 32) && b[5] == a[5] && b[6] == a[6];
}

static int test_copy_file(void) {
    if (!test_remove_directory())
        return 210;
    uint16_t dir[260], src[260], dst[260];
    if (!GetTempPathW(260, dir) || !GetTempFileNameW(dir, L"SRC", 0, src))
        return 211;
    if (!GetTempFileNameW(dir, L"DST", 0, dst)) {
        DeleteFileW(src);
        return 212;
    }
#ifdef _WIN64
    int (*move)(const uint16_t *, const uint16_t *) =
        GetProcAddress(GetModuleHandleA("kernel32.dll"), "MoveFileW");
    if (!move || move(src, dst) || GetLastError() != 183 ||
        !DeleteFileW(dst) || !move(src, dst) || !move(dst, src) || !CopyFileW(src, dst, 1)) {
        DeleteFileW(src);
        DeleteFileW(dst);
        return 3360;
    }
#endif
    int code = 213;
    if (!DeleteFileW(dst) || !CopyFileW(src, dst, 1) || !copy_contents(dst, 0))
        goto cleanup;
    code = 218;
    if (!copy_keeps_time(src, dst))
        goto cleanup;
    code = 214;
    uintptr_t h = CreateFileW(src, 0x40000000u, 0, 0, 3, 0, 0);
    if (h == UINTPTR_MAX)
        goto cleanup;
    static unsigned char payload[COPY_PAYLOAD_BYTES];
    for (unsigned i = 0; i < sizeof payload; i++)
        payload[i] = copy_pattern(i);
    unsigned n;
    int wrote = WriteFile(h, payload, sizeof payload, &n, 0);
    if (!CloseHandle(h) || !wrote || n != sizeof payload)
        goto cleanup;
    code = 215;
    if (CopyFileW(src, dst, 1) || GetLastError() != 80 || !copy_contents(dst, 0) ||
        CopyFileW(src, src, 0) || !copy_contents(src, sizeof payload))
        goto cleanup;
#ifndef _M_IX86
    uintptr_t module = GetModuleHandleA("kernel32.dll");
    int (*link)(const uint16_t *, const uint16_t *, void *) =
        GetProcAddress(module, "CreateHardLinkW");
    int (*copy)(const uint16_t *, const uint16_t *, void *, void *, int *, unsigned) =
        GetProcAddress(module, "CopyFileExW");
    int (*rename_progress)(const uint16_t *, const uint16_t *, void *, void *, unsigned) =
        GetProcAddress(module, "MoveFileWithProgressW");
    if (!rename_progress || rename_progress(src, dst, NULL, NULL, 2) ||
        GetLastError() != 183 || !copy_contents(src, sizeof payload) || !copy_contents(dst, 0) ||
        !rename_progress(src, dst, NULL, NULL, 1) || !copy_contents(dst, sizeof payload) ||
        !rename_progress(dst, src, NULL, NULL, 2) || !copy_contents(src, sizeof payload) ||
        !GetTempFileNameW(dir, L"DST", 0, dst))
        goto cleanup;
    int cancel = 1;
    if (!link || !copy || link(dst, src, NULL) || GetLastError() != 50 ||
        copy(src, dst, NULL, NULL, &cancel, 0) || GetLastError() != 1235 ||
        !copy_contents(dst, 0) || !copy(src, dst, NULL, NULL, NULL, 0) ||
        !copy_contents(dst, sizeof payload))
        goto cleanup;
    code = 3361;
    unsigned (*copy2)(const uint16_t *, const uint16_t *, const void *) =
        GetProcAddress(module, "CopyFile2");
    if (!copy2 || !DeleteFileW(dst) || copy2(src, dst, NULL) != 0 ||
        !copy_contents(dst, sizeof payload))
        goto cleanup;
#endif
    code = 219;
    if (!test_symbolic_link(src, dst, sizeof payload))
        goto cleanup;
    code = 216;
    if (!copy_keeps_time(src, dst) || !copy_contents(dst, sizeof payload) ||
#ifndef _M_IX86
        !file_ids(src, dst) ||
#endif
        CopyFileW(dir, dst, 0) || !DeleteFileW(src))
        goto cleanup;
    if (CopyFileW(src, dst, 0) || GetLastError() != 2 || !copy_contents(dst, sizeof payload))
        code = 217;
    else
        code = 0;
    return DeleteFileW(dst) ? code : 218;
cleanup:
    DeleteFileW(src);
    DeleteFileW(dst);
    return code;
}
