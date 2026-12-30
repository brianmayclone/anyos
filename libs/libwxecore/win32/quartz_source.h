// SPDX-License-Identifier: MIT
// Part of quartz.c: the sound file of a graph, MPEG audio or PCM WAV, found, sought and decoded.
#pragma once

// Skip one MPEG frame, or decode it when pcm is set. Returns its length in
// sample frames, 0 at the end. Bytes between frames are skipped.
static u32 mpeg(Graph *g, u32 *at, int16_t *pcm, mp3dec_frame_info_t *info) {
    while (*at < g->size) {
        *info = (mp3dec_frame_info_t){0};
        int n = mp3dec_decode_frame(&g->decoder, g->file + g->data + *at, (int)(g->size - *at), pcm, info);
        if (info->frame_bytes <= 0) break;
        *at += (u32)info->frame_bytes;
        if (!info->hz) continue;
        u32 length = info->layer == 1 ? 384 : info->layer == 3 && info->hz < 32000 ? 576 : 1152;
        // A frame whose reservoir is missing still occupies its time.
        if (pcm && !n) __builtin_memset(pcm, 0, length * (u32)info->channels * 2);
        return length;
    }
    return 0;
}
static u32 word(const u8 *p) { return p[0] | p[1] << 8 | p[2] << 16 | (u32)p[3] << 24; }
static u32 open_wave(Graph *g) {
    const u8 *p = g->file;
    u32 align = 0;
    for (u32 at = 12; at + 8 <= g->bytes;) {
        u32 size = word(p + at + 4), left = g->bytes - at - 8;
        const u8 *chunk = p + at + 8;
        if (size > left) size = left;
        if (word(p + at) == 0x20746d66 && size >= 16) { // "fmt "
            u32 tag = chunk[0] | chunk[1] << 8;
            if (tag == 0xfffe && size >= 40) tag = chunk[24] | chunk[25] << 8;
            g->channels = chunk[2] | chunk[3] << 8;
            g->rate = word(chunk + 4);
            align = chunk[12] | chunk[13] << 8;
            g->bits = chunk[14] | chunk[15] << 8;
            if (tag != 1 || !g->channels || g->channels > 2 || (g->bits != 8 && g->bits != 16) ||
                align != g->channels * g->bits / 8 || g->rate < 1000 || g->rate > 192000)
                return CANNOT_RENDER;
        } else if (word(p + at) == 0x61746164) { // "data"
            if (!align) return UNKNOWN_TYPE;
            g->data = at + 8;
            g->size = size;
            g->total = size / align;
            return g->total > 0 ? 0 : CANNOT_RENDER;
        }
        if (size + 1 >= left) break;
        at += 8 + size + (size & 1);
    }
    return UNKNOWN_TYPE;
}
static u32 open_source(Graph *g) {
    const u8 *p = g->file;
    if (g->bytes >= 12 && word(p) == 0x46464952 && word(p + 8) == 0x45564157) return open_wave(g);
    g->data = 0;
    // An ID3v2 tag can hold pictures that look like frames.
    if (g->bytes > 10 && p[0] == 'I' && p[1] == 'D' && p[2] == '3')
        g->data = 10 + (u32)((p[6] & 127) << 21 | (p[7] & 127) << 14 | (p[8] & 127) << 7 | (p[9] & 127)) +
                  (p[5] & 16 ? 10 : 0);
    if (g->data >= g->bytes) return UNKNOWN_TYPE;
    g->size = g->bytes - g->data;
    g->compressed = 1;
    mp3dec_frame_info_t info;
    mp3dec_init(&g->decoder);
    u32 at = 0, n = mpeg(g, &at, NULL, &info);
    if (!n || at > 65536) return UNKNOWN_TYPE;
    g->rate = (u32)info.hz;
    g->channels = (u32)info.channels;
    g->bits = 16;
    do g->total += n;
    while ((n = mpeg(g, &at, NULL, &info)));
    return 0;
}
static void seek_source(Graph *g, u32 target) {
    g->block = g->taken = g->skip = 0;
    if (!g->compressed) {
        g->at = target;
        return;
    }
    u32 offset[PREROLL], start[PREROLL], at = 0, frame = 0, i = 0;
    mp3dec_frame_info_t info;
    mp3dec_init(&g->decoder);
    for (;; ++i) {
        offset[i % PREROLL] = at;
        start[i % PREROLL] = frame;
        u32 n = mpeg(g, &at, NULL, &info);
        if (!n || frame + n > target) break;
        frame += n;
    }
    i = i >= PREROLL ? (i + 1) % PREROLL : 0;
    g->at = offset[i];
    g->skip = target - start[i];
    mp3dec_init(&g->decoder);
}
// Write count frames in the source format. The tail is silence.
static void read_source(Graph *g, u8 *out, u32 count) {
    u32 align = g->channels * g->bits / 8;
    if (!g->compressed) {
        u32 total = g->size / align, n = g->at < total ? total - g->at : 0;
        if (n > count) n = count;
        __builtin_memcpy(out, g->file + g->data + g->at * align, n * align);
        __builtin_memset(out + n * align, g->bits == 8 ? 128 : 0, (count - n) * align);
        g->at += n;
        return;
    }
    while (count) {
        if (g->taken == g->block) {
            mp3dec_frame_info_t info;
            g->taken = 0;
            g->block = mpeg(g, &g->at, g->pcm, &info);
            if (!g->block) {
                __builtin_memset(out, 0, count * align);
                return;
            }
            // Later frames may switch between mono and stereo.
            if ((u32)info.channels < g->channels)
                for (u32 i = g->block; i--;) g->pcm[2 * i] = g->pcm[2 * i + 1] = g->pcm[i];
            else if ((u32)info.channels > g->channels)
                for (u32 i = 0; i < g->block; ++i) g->pcm[i] = (int16_t)((g->pcm[2 * i] + g->pcm[2 * i + 1]) / 2);
        }
        u32 n = g->block - g->taken;
        if (g->skip) {
            if (n > g->skip) n = g->skip;
            g->skip -= n;
        } else {
            if (n > count) n = count;
            __builtin_memcpy(out, g->pcm + g->taken * g->channels, n * align);
            out += n * align;
            count -= n;
        }
        g->taken += n;
    }
}
