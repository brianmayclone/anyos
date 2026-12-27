// SPDX-License-Identifier: MIT
// The worker that records for WASAPI, on a clock of its own: sound of the system
// that comes late but completely stays without a hole, a real pause becomes
// silence of the same length, and the time stamps keep their order.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
typedef uint8_t u8;
typedef uint16_t u16;
typedef uint32_t u32;
typedef uint64_t u64;
#define API
#define DISPATCH_IMPORT
enum { POINTER = 1, OOM, OUT_OF_ORDER, BAD_SIZE, FLOAT = 3, CAPTURE_FLOW = 1 };
typedef struct { u16 align; } Format;
typedef struct { u32 frames, flags; u64 position, when; } Packet;
typedef struct Object Object;
struct Object {
    Object *client;
    int running, worker;
    uintptr_t event;
    u32 rate, channels, tag, align, capacity, reserved, flow, packet_limit, first, packets, remainder;
    u64 written;
    struct { float volume; int mute; } *session;
    int lost, heard;
    u8 *buffer;
    Packet *packet;
    int64_t due;
};
static Object o;
static __typeof__(*o.session) sound = {.volume = 1};
static u32 now, played, taken; // ms and frames
static u32 stop_at, stop_for, pause_at, pause_for, end;
static u32 got, silent, holes, backwards;
static int16_t before;
static u64 stamp;
static u32 API GetTickCount(void) { return now; }
static void QueryPerformanceCounter(int64_t *t) { *t = now; }
static void QueryPerformanceFrequency(int64_t *t) { *t = 1000; }
static u32 divide(u64 *n, u32 by) { u32 rest = *n % by; *n /= by; return rest; }
static void enter(Object *x) { (void)x; }
static u32 leave(Object *x, u32 hr) { (void)x; return hr; }
static void release(Object *x) { (void)x; }
static void SetEvent(uintptr_t e) { (void)e; }
// The program takes everything at once.
static u32 API capture_get(Object *, void **, u32 *, u32 *, u64 *, u64 *);
static u32 API capture_release(Object *, u32);
static void Sleep(u32 ms) {
    static Object service = {.client = &o};
    void *data;
    u32 n, flags;
    u64 position, when;
    while (!capture_get(&service, &data, &n, &flags, &position, &when)) {
        backwards += when <= stamp;
        stamp = when;
        got += n;
        if (flags & 2) silent += n;
        else for (u32 i = 0; i < n; ++i) {
            int16_t x = ((int16_t *)data)[i * 2];
            if (x) holes += before && x != before % 30000 + 1, before = x;
        }
        capture_release(&service, n);
    }
    now += ms;
    o.running = now < end;
}
static u32 WxePlayback(u32, const void *, u32);
#include "../../libs/libwxecore/win32/core_audio_capture.h"

static u32 WxePlayback(u32 op, const void *data, u32 bytes) {
    if (op != 15) return 0;
    // The output stops and catches up. In a pause nobody plays.
    int late = now >= stop_at && now < stop_at + stop_for, pause = now >= pause_at && now < pause_at + pause_for;
    if (!late && !pause) played = (now - (now >= pause_at + pause_for ? pause_for : 0)) * 48;
    if (pause && taken == played) return PAUSE;
    u32 n = bytes / 4 < played - taken ? bytes / 4 : played - taken;
    for (u32 i = 0; i < n; ++i, ++taken) ((int16_t *)data)[i * 2] = ((int16_t *)data)[i * 2 + 1] = taken % 30000 + 1;
    return n * 4;
}

static int run(const char *name, u32 stop, u32 pause, u32 least, u32 most) {
    now = played = taken = got = silent = holes = backwards = before = stamp = 0;
    stop_at = 2000, stop_for = stop, pause_at = pause ? 3000 : 100000, pause_for = pause, end = 6000;
    o = (Object){.running = 1, .rate = 48000, .channels = 2, .tag = 1, .align = 4, .session = &sound, .packet_limit = 22};
    o.capacity = o.packet_limit * PACKET;
    o.buffer = calloc(o.capacity, 4), o.packet = calloc(o.packet_limit, sizeof *o.packet);
    capture_work(&o);
    free(o.buffer), free(o.packet);
    int ok = !holes && !backwards && silent >= least * 48 && silent <= most * 48 && got > 5800 * 48 && got < 6200 * 48;
    printf("%s: %u ms, %u ms of silence, %u holes, %u stamps out of order%s\n", name, got / 48, silent / 48, holes, backwards,
           ok ? "" : " FAILED");
    return !ok;
}
int main(void) {
    (void)capture_open, (void)capture_waiting, (void)capture_next, (void)microphone_ready;
    return run("steady", 0, 0, 0, 20) | run("late by 150 ms", 150, 0, 0, 20) | run("late by 300 ms", 300, 0, 0, 20) |
           run("pause of 300 ms", 0, 300, 270, 330) | run("pause of a second", 0, 1000, 950, 1050);
}
