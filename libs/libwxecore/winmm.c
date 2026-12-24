// SPDX-License-Identifier: MIT
// PE32+ waveOut. One process owns one kernel mixer FIFO. Hold the lock only
// for metadata and nonblocking writes, never while waiting for playback.
#include <stdint.h>
#define IMPORT __declspec(dllimport)
#define API __declspec(dllexport) unsigned
typedef uintptr_t Handle;
typedef unsigned U;
typedef uint32_t u32;
#define WIN(name, bytes) __declspec(dllexport)
#include "win32/timer_period.h"
IMPORT U WxePlayback(U, const void *, U);
IMPORT Handle CreateThread(void *, Handle, U (*)(void *), void *, U, U *);
IMPORT int CloseHandle(Handle);
IMPORT int SetEvent(Handle);
IMPORT void Sleep(U);

typedef struct {
    uint16_t tag, channels;
    U rate, bytes;
    uint16_t align, bits;
} Format;
typedef struct Header {
    char *data;
    U size, recorded;
    Handle user;
    U flags, loops;
    struct Header *next;
    Handle reserved;
} Header;
enum { DONE = 1, PREPARED = 2, QUEUED = 16, MAX = 64 };
enum {
    BADDEVICE = 2,
    ALLOCATED = 4,
    BADHANDLE = 5,
    NODRIVER = 6,
    NOMEM = 7,
    UNSUPPORTED = 8,
    BADPARAM = 11,
    BADFORMAT = 32,
    PLAYING = 33,
    UNPREPARED = 34
};
typedef void (*WaveCallback)(Handle, U, Handle, Handle, Handle);
enum { VOICES = 16, BATCH = 512 };
typedef struct {
    Header *buffers[MAX];
    U head, count, offset, written;
    U rate, align, phase;
    uint64_t end[MAX];
    Handle id, event;
    WaveCallback callback;
    Handle instance;
    int notifying, resetting;
} Voice;
static Voice voices[VOICES];
static int running;
static uint64_t frames;
static int mix[BATCH * 2];
static int16_t stereo[BATCH * 2];

static Voice *find(Handle id) {
    for (U i = 0; i < VOICES; ++i)
        if (voices[i].id == id)
            return &voices[i];
    return 0;
}
static U lock, serial;
static void enter(void) {
    while (__atomic_exchange_n(&lock, 1, __ATOMIC_ACQUIRE))
        Sleep(1);
}
static U leave(U result) {
    __atomic_store_n(&lock, 0, __ATOMIC_RELEASE);
    return result;
}
// Deliver callbacks on the user stack, outside the queue lock. The playing
// guard keeps the handle alive until the last notification returns.
static void notify(Voice *out, U code, Header *header) {
    if (out->event)
        SetEvent(out->event);
    if (!out->callback)
        return;
    WaveCallback fn = out->callback;
    Handle id = out->id, instance = out->instance;
    out->notifying++;
    leave(0);
    fn(id, code, instance, (Handle)header, 0);
    enter();
    out->notifying--;
}
static void complete(Voice *out) {
    Header *h = out->buffers[out->head];
    out->head = (out->head + 1) % MAX;
    out->count--;
    __atomic_store_n(&h->flags, (h->flags & ~QUEUED) | DONE, __ATOMIC_RELEASE);
    notify(out, 0x3bd, h); // WOM_DONE
}
static void reset(Voice *out) {
    out->resetting = 1;

    while (out->count)
        complete(out);
    out->offset = out->written = out->head = 0;
    out->phase = 0;
    out->resetting = 0;
}

static int active(void) {
    for (U i = 0; i < VOICES; ++i)
        if (voices[i].count && !voices[i].resetting)
            return 1;
    return 0;
}

static Header *next_buffer(Voice *v) {
    if (v->resetting || v->written >= v->count) return 0;
    return v->buffers[(v->head + v->written) % MAX];
}

