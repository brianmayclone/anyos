// SPDX-License-Identifier: MIT
// SysAnimate32 resource playback for single-stream uncompressed RGB AVIs.
// Keep a bounded private copy so unloading the resource DLL is safe.
#pragma once
static u32 clip_word(const unsigned char *p) {
    return p[0] | p[1]<<8 | p[2]<<16 | (u32)p[3]<<24;
}
static int clip_chunks(LegacyClip *clip, const unsigned char *p, u32 length, int depth) {
    if (depth > 4) return 0;
    while (length >= 8) {
        u32 id = clip_word(p), n = clip_word(p+4);
        p += 8;
        length -= 8;
        if (n > length || n + (n & 1) > length) return 0;
        if (id == 0x5453494c) { // LIST
            if (n < 4 || !clip_chunks(clip, p+4, n-4, depth+1)) return 0;
        } else if (id == 0x68697661) { // avih
            if (n < 56 || clip_word(p+24) != 1) return 0;
            clip->delay = clip_word(p)/1000;
            if (!clip->delay) clip->delay = 1;
        } else if (id == 0x66727473) { // strf BITMAPINFOHEADER
            if (clip->width || n < 40 || clip_word(p) < 40 || clip_word(p+16)) return 0;
            int width = clip_word(p+4), height = clip_word(p+8);
            u32 layout = clip_word(p+12);
            if (width <= 0 || width > 4096 || !height || height < -4096 || height > 4096 ||
                (layout != 0x180001 && layout != 0x200001)) return 0;
            clip->bottom_up = height > 0;
            clip->width = width;
            clip->height = height > 0 ? height : -height;
            clip->bytes = layout >> 19;
            clip->pitch = (clip->bytes * width + 3) & ~3;
        } else if (id == 0x62643030 || id == 0x63643030) { // 00db / 00dc
            if (!clip->width || n < (u32)(clip->height * clip->pitch) || clip->count == 256) return 0;
            clip->frames[clip->count++] = p;
        }
        n += n & 1;
        p += n;
        length -= n;
    }
    return length == 0;
}
static void legacy_clip_draw(LegacyClip *clip, u32 *pixels, int width, int height) {
    for (int y = 0; y < height && y < clip->height; y++) {
        int row = clip->bottom_up ? clip->height-y-1 : y;
        const unsigned char *p = clip->frames[clip->current] + row*clip->pitch;
        for (int x = 0; x < width && x < clip->width; x++, p += clip->bytes)
            pixels[y*width+x] = 0xff000000u | p[0] | p[1]<<8 | p[2]<<16;
    }
}
static void legacy_clip_close(uintptr_t h, LegacyControl *c) {
    if (c->clip->timer) KillTimer(h, c->clip->timer);
    free(c->clip);
    c->clip = NULL;
}
static uintptr_t legacy_animate(uintptr_t h, LegacyControl *c, u32 m, uintptr_t w, uintptr_t l) {
    LegacyClip *v = c->clip;
    if (m == 0x467 || m == 0x464) { // ACM_OPENW / A
        if (v) legacy_clip_close(h, c);
        InvalidateRect(h, NULL, 0);
        if (!l) return 1;
        if (l > 65535) return fail(50);
        Resource *r = FindResourceW(w, (const u16 *)l, L"AVI");
        if (!r || r->length < 12 || r->length > (32u<<20)) return 0;
        v = malloc(sizeof *v + r->length);
        if (!v) return 0;
        *v = (LegacyClip){0};
        unsigned char *p = (unsigned char *)(v+1);
        for (u32 i = 0; i < r->length; i++) p[i] = ((unsigned char *)r->address)[i];
        u32 size = clip_word(p+4);
        if (clip_word(p) != 0x46464952 || size < 4 || size > r->length-8 ||
            clip_word(p+8) != 0x20495641 || !clip_chunks(v, p+12, size-4, 0) ||
            !v->count || !v->delay) {
            free(v);
            return fail(50);
        }
        c->clip = v;
        return 1;
    }
    if (!v) return 0;
    if (m == 0x468) return v->timer != 0;
    if (m == 0x113) {
        if (!v->timer || w != v->timer) return 0;
        if (v->current < v->last) v->current++;
        else if (v->repeat == UINT32_MAX || (v->repeat && --v->repeat)) v->current = v->first;
        else { KillTimer(h, w); v->timer = 0; }
        InvalidateRect(h, NULL, 0);
        return 0;
    }
    if (v->timer) KillTimer(h, v->timer);
    v->timer = 0;
    if (m == 0x466) return 1; // ACM_STOP
    u32 start = (u16)l, end = (u16)(l>>16);
    if (end == 65535) end = v->count-1;
    if (start > end || end >= v->count) return 0;
    v->current = v->first = start;
    v->last = end;
    v->repeat = w;
    InvalidateRect(h, NULL, 0);
    if (!w || start == end) return 1;
    v->timer = SetTimer(h, 1, v->delay, 0);
    return v->timer != 0;
}
