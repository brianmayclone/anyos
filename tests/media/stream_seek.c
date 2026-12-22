// SPDX-License-Identifier: MIT
// Decode a growing, fragmented MP4, seek inside its immutable prefix,
// append another fragment, then seek on the same handle after EOF.
#include "codec.h"
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

void video_free(void *p) { free(p); }
void *video_realloc(void *p, size_t n) { return realloc(p, n); }
int video_posix_memalign(void **p, size_t a, size_t n) { return posix_memalign(p, a, n); }

static uint8_t bytes[4194304];
static uint32_t pixels[320 * 180];
static int16_t pcm[8192];
static size_t available;
static int complete;

static int read_at(void *user, uint64_t pos, uint8_t *dst, int n) {
    (void)user;
    assert(pos <= available && n > 0);
    if (pos == available) return complete ? 0 : -2;
    if ((uint64_t)n > available - pos) n = available - pos;
    memcpy(dst, bytes + pos, n);
    return n;
}

static void test(const VideoApi *api, const char *path, int audio) {
    FILE *f = fopen(path, "rb");
    assert(f);
    size_t size = fread(bytes, 1, sizeof(bytes), f);
    assert(size && feof(f));
    fclose(f);
    available = 0;
    complete = 0;
    for (size_t i = 0; i + 8 <= size;) {
        if (!memcmp(bytes + i + 4, "moof", 4)) available = i;
        size_t n = (size_t)bytes[i] << 24 | bytes[i+1] << 16 | bytes[i+2] << 8 | bytes[i+3];
        assert(n >= 8 && n <= size - i);
        i += n;
    }
    assert(available > 0 && available < size);
    VideoSource src = {NULL, 0, read_at};
    VideoInfo info = {0};
    void *m = audio ? api->open_audio(&src) : api->open(&src, &info);
    assert(m);
    const uint64_t targets[] = {200, 5400, 700, 4600, UINT64_MAX, 0, 7300};
    for (unsigned i = 0; i < sizeof(targets)/sizeof(*targets); ++i) {
        uint64_t t = targets[i], pts = 0;
        if (t == UINT64_MAX) { available = size; complete = 1; }
        else if (i) assert(api->seek(m, t));
        for (int step = 0; ; ++step) {
            assert(step < 1000);
            int got = audio ? api->next_pcm(m, pcm, 4096, &pts)
                            : api->next(m, pixels, 320 * 180, &pts);
            if (!got) { assert(t == UINT64_MAX && pts > 7800); break; }
            assert(got > 0);
            if (pts >= t) { assert(pts - t <= 40); break; }
        }
    }
    api->close(m);
}

int main(int argc, char **argv) {
    assert(argc == 3);
    test(anyos_video_api(), argv[1], 0);
    test(anyos_video_api(), argv[2], 1);
    puts("Sequential fMP4 video and audio seek passed");
}
