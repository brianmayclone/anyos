// SPDX-License-Identifier: MIT
#define _GNU_SOURCE
// Moves sound between the streams and the devices, about every 10 ms.
#include "device.h"
#include "server.h"
#include <math.h>
#include <string.h>
#include <time.h>

enum {
    AHEAD = RATE * 60 / 1000, // kept in the device, against late wakeups
    BLOCK = 480,
    AGAIN = 10 * 1000000, // a refusal holds at least so long
};

static struct {
    uint64_t last;  // when frames without a device were counted
    unsigned ahead; // of these, not over yet
} clock_only;

static struct {
    enum { CLOSED, ASKED, LIVE, REFUSED } state;
    uint64_t refused, last;
} input;

uint64_t now_usec(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1000000ull + t.tv_nsec / 1000;
}

float loudness(uint32_t volume) {
    float v = volume / (float)FULL;
    return v * v * v;
}

static bool playing(const struct stream *s) { return s && !s->record && !s->corked && s->running; }
static bool recording(const struct stream *s, uint32_t source) { return s && s->record && !s->corked && s->source == source; }

static bool any_playing(void) {
    for (unsigned i = 0; i < MAX_STREAMS; ++i)
        if (playing(streams[i])) return true;
    return false;
}

static bool any_recording(uint32_t source) {
    for (unsigned i = 0; i < MAX_STREAMS; ++i)
        if (recording(streams[i], source)) return true;
    return false;
}

bool mixer_active(void) {
    return any_playing() || any_recording(MONITOR) || any_recording(MICROPHONE) || input.state != CLOSED;
}

// Frames of the clock since `last`, at most a tenth of a second.
static unsigned elapsed(uint64_t *last) {
    uint64_t now = now_usec(), frames = (now - *last) * RATE / 1000000;
    if (!*last || frames > RATE / 10) {
        *last = now;
        return *last ? BLOCK : 0;
    }
    *last += frames * 1000000 / RATE;
    return (unsigned)frames;
}

static unsigned clock_queued(void) {
    unsigned over = elapsed(&clock_only.last);
    clock_only.ahead -= over < clock_only.ahead ? over : clock_only.ahead;
    return clock_only.ahead;
}

uint64_t output_delay(void) {
    unsigned frames = device_ready() ? device_queued() : clock_only.ahead;
    return frames * 1000000ull / RATE;
}

static int16_t whole(float v) {
    v *= 32767;
    return (int16_t)lrintf(v > 32767 ? 32767 : v < -32768 ? -32768 : v);
}

static void play(void) {
    bool sound = any_playing(), listening = any_recording(MONITOR);
    if (!sound && !listening) return;
    // Without anything to play, the clock measures the silence for listeners.
    bool device = sound && device_ready();
    unsigned queued = device ? device_queued() : clock_queued();
    while (queued < AHEAD) {
        float sum[BLOCK][2] = {0};
        for (unsigned i = 0; i < MAX_STREAMS; ++i)
            if (playing(streams[i])) play_into(streams[i], sum, BLOCK);
        for (unsigned i = 0; listening && i < MAX_STREAMS; ++i)
            if (recording(streams[i], MONITOR)) record_from(streams[i], (const float (*)[2])sum, BLOCK);
        if (device) {
            int16_t out[BLOCK][2];
            float left = sink.muted ? 0 : loudness(sink.volume[0]);
            float right = sink.muted ? 0 : loudness(sink.volume[1]);
            for (unsigned i = 0; i < BLOCK; ++i) {
                out[i][0] = whole(sum[i][0] * left);
                out[i][1] = whole(sum[i][1] * right);
            }
            // There is always room for less than AHEAD.
            device_play(out[0], BLOCK);
        } else {
            clock_only.ahead += BLOCK;
        }
        queued += BLOCK;
    }
}

void microphone_wanted(void) {
    uint64_t now = now_usec();
    if (input.state == ASKED || input.state == LIVE) return;
    bool ask = !input.refused || now - input.refused >= AGAIN;
    input.state = ask && microphone_ask() ? ASKED : REFUSED;
    if (ask && input.state == REFUSED) input.refused = now;
}

static void hear(const float (*frames)[2], unsigned count) {
    for (unsigned i = 0; i < MAX_STREAMS; ++i)
        if (recording(streams[i], MICROPHONE)) record_from(streams[i], frames, count);
}

static void listen(void) {
    if (!any_recording(MICROPHONE)) {
        if (input.state == ASKED || input.state == LIVE) microphone_end();
        input.state = CLOSED;
        input.last = 0;
        return;
    }
    static int16_t pcm[1024][2];
    static float frames[1024][2];
    while (input.state == ASKED || input.state == LIVE) {
        int count = microphone_read(pcm[0], 1024);
        if (count < 0) {
            input.state = REFUSED;
            input.refused = now_usec();
        }
        if (count <= 0) break;
        input.state = LIVE;
        for (int i = 0; i < count; ++i)
            for (int side = 0; side < 2; ++side)
                frames[i][side] = pcm[i][side] / 32768.0f;
        hear((const float (*)[2])frames, count);
    }
    if (input.state == LIVE) {
        input.last = 0;
        return;
    }
    // Programs expect sound in time. They get silence without a consent.
    unsigned count = elapsed(&input.last);
    memset(frames, 0, sizeof frames);
    for (unsigned n; count; count -= n) {
        n = count > 1024 ? 1024 : count;
        hear((const float (*)[2])frames, n);
    }
}

void mixer_run(void) {
    listen();
    play();
}
