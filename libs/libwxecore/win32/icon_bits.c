// SPDX-License-Identifier: MIT
// Icons and cursors from the bits of an RT_ICON or RT_CURSOR resource.
#include "dispatcher.h"
#include "icon_bits.h"

DISPATCH_IMPORT int __stdcall GetSystemMetrics(int);

enum { DEFAULT_SIZE = 0x40, FORMAT = 0x30000, OLD_FORMAT = 0x20000, PNG = 0x474e5089 };

static u32 little(const uint8_t *p) { return p[0] | p[1] << 8 | p[2] << 16 | (u32)p[3] << 24; }
static u32 big(const uint8_t *p) { return (u32)p[0] << 24 | p[1] << 16 | p[2] << 8 | p[3]; }

uintptr_t WIN(CreateIconFromResourceEx, 28) CreateIconFromResourceEx(const uint8_t *bits, u32 size, int icon,
                                                                    u32 version, int w, int h, u32 flags) {
    u32 x = 0, y = 0, width, height;
    if (!bits || (version != FORMAT && version != OLD_FORMAT) || w < 0 || h < 0) goto invalid;
    if (!icon) {
        // The hot spot precedes the image of a cursor.
        if (size < 4) goto invalid;
        x = bits[0] | bits[1] << 8;
        y = bits[2] | bits[3] << 8;
        bits += 4;
        size -= 4;
    }
    if (size >= 24 && little(bits) == PNG) {
        width = big(bits + 16);
        height = big(bits + 20);
    } else if (size >= 40) {
        width = little(bits + 4);
        height = little(bits + 8) / 2; // Colors and mask together
    } else {
        goto invalid;
    }
    if (!w) w = flags & DEFAULT_SIZE ? GetSystemMetrics(icon ? 11 : 13) : (int)width;
    if (!h) h = flags & DEFAULT_SIZE ? GetSystemMetrics(icon ? 12 : 14) : (int)height;
    int limit = icon ? 256 : 128;
    if (!width || !height || width > 256 || height > 256 || w < 1 || h < 1 || w > limit || h > limit ||
        (!icon && (x >= width || y >= height)))
        goto invalid;
    return wxe_icon_from_bits(bits, size, width, height, (u32)w, (u32)h, !icon, x, y);
invalid:
    SetLastError(87);
    return 0;
}

uintptr_t WIN(CreateIconFromResource, 16) CreateIconFromResource(const uint8_t *bits, u32 size, int icon,
                                                                u32 version) {
    return CreateIconFromResourceEx(bits, size, icon, version, 0, 0, DEFAULT_SIZE);
}
