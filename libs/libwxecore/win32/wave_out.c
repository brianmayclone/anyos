// SPDX-License-Identifier: MIT
// waveOut for PE32 and PE32+. Up to 16 outputs are mixed into one stream for
// the sound queue of the process. Hold the lock only for metadata and
// nonblocking writes, never while waiting for playback.
#include "sound_mixer.h"
#include "divide64.h"
#define CALL __stdcall
typedef uintptr_t Handle;
typedef uint8_t byte;
DISPATCH_IMPORT int CALL SetThreadPriority(Handle, int);
DISPATCH_IMPORT Handle CALL CreateThread(void *, size_t, u32(CALL *)(void *), void *, u32, u32 *);
DISPATCH_IMPORT int CALL SetEvent(Handle);
DISPATCH_IMPORT Handle CALL LoadLibraryW(const u16 *);
DISPATCH_IMPORT void *CALL GetProcAddress(Handle, const char *);
#ifdef _M_IX86
int playback_ready(void);
#else
static int playback_ready(void) { return WxePlayback(4, NULL, 0) == 1; }
#endif

typedef struct {
    u16 tag, channels;
    u32 rate, bytes;
    u16 align, bits;
} Format;
typedef struct Header {
    char *data;
    u32 size, recorded;
    Handle user;
    u32 flags, loops;
    struct Header *next;
    Handle reserved;
} Header;
enum { DONE = 1, PREPARED = 2, LOOPS = 12, QUEUED = 16, MAX = 64, RATE = 48000 };
enum {
    BADDEVICE = 2, ALLOCATED = 4, BADHANDLE = 5, NODRIVER = 6, NOMEM = 7, UNSUPPORTED = 8,
    BADPARAM = 11, BADFORMAT = 32, PLAYING = 33, UNPREPARED = 34
};
enum { OPENED = 0x3bb, CLOSED = 0x3bc, FINISHED = 0x3bd };
enum { QUERY = 1, HINTS = 14, TO_WINDOW = 0x10000, TO_THREAD = 0x20000, TO_FUNCTION = 0x30000, TO_EVENT = 0x50000,
       TARGET = 0x70000 };
typedef void(CALL *WaveCallback)(Handle, u32, Handle, Handle, Handle);
// WAITING keeps the delay short, so that a new sound soon joins the mix.
enum { VOICES = 16, BATCH = 512, WAITING = 2048 };
#define FULL UINT32_MAX // volume
typedef struct {
    Header *buffers[MAX];
    u32 head, count, offset, written;
    u32 rate, align, channels, phase;
    uint64_t end[MAX], last; // positions in the stream
    u32 played;              // source frames in the stream
    u32 volume;              // left in the low half
    Handle id, target, instance;
    u32 kind;
    int notifying, resetting, paused;
} Voice;
static Voice voices[VOICES];
static int running;
static uint64_t frames;
static int mix[BATCH * 2];
static int16_t stereo[BATCH * 2];
static u32 lock, serial, device_volume = FULL;

static Voice *find(Handle id) {
    for (u32 i = 0; i < VOICES; ++i)
        if (voices[i].id == id) return &voices[i];
    return NULL;
}
static void enter(void) {
    while (__atomic_exchange_n(&lock, 1, __ATOMIC_ACQUIRE)) Sleep(1);
}
static u32 leave(u32 result) {
    __atomic_store_n(&lock, 0, __ATOMIC_RELEASE);
    return result;
}

