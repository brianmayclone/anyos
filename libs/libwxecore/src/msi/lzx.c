// SPDX-License-Identifier: MIT
// Use the same freestanding CAB decoder as PE FDI and SetupAPI.
#include <stdint.h>
typedef uint8_t u8;
typedef uint16_t u16;
typedef uint32_t u32;
static u16 le16(const u8 *p) { return p[0] | p[1] << 8; }
static u32 le32(const u8 *p) { return le16(p) | (u32)le16(p + 2) << 16; }
#include "../../win32/cabinet_lzx.h"

_Static_assert(sizeof(Lzx) <= 4096 && _Alignof(Lzx) <= _Alignof(u32), "CAB scratch storage");

int wxe_msi_lzx_frame(void *state, u32 bits, const u8 *data, u32 packed, u8 *out,
                      u32 pos, u32 size, int final) {
    Lzx *s = state;
    if (bits < 15 || bits > 21 || size == 0 || size > 32768 || (!final && size != 32768))
        return 0;
    if (!pos)
        lzx_init(s, bits);
    if (!lzx_frame(s, data, packed, out, pos, size))
        return 0;
    if (final) {
        if (s->remaining)
            return 0;
        for (u32 at = 0; at < pos + size; at += 32768) {
            u32 left = pos + size - at;
            lzx_translate_frame(out + at, left < 32768 ? left : 32768, at, s->intel);
        }
    }
    return 1;
}

// One frame of a folder whose earlier output is no longer all in memory.
// "out" holds at least the last window before "at", untranslated. "pos" is
// the place of the frame in the folder, and "plain" receives its bytes.
int wxe_msi_lzx_step(void *state, u32 bits, const u8 *data, u32 packed, u8 *out,
                     u32 at, u32 pos, u32 size, u8 *plain) {
    Lzx *s = state;
    if (bits < 15 || bits > 21 || size == 0 || size > 32768 || at > pos || (pos && !at))
        return 0;
    if (!pos)
        lzx_init(s, bits);
    if (!lzx_frame(s, data, packed, out, at, size))
        return 0;
    for (u32 i = 0; i < size; ++i)
        plain[i] = out[at + i];
    lzx_translate_frame(plain, size, pos, s->intel);
    return 1;
}
