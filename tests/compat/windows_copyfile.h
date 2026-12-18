// SPDX-License-Identifier: MIT
// Same Win32 ABI test for PE32 and PE32+. Only use files we created.
#pragma once
#include <stdint.h>
#define COPY_API __declspec(dllimport) __stdcall
COPY_API int CopyFileW(const uint16_t *, const uint16_t *, int);
#ifndef _M_IX86
COPY_API unsigned GetTempPathW(unsigned, uint16_t *);
COPY_API unsigned GetTempFileNameW(const uint16_t *, const uint16_t *, unsigned, uint16_t *);
COPY_API uintptr_t CreateFileW(const uint16_t *, unsigned, unsigned, void *, unsigned, unsigned, uintptr_t);
COPY_API int WriteFile(uintptr_t, const void *, unsigned, unsigned *, void *);
COPY_API int ReadFile(uintptr_t, void *, unsigned, unsigned *, void *);
COPY_API int DeleteFileW(const uint16_t *);
#endif
#undef COPY_API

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
            if (data[i] != (unsigned char)(pos ^ (pos >> 8)))
                goto done;
    }
done:
    return CloseHandle(h) && ok;
}

static int test_copy_file(void) {
    uint16_t dir[260], src[260], dst[260];
    if (!GetTempPathW(260, dir) || !GetTempFileNameW(dir, L"SRC", 0, src))
        return 211;
    if (!GetTempFileNameW(dir, L"DST", 0, dst)) {
        DeleteFileW(src);
        return 212;
    }
    int code = 213;
    if (!DeleteFileW(dst) || !CopyFileW(src, dst, 1) || !copy_contents(dst, 0))
        goto cleanup;
    code = 214;
    uintptr_t h = CreateFileW(src, 0x40000000u, 0, 0, 3, 0, 0);
    if (h == UINTPTR_MAX)
        goto cleanup;
    static unsigned char payload[65536 + 23];
    for (unsigned i = 0; i < sizeof payload; i++)
        payload[i] = (unsigned char)(i ^ (i >> 8));
    unsigned n;
    int wrote = WriteFile(h, payload, sizeof payload, &n, 0);
    if (!CloseHandle(h) || !wrote || n != sizeof payload)
        goto cleanup;
    code = 215;
    if (CopyFileW(src, dst, 1) || GetLastError() != 80 || !copy_contents(dst, 0) ||
        CopyFileW(src, src, 0) || !copy_contents(src, sizeof payload))
        goto cleanup;
    code = 216;
    if (!CopyFileW(src, dst, 0) || !copy_contents(dst, sizeof payload) ||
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