// Position is in 1/48000ths of a source frame. Keep the fractional
// remainder across buffers and only advance after a successful write.
static U submit(void) {
    U count = BATCH;
    int ready = 0;
    for (U i = 0; i < VOICES; ++i) {
        Voice *v = &voices[i];
        Header *h = next_buffer(v);
        if (!h) continue;
        U samples = (h->size - v->offset) / v->align;
        uint64_t remaining = ((uint64_t)samples * 48000 - v->phase + v->rate - 1) / v->rate;
        if (remaining < count) count = (U)remaining;
        ready = 1;
    }
    if (!ready) return 0;
    for (U j = 0; j < count * 2; ++j) mix[j] = 0;
    for (U i = 0; i < VOICES; ++i) {
        Voice *v = &voices[i];
        Header *h = next_buffer(v);
        if (!h) continue;
        U samples = (h->size - v->offset) / v->align;
        U pos = v->phase;
        for (U j = 0; j < count; ++j, pos += v->rate) {
            U index = pos / 48000, fraction = pos % 48000;
            const char *a = h->data + v->offset + index * v->align;
            const char *b = index + 1 < samples ? a + v->align : a;
            for (U c = 0; c < 2; ++c) {
                U channel = v->align == 2 ? 0 : c * 2;
                int16_t left, right;
                __builtin_memcpy(&left, a + channel, 2);
                __builtin_memcpy(&right, b + channel, 2);
                mix[j * 2 + c] +=
                    (left * (48000 - (int)fraction) + right * (int)fraction) / 48000;
            }
        }
    }
    for (U j = 0; j < count * 2; ++j)
        stereo[j] = mix[j] > 32767 ? 32767 : mix[j] < -32768 ? -32768 : mix[j];
    U bytes = WxePlayback(1, stereo, count * 4);
    if (bytes > count * 4 || bytes % 4) return UINT32_MAX;
    frames += bytes / 4;
    for (U i = 0; i < VOICES; ++i) {
        Voice *v = &voices[i];
        Header *h = next_buffer(v);
        if (!h) continue;
        U pos = v->phase + (bytes / 4) * v->rate;
        v->offset += (pos / 48000) * v->align;
        v->phase = pos % 48000;
        if (v->offset == h->size) {
            v->end[(v->head + v->written) % MAX] = frames;
            v->offset = 0;
            ++v->written;
        }
    }
    return bytes;
}

static U pump(void *unused) {
    U stalled = 0;
    (void)unused;
    for (;;) {
        enter();
        if (!active()) {
            running = 0;
            return leave(0);
        }
        U pending = WxePlayback(5, 0, 0);
        U accepted = 0;
        if (pending != UINT32_MAX) {
            for (U i = 0; i < VOICES; ++i) {
                Voice *v = &voices[i];
                while (!v->resetting && v->written && v->end[v->head] + pending <= frames) {
                    --v->written;
                    complete(v);
                    stalled = 0;
                }
            }
            // Limit queued latency so a newly started sound can join the mix.
            if (pending < 2048) accepted = submit();
        }
        if (pending == UINT32_MAX || accepted == UINT32_MAX || (!accepted && ++stalled >= 2000)) {
            WxePlayback(0, 0, 0);
            for (U i = 0; i < VOICES; ++i)
                if (voices[i].count && !voices[i].resetting) reset(&voices[i]);
            stalled = 0;
        } else if (accepted) {
            stalled = 0;
        }
        leave(0);
        if (!accepted) Sleep(2);
    }
}

