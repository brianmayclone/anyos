// SPDX-License-Identifier: MIT
#pragma once
// Recording from the microphone or of the sound that all programs play
// (loopback) through IAudioCaptureClient, shared mode.
// The kernel takes sound only after the desktop user has allowed it, on the
// thread that asked, so the worker of the client asks, reads and ends. Until
// then, and after a refusal, the program gets silence at the usual pace, as
// from a muted microphone. A refusal counts until the program ends: programs
// open a device that failed again and again, and each time would ask anew.
#ifdef _M_IX86
u32 wxe_call(u32, u32, u32, u32, u32);
static u32 sound_service(u32 op, void *data, u32 bytes) { return wxe_call(0x2e4, op, (uintptr_t)data, bytes, 0); }
#else
DISPATCH_IMPORT u32 WxePlayback(u32, const void *, u32);
static u32 sound_service(u32 op, void *data, u32 bytes) { return WxePlayback(op, data, bytes); }
#endif
// The services for the sound of the system follow in the same order.
enum { MIC_PRESENT = 10, SOURCE_ASK = 11, SOURCE_READ = 12, SOURCE_END = 13, SYSTEM = 3, SOURCE_RATE = 48000, PACKET = 480, SILENT = 2,
       DISCONTINUITY = 1,
       PAUSE = 1, // instead of a number of bytes: nobody plays
       // How long sound may be late, in ms, before silence takes its place. A
       // microphone sends pieces of up to 100 ms. An output that stops for a
       // moment, as on a busy host of a virtual machine, catches up afterwards:
       // silence would tear a hole and move all later sound behind the picture.
       LATE = 100, LATE_SYSTEM = 500 };
static int refused[2]; // microphone, system

static int microphone_ready(void) { return sound_service(MIC_PRESENT, NULL, 0) == 1; }

static int64_t time_100ns(void) {
    int64_t now, rate;
    QueryPerformanceCounter(&now);
    QueryPerformanceFrequency(&rate);
    u64 seconds = (u64)now, part = (u64)divide(&seconds, (u32)rate) * 10000000;
    divide(&part, (u32)rate);
    return (int64_t)(seconds * 10000000 + part);
}

// One period of 48 kHz stereo becomes one packet at the rate of the client. Lock held.
static void capture_packet(Object *o, const int16_t *sound) {
    u32 scaled = PACKET * o->rate + o->remainder, n = scaled / SOURCE_RATE;
    o->remainder = scaled % SOURCE_RATE;
    if (o->packets == o->packet_limit) { // the program is late, the oldest goes
        if (o->reserved) { // it is being read
            o->lost = 1;
            o->written += n;
            return;
        }
        o->first = (o->first + 1) % o->packet_limit;
        --o->packets;
        o->lost = 1;
    }
    u32 slot = (o->first + o->packets) % o->packet_limit;
    Packet *p = &o->packet[slot];
    // Several packets can arrive at once. Their times are one period apart, and
    // the clock pulls them gently.
    int64_t now = time_100ns(), behind = now - o->due;
    int64_t when = o->due && behind < 6000000 && behind > -6000000 ? o->due + (behind >> 5) : now;
    o->due = when + 100000;
    *p = (Packet){.frames = n, .flags = (sound ? 0 : SILENT) | (o->lost ? DISCONTINUITY : 0), .position = o->written,
                  .when = (u64)when};
    o->lost = 0;
    u8 *out = o->buffer + slot * PACKET * o->align;
    float gain = o->session->mute ? 0 : o->session->volume;
    for (u32 i = 0; i < n; ++i) {
        u32 at = i * PACKET, k = at / n, part = at % n, next = k + 1 < PACKET ? k + 1 : k;
        int32_t s[2] = {0, 0};
        for (u32 c = 0; sound && c < 2; ++c)
            s[c] = (int32_t)((sound[k * 2 + c] * (int32_t)(n - part) + sound[next * 2 + c] * (int32_t)part) / (int32_t)n * gain);
        if (o->channels == 1) s[0] = (s[0] + s[1]) / 2;
        for (u32 c = 0; c < o->channels; ++c) {
            if (o->tag == FLOAT) ((float *)out)[i * o->channels + c] = (float)s[c] / 32768;
            else ((int16_t *)out)[i * o->channels + c] = (int16_t)s[c];
        }
    }
    o->written += n;
    ++o->packets;
}

