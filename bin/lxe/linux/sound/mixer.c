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
    LATE = 500000, // sound of the system that is still on its way
};

static struct {
    uint64_t last;  // when frames without a device were counted
    unsigned ahead; // of these, not over yet
} clock_only;

// By source: the microphone, and the sound of all programs (monitor).
static struct input {
    enum { CLOSED, ASKED, LIVE, REFUSED } state;
    uint64_t refused;
    uint64_t last; // until when the listeners have sound
    bool quiet;    // no program plays at the moment
} inputs[] = {[MICROPHONE] = {0}, [MONITOR] = {0}};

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
    return any_playing() || any_recording(MONITOR) || any_recording(MICROPHONE) ||
           inputs[MICROPHONE].state != CLOSED || inputs[MONITOR].state != CLOSED;
}

// Frames of the clock since `last`, at most half a second.
static unsigned elapsed(uint64_t *last) {
    uint64_t now = now_usec(), frames = (now - *last) * RATE / 1000000;
    if (!*last || frames > RATE / 2) {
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
    // Without a consent for the sound of the system, a listener hears only the
    // program itself.
    bool sound = any_playing(), listening = inputs[MONITOR].state != LIVE && any_recording(MONITOR);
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

// A level meter hears the program itself. It is no reason to ask, or to go on
// with the sound of the system.
static bool wanted(uint32_t source) {
    for (unsigned i = 0; i < MAX_STREAMS; ++i)
        if (recording(streams[i], source) && !(streams[i]->peak && source == MONITOR)) return true;
    return false;
}

static enum recording device_of(uint32_t source) { return source == MONITOR ? FROM_SYSTEM : FROM_MICROPHONE; }

void recording_wanted(uint32_t source) {
    struct input *in = &inputs[source];
    if (!wanted(source)) return;
    uint64_t now = now_usec();
    if (in->state == ASKED || in->state == LIVE) return;
    bool ask = !in->refused || now - in->refused >= AGAIN;
    in->state = ask && recording_ask(device_of(source)) ? ASKED : REFUSED;
    if (ask && in->state == REFUSED) in->refused = now;
}

static void hear(uint32_t source, const float (*frames)[2], unsigned count) {
    for (unsigned i = 0; i < MAX_STREAMS; ++i)
        if (recording(streams[i], source)) record_from(streams[i], frames, count);
}

static void hear_silence(uint32_t source, unsigned count) {
    static const float silence[BLOCK][2];
    for (unsigned n; count; count -= n) {
        n = count > BLOCK ? BLOCK : count;
        hear(source, silence, n);
    }
}

static void listen(uint32_t source) {
    struct input *in = &inputs[source];
    if (!wanted(source)) {
        if (in->state == ASKED || in->state == LIVE) recording_end(device_of(source));
        in->state = CLOSED;
        in->last = 0;
        return;
    }
    static int16_t pcm[1024][2];
    static float frames[1024][2];
    bool pause = false;
    while (in->state == ASKED || in->state == LIVE) {
        int count = recording_read(device_of(source), pcm[0], 1024);
        pause = count == NOBODY_PLAYS;
        if (count == REFUSED_NOW) {
            in->state = REFUSED;
            in->refused = now_usec();
        }
        if (count <= 0) break;
        // The pause before belongs in the recording.
        if (in->state == LIVE && in->quiet) hear_silence(source, elapsed(&in->last));
        in->state = LIVE;
        in->quiet = false;
        in->last = now_usec();
        for (int i = 0; i < count; ++i)
            for (int side = 0; side < 2; ++side)
                frames[i][side] = pcm[i][side] / 32768.0f;
        hear(source, (const float (*)[2])frames, count);
    }
    if (in->state == LIVE) {
        // Silence for a pause. An output that stops for a moment catches up,
        // and silence would tear a hole into its sound.
        if (source == MICROPHONE || (!pause && !in->quiet && now_usec() - in->last < LATE)) return;
        in->quiet = true;
    } else if (source == MONITOR) {
        return; // see play()
    }
    // Programs expect sound in time. They get silence without a consent.
    hear_silence(source, elapsed(&in->last));
}

void mixer_run(void) {
    listen(MICROPHONE);
    listen(MONITOR);
    play();
}