API waveOutGetNumDevs(void) {
    return WxePlayback(4, 0, 0) == 1;
}
API waveOutGetDevCapsW(Handle device, void *caps, U bytes) {
    if (!caps || !bytes)
        return BADPARAM;
    if (!waveOutGetNumDevs())
        return NODRIVER;
    enter();
    int valid = !device || find(device) != 0;
    leave(0);
    if (!valid)
        return BADDEVICE;
    static const struct {
        uint16_t manufacturer, product;
        U version;
        uint16_t name[32];
        U formats;
        uint16_t channels, reserved;
        U support;
    } description = {0, 0, 0x100, L"anyOS Audio", 0xcccc, 2, 0, 0};
    // PCM16 mono/stereo at 11.025, 22.05, 44.1 and 48 kHz, without device volume or pitch controls.
    if (bytes > sizeof description)
        bytes = sizeof description;
    for (U i = 0; i < bytes; ++i)
        ((uint8_t *)caps)[i] = ((const uint8_t *)&description)[i];
    return 0;
}
API waveOutOpen(Handle *result, U device, const Format *f, Handle callback, Handle instance, U flags) {
    if (device && device != UINT32_MAX)
        return BADDEVICE;
    if (!f || (!result && !(flags & 1)))
        return BADPARAM;
    if (f->tag != 1 || f->rate < 8000 || f->rate > 48000 ||
        (f->channels != 1 && f->channels != 2) || f->bits != 16 ||
        f->align != 2 * f->channels || f->bytes != f->rate * f->align)
        return BADFORMAT;
    if (!waveOutGetNumDevs())
        return NODRIVER;
    if (flags & 1)
        return 0;
    if (flags != 0 && flags != 0x50000 && flags != 0x30000)
        return UNSUPPORTED;
    if (flags && !callback)
        return BADPARAM;
    enter();
    Voice *out = find(0);
    if (!out)
        return leave(ALLOCATED);
    out->rate = f->rate;
    out->align = f->align;
    out->phase = 0;
    out->event = flags == 0x50000 ? callback : 0;
    out->callback = flags == 0x30000 ? (WaveCallback)callback : 0;
    out->instance = instance;
    *result = out->id = 0x57000000 | (++serial & 0xffffff);
    notify(out, 0x3bb, 0); // WOM_OPEN
    return leave(0);
}
API waveOutClose(Handle id) {
    enter();
    Voice *out = find(id);
    if (!id || !out)
        return leave(BADHANDLE);
    if (out->count || out->notifying || out->resetting)
        return leave(PLAYING);
    out->resetting = 1;
    notify(out, 0x3bc, 0); // WOM_CLOSE
    out->resetting = 0;
    out->callback = 0;
    out->id = out->event = out->instance = 0;
    return leave(0);
}
API waveOutReset(Handle id) {
    enter();
    Voice *out = find(id);
    if (!id || !out)
        return leave(BADHANDLE);
    if (out->notifying || out->resetting)
        return leave(PLAYING);
    reset(out);
    if (!active()) WxePlayback(0, 0, 0);
    return leave(0);
}
static U update(Handle id, Header *h, U size, int prepare) {
    enter();
    Voice *out = find(id);
    if (!id || !out)
        return leave(BADHANDLE);
    if (!h || size < sizeof(*h))
        return leave(BADPARAM);
    if (h->flags & QUEUED)
        return leave(PLAYING);
    if (prepare)
        h->flags |= PREPARED;
    else
        h->flags &= ~PREPARED;
    return leave(0);
}
API waveOutPrepareHeader(Handle id, Header *h, U size) {
    return update(id, h, size, 1);
}
API waveOutUnprepareHeader(Handle id, Header *h, U size) {
    return update(id, h, size, 0);
}
API waveOutWrite(Handle id, Header *h, U size) {
    enter();
    Voice *out = find(id);
    if (!id || !out)
        return leave(BADHANDLE);
    if (!h || size < sizeof(*h) || !h->data || !h->size || h->size % out->align)
        return leave(BADPARAM);
    if (!(h->flags & PREPARED))
        return leave(UNPREPARED);
    if (h->flags & QUEUED)
        return leave(PLAYING);
    if (h->flags & 12)
        return leave(UNSUPPORTED);
    if (out->resetting)
        return leave(PLAYING);
    if (out->count == MAX)
        return leave(NOMEM);
    if (!running) {
        Handle thread = CreateThread(0, 0, pump, 0, 0, 0);
        if (!thread)
            return leave(NOMEM);
        CloseHandle(thread);
        running = 1;
    }
    h->flags = (h->flags & ~DONE) | QUEUED;
    out->buffers[(out->head + out->count++) % MAX] = h;
    return leave(0);
}

// No event sounds yet. Stopping them always succeeds, playing one reports
// failure, as without a sound device.
API PlaySoundW(const uint16_t *name, Handle module, U flags) { return (void)module, (void)flags, !name; }
API PlaySoundA(const char *name, Handle module, U flags) { return (void)module, (void)flags, !name; }
API sndPlaySoundW(const uint16_t *name, U flags) { return (void)flags, !name; }
API sndPlaySoundA(const char *name, U flags) { return (void)flags, !name; }