static void post(const char *function, Voice *v, u32 code, Header *header) {
    Handle user = LoadLibraryW(L"user32.dll");
    int(CALL *send)(Handle, u32, Handle, Handle) = user ? GetProcAddress(user, function) : NULL;
    if (send) send(v->target, code, v->id, (Handle)header);
}
// Runs outside the lock. The guard keeps the output open meanwhile.
static void notify(Voice *v, u32 code, Header *header) {
    if (!v->kind) return;
    v->notifying++;
    leave(0);
    if (v->kind == TO_EVENT) SetEvent(v->target);
    else if (v->kind == TO_FUNCTION) ((WaveCallback)v->target)(v->id, code, v->instance, (Handle)header, 0);
    else post(v->kind == TO_WINDOW ? "PostMessageW" : "PostThreadMessageW", v, code, header);
    enter();
    v->notifying--;
}
static void complete(Voice *v) {
    Header *h = v->buffers[v->head];
    v->head = (v->head + 1) % MAX;
    v->count--;
    __atomic_store_n(&h->flags, (h->flags & ~(u32)QUEUED) | DONE, __ATOMIC_RELEASE);
    notify(v, FINISHED, h);
}
static void reset(Voice *v) {
    v->resetting = 1;
    while (v->count) complete(v);
    v->offset = v->written = v->head = v->phase = v->played = 0;
    v->last = 0;
    v->resetting = v->paused = 0;
}

// A paused output still waits for the end of what it has handed over.
static int busy(const Voice *v) { return v->count && !v->resetting && (!v->paused || v->written); }
static int active(void) {
    for (u32 i = 0; i < VOICES; ++i)
        if (busy(&voices[i])) return 1;
    return 0;
}
static Header *next_buffer(Voice *v) {
    if (v->resetting || v->paused || v->written >= v->count) return NULL;
    return v->buffers[(v->head + v->written) % MAX];
}
static int sample(const Voice *v, const char *frame, u32 channel) {
    if (v->channels == 1) channel = 0;
    if (v->align == v->channels) return ((int)((const byte *)frame)[channel] - 128) * 256;
    int16_t value;
    __builtin_memcpy(&value, frame + channel * 2, 2);
    return value;
}
static int scaled(int value, u32 volume, u32 channel) {
    return value * (int)((volume >> (16 * channel) & 0xffff) + 1) >> 16;
}

// The phase counts 1/48000ths of a source frame. It keeps the remainder
// across buffers and only advances after a successful write.
static u32 submit(void) {
    u32 count = BATCH;
    int ready = 0;
    for (u32 i = 0; i < VOICES; ++i) {
        Voice *v = &voices[i];
        Header *h = next_buffer(v);
        if (!h) continue;
        uint64_t remaining = (uint64_t)((h->size - v->offset) / v->align) * RATE - v->phase + v->rate - 1;
        divide(&remaining, v->rate);
        if (remaining < count) count = (u32)remaining;
        ready = 1;
    }
    if (!ready) return 0;
    for (u32 j = 0; j < count * 2; ++j) mix[j] = 0;
    for (u32 i = 0; i < VOICES; ++i) {
        Voice *v = &voices[i];
        Header *h = next_buffer(v);
        if (!h) continue;
        u32 samples = (h->size - v->offset) / v->align, pos = v->phase;
        for (u32 j = 0; j < count; ++j, pos += v->rate) {
            u32 index = pos / RATE;
            int part = (int)(pos % RATE);
            const char *a = h->data + v->offset + index * v->align;
            const char *b = index + 1 < samples ? a + v->align : a;
            for (u32 c = 0; c < 2; ++c) {
                int value = (sample(v, a, c) * (RATE - part) + sample(v, b, c) * part) / RATE;
                mix[j * 2 + c] += scaled(scaled(value, v->volume, c), device_volume, c);
            }
        }
    }
    for (u32 j = 0; j < count * 2; ++j) stereo[j] = (int16_t)(mix[j] > 32767 ? 32767 : mix[j] < -32768 ? -32768 : mix[j]);
    u32 taken = sound_add(stereo, count);
    if (taken == SOUND_FAILED) return taken;
    frames += taken;
    for (u32 i = 0; i < VOICES; ++i) {
        Voice *v = &voices[i];
        Header *h = next_buffer(v);
        if (!h) continue;
        u32 pos = v->phase + taken * v->rate;
        v->offset += pos / RATE * v->align;
        v->played += pos / RATE;
        v->phase = pos % RATE;
        v->last = frames;
        if (v->offset == h->size) {
            v->end[(v->head + v->written) % MAX] = frames;
            v->offset = 0;
            ++v->written;
        }
    }
    return taken;
}

