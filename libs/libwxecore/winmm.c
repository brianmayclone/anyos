// SPDX-License-Identifier: MIT
// PE32+ waveOut. One process owns one kernel mixer FIFO. Hold the lock only
// for metadata and nonblocking writes, never while waiting for playback.
#include <stdint.h>
#define IMPORT __declspec(dllimport)
#define API __declspec(dllexport) unsigned
typedef uintptr_t Handle;
typedef unsigned U;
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
static struct {
    Header *buffers[MAX];
    U head, count, offset, written;
    uint64_t frames, end[MAX];
    Handle id, event;
    WaveCallback callback;
    Handle instance;
    int running, notifying, resetting;
} out;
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
static void notify(U code, Header *header) {
    if (out.event)
        SetEvent(out.event);
    if (!out.callback)
        return;
    WaveCallback fn = out.callback;
    Handle id = out.id, instance = out.instance;
    out.notifying++;
    leave(0);
    fn(id, code, instance, (Handle)header, 0);
    enter();
    out.notifying--;
}
static void complete(void) {
    Header *h = out.buffers[out.head];
    out.head = (out.head + 1) % MAX;
    out.count--;
    __atomic_store_n(&h->flags, (h->flags & ~QUEUED) | DONE, __ATOMIC_RELEASE);
    notify(0x3bd, h); // WOM_DONE
}
static void reset(void) {
    out.resetting = 1;
    WxePlayback(0, 0, 0);
    while (out.count)
        complete();
    out.offset = out.written = out.head = 0;
    out.frames = 0;
    out.resetting = 0;
}

static U pump(void *unused) {
    U stalled = 0;
    (void)unused;
    for (;;) {
        enter();
        if (out.resetting) {
            leave(0);
            Sleep(1);
            continue;
        }
        if (!out.count) {
            out.running = 0;
            return leave(0);
        }
        // Keep subsequent headers in flight to avoid gaps at buffer boundaries.
        U pending = WxePlayback(5, 0, 0);
        if (pending == UINT32_MAX) {
            reset();
            leave(0);
            continue;
        }
        while (out.written && out.end[out.head] + pending <= out.frames) {
            --out.written;
            complete();
            stalled = 0;
        }
        U accepted = 0;
        if (out.written < out.count) {
            U index = (out.head + out.written) % MAX;
            Header *h = out.buffers[index];
            U n = h->size - out.offset;
            if (n > 16384)
                n = 16384;
            accepted = WxePlayback(1, h->data + out.offset, n);
            if (accepted > n || accepted % 4) {
                reset();
                leave(0);
                continue;
            }
            out.frames += accepted / 4;
            out.offset += accepted;
            if (out.offset == h->size) {
                out.end[index] = out.frames;
                out.offset = 0;
                ++out.written;
            }
        }
        if (accepted)
            stalled = 0;
        else if (++stalled >= 2000) {
            reset();
            stalled = 0;
        }
        leave(0);
        if (!accepted)
            Sleep(2);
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
    int valid = !device || device == out.id;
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
    } description = {0, 0, 0x100, L"anyOS Audio", 0x8000, 2, 0, 0};
    // WAVE_FORMAT_48S16, without device volume or pitch controls.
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
    if (f->tag != 1 || f->rate != 48000 || f->channels != 2 || f->bits != 16 || f->align != 4 ||
        f->bytes != 192000)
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
    if (out.id)
        return leave(ALLOCATED);
    out.event = flags == 0x50000 ? callback : 0;
    out.callback = flags == 0x30000 ? (WaveCallback)callback : 0;
    out.instance = instance;
    *result = out.id = 0x57000000 | (++serial & 0xffffff);
    notify(0x3bb, 0); // WOM_OPEN
    return leave(0);
}
API waveOutClose(Handle id) {
    enter();
    if (!id || id != out.id)
        return leave(BADHANDLE);
    if (out.count || out.notifying || out.resetting)
        return leave(PLAYING);
    out.resetting = 1;
    notify(0x3bc, 0); // WOM_CLOSE
    out.resetting = 0;
    out.callback = 0;
    out.id = out.event = out.instance = 0;
    return leave(0);
}
API waveOutReset(Handle id) {
    enter();
    if (!id || id != out.id)
        return leave(BADHANDLE);
    if (out.notifying || out.resetting)
        return leave(PLAYING);
    reset();
    return leave(0);
}
static U update(Handle id, Header *h, U size, int prepare) {
    enter();
    if (!id || id != out.id)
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
    if (!id || id != out.id)
        return leave(BADHANDLE);
    if (!h || size < sizeof(*h) || !h->data || !h->size || h->size % 4)
        return leave(BADPARAM);
    if (!(h->flags & PREPARED))
        return leave(UNPREPARED);
    if (h->flags & QUEUED)
        return leave(PLAYING);
    if (h->flags & 12)
        return leave(UNSUPPORTED);
    if (out.resetting)
        return leave(PLAYING);
    if (out.count == MAX)
        return leave(NOMEM);
    if (!out.running) {
        Handle thread = CreateThread(0, 0, pump, 0, 0, 0);
        if (!thread)
            return leave(NOMEM);
        CloseHandle(thread);
        out.running = 1;
    }
    h->flags = (h->flags & ~DONE) | QUEUED;
    out.buffers[(out.head + out.count++) % MAX] = h;
    return leave(0);
}