static u32 API capture_work(void *data) {
    Object *o = data;
    int16_t sound[PACKET * 2];
    u32 have = 0, last = GetTickCount(), retry = last;
    int asked = 0, quiet = 0, system = o->flow != CAPTURE_FLOW, *no = &refused[system];
    u32 service = system ? SYSTEM : 0;
    for (;;) {
        u32 now = GetTickCount();
        enter(o);
        int running = o->running;
        if (!running) o->worker = 0;
        leave(o, 0);
        if (!running) {
            if (asked) sound_service(service + SOURCE_END, NULL, 0);
            release(o);
            return 0;
        }
        // Another program may record at the moment. Look again each second.
        if (!asked && (int)(now - retry) >= 0 && !__atomic_load_n(no, __ATOMIC_ACQUIRE)) {
            asked = sound_service(service + SOURCE_ASK, NULL, 0) == 0;
            retry = now + 1000;
        }
        int delivered = 0, paused = 0;
        // The rest of a pause comes before the sound that follows it.
        int pausing = system && quiet && now - last >= 10;
        for (int turn = 0; asked && !pausing && turn < 8; ++turn) {
            u32 got = sound_service(service + SOURCE_READ, (u8 *)sound + have, sizeof sound - have);
            if (got == UINT32_MAX) { // refused, ended by the user, or the device is gone
                __atomic_store_n(no, 1, __ATOMIC_RELEASE);
                asked = o->heard = 0;
                have = 0;
                break;
            }
            if (got == PAUSE) paused = 1;
            if (got <= PAUSE) break;
            last = now;
            quiet = 0;
            o->heard = 1;
            if ((have += got) < sizeof sound) continue;
            have = 0;
            enter(o);
            capture_packet(o, sound);
            leave(o, 0);
            delivered = 1;
        }
        // Silence replaces sound that does not come, not more at once than
        // the program can take.
        if (now - last > 1000) last = now - 1000;
        u32 wait = !asked || !o->heard || paused || (system && quiet) ? 10 : system ? LATE_SYSTEM : LATE;
        for (int turn = 0; now - last >= wait && turn < 8; ++turn, last += 10) {
            // The end of the last sound first
            if (have) __builtin_memset((u8 *)sound + have, 0, sizeof sound - have);
            enter(o);
            capture_packet(o, have ? sound : NULL);
            leave(o, 0);
            have = 0;
            delivered = quiet = 1;
        }
        uintptr_t event = o->event;
        if (delivered && event) SetEvent(event);
        Sleep(5);
    }
}

// Lock held, the format is checked.
static u32 capture_open(Object *o, const Format *f, u32 frames) {
    o->packet_limit = frames / PACKET + 2;
    o->capacity = o->packet_limit * PACKET;
    o->buffer = calloc(o->capacity, f->align);
    o->packet = calloc(o->packet_limit, sizeof *o->packet);
    if (o->buffer && o->packet) return 0;
    free(o->buffer), free(o->packet);
    o->buffer = NULL, o->packet = NULL;
    return OOM;
}
static u32 capture_waiting(Object *o) {
    u32 frames = 0;
    for (u32 i = 0; i < o->packets; ++i) frames += o->packet[(o->first + i) % o->packet_limit].frames;
    return frames;
}

// IAudioCaptureClient
static u32 API capture_get(Object *s, void **out, u32 *frames, u32 *flags, u64 *position, u64 *when) {
    Object *o = s->client;
    if (!out || !frames || !flags) return POINTER;
    *out = NULL, *frames = 0, *flags = 0;
    enter(o);
    if (o->reserved) return leave(o, OUT_OF_ORDER);
    if (!o->packets) return leave(o, 0x08890001u); // AUDCLNT_S_BUFFER_EMPTY
    const Packet *p = &o->packet[o->first];
    *out = o->buffer + o->first * PACKET * o->align;
    *frames = o->reserved = p->frames;
    *flags = p->flags;
    if (position) *position = p->position;
    if (when) *when = p->when;
    return leave(o, 0);
}
static u32 API capture_release(Object *s, u32 frames) {
    Object *o = s->client;
    enter(o);
    if (!o->reserved) return leave(o, frames ? OUT_OF_ORDER : 0);
    if (frames && frames != o->reserved) return leave(o, BAD_SIZE); // all of it or nothing
    o->reserved = 0;
    if (frames) {
        o->first = (o->first + 1) % o->packet_limit;
        --o->packets;
    }
    return leave(o, 0);
}
static u32 API capture_next(Object *s, u32 *frames) {
    Object *o = s->client;
    if (!frames) return POINTER;
    enter(o);
    *frames = o->packets ? o->packet[o->first].frames : 0;
    return leave(o, 0);
}