static u32 CALL pump(void *unused) {
    enum { PATIENCE = 2000 }; // rounds of two milliseconds
    u32 stalled = 0;
    (void)unused;
    for (;;) {
        enter();
        if (!active()) {
            running = 0;
            return leave(0);
        }
        u32 pending = sound_pending(), accepted = 0;
        if (pending != SOUND_FAILED) {
            for (u32 i = 0; i < VOICES; ++i) {
                Voice *v = &voices[i];
                while (!v->resetting && v->written && v->end[v->head] + pending <= frames) {
                    --v->written;
                    complete(v);
                    stalled = 0;
                }
            }
            if (sound_waiting() < WAITING) accepted = submit();
        }
        if (pending == SOUND_FAILED || accepted == SOUND_FAILED || (!accepted && ++stalled >= PATIENCE)) {
            sound_drop();
            for (u32 i = 0; i < VOICES; ++i)
                if (busy(&voices[i])) reset(&voices[i]);
            stalled = 0;
        } else if (accepted) {
            stalled = 0;
        }
        leave(0);
        if (!accepted) Sleep(2);
    }
}
static int start(void) {
    if (running || !active()) return 1;
    Handle thread = CreateThread(NULL, 0, pump, NULL, 0, NULL);
    if (thread) SetThreadPriority(thread, 2); // before the picture, as on Windows
    if (!thread) return 0;
    dispatch_close(thread);
    return running = 1;
}

// The same ASCII strings fit the ANSI and Unicode entry points.
// MMSYSERR codes 0..21 and WAVERR codes 32..35 are separate ranges.
static u32 wave_error_text(u32 error, void *out, u32 capacity, int wide) {
    static const char *const messages[] = {
        "No error.", "Multimedia operation failed.", "Invalid audio device ID.",
        "Audio output is disabled.", "The device is in use.", "Invalid device handle.",
        "No audio driver is available.", "Insufficient memory.", "Unsupported operation.",
        "Invalid error number.", "Invalid flags.", "Invalid parameter.",
        "The handle is busy.", "Invalid alias.", "Invalid registry database.",
        "Registry key not found.", "Registry read failed.", "Registry write failed.",
        "Registry deletion failed.", "Registry value not found.", "No driver callback.",
        "More data is available."
    };
    static const char *const wave[] = {
        "Unsupported audio format.", "Audio is still playing.",
        "The audio buffer is not prepared.", "The audio device is synchronous."
    };
    if (!capacity) return 0;
    if (!out) return BADPARAM;
    const char *text;
    if (error < sizeof messages / sizeof *messages) text = messages[error];
    else if (error - BADFORMAT < sizeof wave / sizeof *wave) text = wave[error - BADFORMAT];
    else return 9; // MMSYSERR_BADERRNUM
    u32 i = 0;
    while (i + 1 < capacity && text[i]) {
        if (wide) ((u16 *)out)[i] = (u16)text[i];
        else ((char *)out)[i] = text[i];
        ++i;
    }
    if (wide) ((u16 *)out)[i] = 0;
    else ((char *)out)[i] = 0;
    return 0;
}

u32 WIN(waveOutGetErrorTextA, 12) waveOutGetErrorTextA(u32 error, char *out, u32 capacity) {
    return wave_error_text(error, out, capacity, 0);
}

u32 WIN(waveOutGetErrorTextW, 12) waveOutGetErrorTextW(u32 error, u16 *out, u32 capacity) {
    return wave_error_text(error, out, capacity, 1);
}

u32 WIN(waveOutGetNumDevs, 0) waveOutGetNumDevs(void) { return playback_ready() != 0; }

