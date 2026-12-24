// SPDX-License-Identifier: MIT
// Pointers from the resources of a module: a group (type 12) lists the sizes,
// each image (type 1) starts with its hot spot. Included by icons.c.
static u32 cursor_distance(u32 have, u32 want) { return have > want ? have - want : want - have; }

// p is the DIB or PNG behind the image, x and y the hot spot in its size.
static void finish_cursor(Icon *i, const u8 *p, u32 x, u32 y, u32 sw, u32 sh) {
    u32 w = i->width, h = i->height;
    // Set in both planes means "invert the screen", which the compositor
    // cannot do. Such pixels, usually those of a text beam, become black.
    if (dword(p) == 40 && word(p + 14) < 32)
        for (u32 n = 0; n < w * h; ++n)
            if (!(i->pixels[n] >> 24) && i->pixels[n]) i->pixels[n] = 0xff000000;
    x = x < sw ? x * w / sw : w - 1;
    y = y < sh ? y * h / sh : h - 1;
    i->cursor_shape = w | h << 8 | x << 16 | y << 24;
}

static uintptr_t load_cursor(uintptr_t module, const u16 *key, u32 w, u32 h, u32 flags) {
    Resource *group = FindResourceW(module, key, (const u16 *)12);
    if (!group) return 0;
    const u8 *g = (const u8 *)group->address;
    u32 count = group->length < 6 ? 0 : word(g + 4);
    if (!count || dword(g) != 0x20000 || count > (group->length - 6) / 14) goto invalid;
    // A directory entry counts the rows of both planes.
    if (!w) w = flags & 64 ? (u32)GetSystemMetrics(13) : word(g + 6);
    if (!h) h = flags & 64 ? (u32)GetSystemMetrics(14) : word(g + 8) / 2;
    if (!w || !h || w > 128 || h > 128) {
        SetLastError(87);
        return 0;
    }
    if (flags & 0x8000) {
        lock();
        uintptr_t previous = shared(group->address, w, h);
        unlock();
        if (previous) return previous;
    }
    const u8 *best = NULL;
    u32 score = UINT32_MAX;
    for (u32 k = 0; k < count; ++k) {
        const u8 *e = g + 6 + 14 * k;
        u32 rank = 64 * (cursor_distance(word(e), w) + cursor_distance(word(e + 2) / 2, h)) + 32;
        rank -= word(e + 6) > 32 ? 0 : word(e + 6); // more colors win
        if (rank < score) {
            score = rank;
            best = e;
        }
    }
    u32 sw = word(best), sh = word(best + 2) / 2;
    Resource *data = FindResourceW(module, (const u16 *)(uintptr_t)word(best + 12), (const u16 *)1);
    if (!data || data->length != dword(best + 8) || data->length < 20 || !sw || !sh || sw > 256 || sh > 256)
        goto invalid;
    const u8 *p = (const u8 *)data->address;
    u32 x = word(p), y = word(p + 2);
    Icon *i = decode(p + 4, data->length - 4, w, h, sw, sh, 0, 0);
    if (!i) return 0;
    finish_cursor(i, p + 4, x, y, sw, sh);
    return publish(i, (flags & 0x8000) ? group->address : 0);
invalid:
    SetLastError(13);
    return 0;
}
