// SPDX-License-Identifier: MIT
// MSI reads the file version, not the product version or localized text.
#include "runtime.h"
extern void *malloc(size_t);
extern void free(void *);
u32 __stdcall GetFileVersionInfoSizeW(const u16 *, u32 *);
int __stdcall GetFileVersionInfoW(const u16 *, u32, u32, void *);
int __stdcall VerQueryValueW(const void *, const u16 *, void **, u32 *);
u32 __stdcall GetLastError(void);

static u32 decimal(u16 *out, u16 value) {
    u16 digits[5];
    u32 count = 0;
    do {
        digits[count++] = '0' + value % 10;
        value /= 10;
    } while (value);
    for (u32 i = 0; i < count; ++i) out[i] = digits[count - i - 1];
    return count;
}

static u32 output(u16 *out, u32 *capacity, const u16 *text, u32 length) {
    if (!capacity) return 0;
    u32 cap = *capacity;
    *capacity = length;
    if (out && cap) {
        u32 n = length < cap ? length : cap - 1;
        for (u32 i = 0; i < n; ++i) out[i] = text[i];
        out[n] = 0;
    }
    return out && cap <= length ? 234 : 0;
}

u32 __stdcall MsiGetFileVersionW(const u16 *path, u16 *version, u32 *vsize,
                                 u16 *language, u32 *lsize) {
    if (!path || (version && !vsize) || (language && !lsize)) return 87;
    u32 size = GetFileVersionInfoSizeW(path, NULL);
    if (!size) {
        u32 err = GetLastError();
        if (err == 1813 || err == 1814 || err == 193) return 1006; // ERROR_FILE_INVALID
        return err == 3 ? 2 : err;
    }
    void *block = malloc(size);
    if (!block) return 8;
    u32 status = 0, bytes;
    void *value;
    if (!GetFileVersionInfoW(path, 0, size, block)) {
        status = GetLastError();
    } else if (!VerQueryValueW(block, L"\\", &value, &bytes) || bytes < 52 ||
               *(const u32 *)value != 0xfeef04bd) {
        status = 13;
    } else {
        const u32 *fixed = value;
        u16 text[24];
        u32 len = 0;
        for (unsigned i = 0; i < 4; ++i) {
            if (i) text[len++] = '.';
            len += decimal(text + len, fixed[2 + i / 2] >> ((i & 1) ? 0 : 16));
        }
        status = output(version, vsize, text, len);
        if (lsize) {
            len = 0;
            if (VerQueryValueW(block, L"\\VarFileInfo\\Translation", &value, &bytes) && bytes >= 4)
                len = decimal(text, *(const u16 *)value);
            if (output(language, lsize, text, len)) status = 234;
        }
    }
    free(block);
    return status;
}