// PCM with 8 and 16 bits, mono and stereo, at 11.025, 22.05, 44.1 and 48 kHz
enum { FORMATS = 0xffff, SUPPORT = 4 | 8 | 0x20 }; // volume, per channel, exact position
#define DESCRIPTION(type) struct { u16 maker, product; u32 version; type name[32]; u32 formats; u16 channels, reserved; u32 support; }
static u32 describe(Handle device, void *caps, u32 bytes, const void *text, u32 size) {
    if (!caps || !bytes) return BADPARAM;
    if (!waveOutGetNumDevs()) return NODRIVER;
    enter();
    int valid = !device || device == (Handle)-1 || device == UINT32_MAX || find(device);
    leave(0);
    if (!valid) return BADDEVICE;
    for (u32 i = 0; i < bytes && i < size; ++i) ((byte *)caps)[i] = ((const byte *)text)[i];
    return 0;
}
u32 WIN(waveOutGetDevCapsW, 12) waveOutGetDevCapsW(Handle device, void *caps, u32 bytes) {
    static const DESCRIPTION(u16) text = {0, 0, 0x100, L"anyOS Audio", FORMATS, 2, 0, SUPPORT};
    return describe(device, caps, bytes, &text, sizeof text);
}
u32 WIN(waveOutGetDevCapsA, 12) waveOutGetDevCapsA(Handle device, void *caps, u32 bytes) {
    static const DESCRIPTION(char) text = {0, 0, 0x100, "anyOS Audio", FORMATS, 2, 0, SUPPORT};
    return describe(device, caps, bytes, &text, sizeof text);
}

u32 WIN(waveOutOpen, 24) waveOutOpen(Handle *result, u32 device, const Format *f, Handle target, Handle instance, u32 flags) {
    if (device && device != UINT32_MAX) return BADDEVICE;
    if (!f || (!result && !(flags & QUERY))) return BADPARAM;
    if (f->tag != 1 || f->rate < 8000 || f->rate > RATE || (f->channels != 1 && f->channels != 2) ||
        (f->bits != 8 && f->bits != 16) || f->align != f->channels * f->bits / 8 || f->bytes != f->rate * f->align)
        return BADFORMAT;
    if (!waveOutGetNumDevs()) return NODRIVER;
    if (flags & QUERY) return 0;
    u32 kind = flags & TARGET;
    if (flags & ~(u32)(TARGET | HINTS) ||
        (kind && kind != TO_WINDOW && kind != TO_THREAD && kind != TO_FUNCTION && kind != TO_EVENT))
        return UNSUPPORTED;
    if (kind && !target) return BADPARAM;
    enter();
    Voice *v = find(0);
    if (!v) return leave(ALLOCATED);
    v->rate = f->rate, v->align = f->align, v->channels = f->channels;
    v->phase = v->played = 0, v->last = 0, v->paused = 0;
    v->volume = FULL;
    v->kind = kind, v->target = target, v->instance = instance;
    *result = v->id = 0x57000000 | (++serial & 0xffffff);
    notify(v, OPENED, NULL);
    return leave(0);
}
// The output with this handle, with the lock held
static Voice *take(Handle id) {
    enter();
    return id ? find(id) : NULL;
}
u32 WIN(waveOutClose, 4) waveOutClose(Handle id) {
    Voice *v = take(id);
    if (!v) return leave(BADHANDLE);
    if (v->count || v->notifying || v->resetting) return leave(PLAYING);
    v->resetting = 1;
    notify(v, CLOSED, NULL);
    v->resetting = 0;
    v->id = v->target = v->instance = 0, v->kind = 0;
    return leave(0);
}
u32 WIN(waveOutReset, 4) waveOutReset(Handle id) {
    Voice *v = take(id);
    if (!v) return leave(BADHANDLE);
    if (v->notifying || v->resetting) return leave(PLAYING);
    reset(v);
    if (!active()) sound_drop();
    return leave(0);
}
u32 WIN(waveOutPause, 4) waveOutPause(Handle id) {
    Voice *v = take(id);
    if (!v) return leave(BADHANDLE);
    v->paused = 1;
    return leave(0);
}
u32 WIN(waveOutRestart, 4) waveOutRestart(Handle id) {
    Voice *v = take(id);
    if (!v) return leave(BADHANDLE);
    v->paused = 0;
    return leave(start() ? 0 : NOMEM);
}

static u32 update(Handle id, Header *h, u32 size, int prepare) {
    if (!take(id)) return leave(BADHANDLE);
    if (!h || size < sizeof *h) return leave(BADPARAM);
    if (h->flags & QUEUED) return leave(PLAYING);
    h->flags = prepare ? h->flags | PREPARED : h->flags & ~(u32)PREPARED;
    return leave(0);
}
u32 WIN(waveOutPrepareHeader, 12) waveOutPrepareHeader(Handle id, Header *h, u32 size) { return update(id, h, size, 1); }
u32 WIN(waveOutUnprepareHeader, 12) waveOutUnprepareHeader(Handle id, Header *h, u32 size) { return update(id, h, size, 0); }
u32 WIN(waveOutWrite, 12) waveOutWrite(Handle id, Header *h, u32 size) {
    Voice *v = take(id);
    if (!v) return leave(BADHANDLE);
    if (!h || size < sizeof *h || !h->data || !h->size || h->size % v->align) return leave(BADPARAM);
    if (!(h->flags & PREPARED)) return leave(UNPREPARED);
    if (h->flags & QUEUED || v->resetting) return leave(PLAYING);
    if (h->flags & LOOPS) return leave(UNSUPPORTED);
    if (v->count == MAX) return leave(NOMEM);
    u32 before = h->flags;
    h->flags = (before & ~(u32)DONE) | QUEUED;
    v->buffers[(v->head + v->count++) % MAX] = h;
    if (start()) return leave(0);
    --v->count;
    h->flags = before;
    return leave(NOMEM);
}

typedef struct { u32 type, value, rest; } Time;
u32 WIN(waveOutGetPosition, 12) waveOutGetPosition(Handle id, Time *out, u32 size) {
    enum { MILLISECONDS = 1, SAMPLES = 2, BYTES = 4 };
    Voice *v = take(id);
    if (!v) return leave(BADHANDLE);
    if (!out || size < sizeof *out) return leave(BADPARAM);
    u32 pending = sound_pending();
    uint64_t heard = pending == SOUND_FAILED ? frames : frames - pending, ahead = v->last > heard ? v->last - heard : 0;
    ahead *= v->rate;
    divide(&ahead, RATE);
    u32 now = ahead < v->played ? v->played - (u32)ahead : 0;
    if (out->type == MILLISECONDS) {
        uint64_t time = (uint64_t)now * 1000;
        divide(&time, v->rate);
        out->value = (u32)time;
    } else if (out->type == SAMPLES) {
        out->value = now;
    } else { // Other units are answered in bytes, and the type says so.
        out->type = BYTES;
        out->value = now * v->align;
    }
    return leave(0);
}
// The first parameter is an output or the number of the device.
u32 WIN(waveOutSetVolume, 8) waveOutSetVolume(Handle id, u32 volume) {
    Voice *v = take(id);
    if (!v && id && id != UINT32_MAX) return leave(BADHANDLE);
    *(v ? &v->volume : &device_volume) = volume;
    return leave(0);
}
u32 WIN(waveOutGetVolume, 8) waveOutGetVolume(Handle id, u32 *volume) {
    Voice *v = take(id);
    if (!v && id && id != UINT32_MAX) return leave(BADHANDLE);
    if (!volume) return leave(BADPARAM);
    *volume = v ? v->volume : device_volume;
    return leave(0);
}
u32 WIN(waveOutGetID, 8) waveOutGetID(Handle id, u32 *device) {
    if (!take(id)) return leave(BADHANDLE);
    if (!device) return leave(BADPARAM);
    *device = 0;
    return leave(0);
}
// Messages for a driver. There is no driver that could answer.
u32 WIN(waveOutMessage, 16) waveOutMessage(Handle id, u32 code, Handle first, Handle second) {
    return (void)id, (void)code, (void)first, (void)second, UNSUPPORTED;
}
