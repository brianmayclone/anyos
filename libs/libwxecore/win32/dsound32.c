// SPDX-License-Identifier: MIT
// PE32 DirectSound 8 playback. One worker mixes every playing buffer of the
// process into the native 48 kHz stereo queue. There are no hardware voices,
// effects, capture devices or property sets.
#include "sound_mixer.h"

void *malloc(size_t);
void free(void *);
double pow(double, double);
double sqrt(double);
int __stdcall IsWindow(u32);
u32 __stdcall GetDesktopWindow(void);
int __stdcall SetEvent(u32);
int __stdcall CloseHandle(u32);
u32 __stdcall CreateThread(void *, u32, void *, void *, u32, u32 *);
int __stdcall SetThreadPriority(u32, int);
void __stdcall AcquireSRWLockExclusive(u32 *);
void __stdcall ReleaseSRWLockExclusive(u32 *);

#define CALL __stdcall
#define POINTER 0x80004003u
#define BAD 0x80070057u
#define OOM 0x8007000eu
#define UNSUPPORTED 0x80004001u
#define NO_INTERFACE 0x80004002u
#define DSERR(n) (0x88780000u + (n))
#define CONTROL DSERR(30)
#define INVALID_CALL DSERR(50)
#define PRIORITY DSERR(70)
#define BAD_FORMAT DSERR(100)
#define NO_DRIVER DSERR(120)
#define INITIALIZED DSERR(130)
enum {
    PRIMARY = 1,
    CTRL3D = 0x10,
    CTRLFREQUENCY = 0x20,
    CTRLPAN = 0x40,
    CTRLVOLUME = 0x80,
    CTRLNOTIFY = 0x100,
    CTRLFX = 0x200,
    MUTE_FAR = 0x20000,
    KNOWN = 0x7c3ff | 0x80000,
    RATE = 48000,
    BATCH = 480,
    // Keep about 40 ms ahead of the device, and 20 ms more after each gap in
    // the sound, up to 120 ms. The native FIFO holds 85 ms before the device.
    AHEAD = 1920,
    DEEPER = 960,
    DEEPEST = 5760,
    MAX_BYTES = 0x0fffffff,
    MAX_CHANNELS = 8,
    MAX_EVENTS = 1024
};

typedef struct {
    float x, y, z;
} Vector;
typedef struct {
    u32 size;
    Vector position, velocity, front, top;
    float distance, rolloff, doppler;
} Listener;
typedef struct {
    u32 size;
    Vector position, velocity;
    u32 inside, outside;
    Vector cone;
    int cone_volume;
    float near, far;
    u32 mode;
} Source;
typedef struct {
    u32 offset, event;
} Position;
typedef struct {
    u32 refs, bytes;
    u8 pcm[];
} Storage;
typedef struct Device {
    void *const *vt;
    u32 refs, buffers, level, extended, ready, speakers;
    struct Buffer *primary;
    Listener now, next;
} Device;
typedef struct {
    void *const *vt;
} Face;
typedef struct Buffer {
    Face sound, notify, source, listener;
    u32 refs, flags;
    Device *device;
    Storage *data;
    struct Buffer *link;
    u16 channels, bits;
    u32 rate, frequency, align, mask;
    float fold[MAX_CHANNELS][2]; // share of each channel left and right
    int volume, pan;
    u32 playing, looping;
    uint64_t at; // source frame in 32.32 fixed point
    float left, right;
    Source now, next;
    Position *events;
    u32 event_count;
} Buffer;

static void *const device_vt[12], *const buffer_vt[24], *const notify_vt[4], *const source_vt[21], *const listener_vt[18];
static u32 lock, worker;
static Buffer *active;

static void enter(void) { AcquireSRWLockExclusive(&lock); }
static u32 leave(u32 result) {
    ReleaseSRWLockExclusive(&lock);
    return result;
}
static u32 playback(u32 op, const void *data, u32 bytes) { return wxe_call(0x2e4, op, U(data), bytes, 0); }
static int available(void) { return playback(4, NULL, 0) == 1; }
static int same(const u32 *a, const u32 *b) { return !__builtin_memcmp(a, b, 16); }
static float gain(int hundredths) {
    return hundredths <= -10000 ? 0.0f : (float)pow(10.0, hundredths / 2000.0);
}
static float dot(Vector a, Vector b) { return a.x * b.x + a.y * b.y + a.z * b.z; }
static Vector scale(Vector a, float s) { return (Vector){a.x * s, a.y * s, a.z * s}; }
static Vector cross(Vector a, Vector b) {
    return (Vector){a.y * b.z - a.z * b.y, a.z * b.x - a.x * b.z, a.x * b.y - a.y * b.x};
}
static float length(Vector a) { return (float)sqrt(dot(a, a)); }
// Reject NaN and infinities before they reach the mixer.
static int finite(float value) {
    u32 raw;
    __builtin_memcpy(&raw, &value, 4);
    return (raw & 0x7f800000) != 0x7f800000;
}
static int finite3(Vector v) { return finite(v.x) && finite(v.y) && finite(v.z); }

// Caller holds the lock. Recompute gains only when a control changes.
static void update(Buffer *b) {
    float left = gain(b->volume), right = left;
    if (b->pan > 0) left *= gain(-b->pan);
    if (b->pan < 0) right *= gain(b->pan);
    if ((b->flags & CTRL3D) && !(b->flags & PRIMARY) && b->now.mode != 2) {
        const Listener *l = &b->device->now;
        Vector to = b->now.position;
        if (b->now.mode == 0)
            to = (Vector){to.x - l->position.x, to.y - l->position.y, to.z - l->position.z};
        float distance = length(to), limit = distance, level = 1.0f;
        if (limit > b->now.far) {
            limit = b->now.far;
            if (b->flags & MUTE_FAR) level = 0.0f;
        }
        if (limit > b->now.near)
            level *= b->now.near / (b->now.near + l->rolloff * (limit - b->now.near));
        // Rotate into the listener's space. DirectSound is left-handed.
        float side = 0.0f;
        if (distance > 0.0001f) {
            Vector ear = {1.0f, 0.0f, 0.0f};
            if (b->now.mode == 0) {
                ear = cross(l->top, l->front);
                float size = length(ear);
                ear = size > 0.0f ? scale(ear, 1.0f / size) : (Vector){1.0f, 0.0f, 0.0f};
            }
            side = dot(to, ear) / distance;
            // The cone attenuates sound that faces away from the listener.
            float axis = length(b->now.cone);
            if (b->now.inside < 360 && axis > 0.0f) {
                float facing = -dot(to, b->now.cone) / (distance * axis);
                // Cosine of each half angle, folded into the first quadrant.
                float outer = gain(b->now.cone_volume), edge[2];
                for (u32 i = 0; i < 2; ++i) {
                    double x = (i ? b->now.outside : b->now.inside) * (3.14159265358979 / 360.0);
                    double y = x > 1.5707963267949 ? 3.14159265358979 - x : x, z = y * y;
                    double c = 1 - z / 2 * (1 - z / 12 * (1 - z / 30 * (1 - z / 56)));
                    edge[i] = (float)(y == x ? c : -c);
                }
                if (facing <= edge[1])
                    level *= outer;
                else if (facing < edge[0])
                    level *= outer + (1.0f - outer) * (facing - edge[1]) / (edge[0] - edge[1]);
            }
        }
        // Constant power panning, unity in the center.
        float l2 = 1.0f - side, r2 = 1.0f + side;
        left *= level * (float)sqrt(l2 > 0.0f ? l2 : 0.0f);
        right *= level * (float)sqrt(r2 > 0.0f ? r2 : 0.0f);
    }
    b->left = left;
    b->right = right;
}
static void update_all(Device *d) {
    for (Buffer *b = active; b; b = b->link)
        if (b->device == d) update(b);
}

static u32 frames(const Buffer *b) { return b->data->bytes / b->align; }
static void fire(Buffer *b, u32 from, u32 to) {
    for (u32 i = 0; i < b->event_count; ++i)
        if (b->events[i].offset != UINT32_MAX && b->events[i].offset >= from && b->events[i].offset < to)
            SetEvent(b->events[i].event);
}
static void halt(Buffer *b) {
    if (!b->playing) return;
    b->playing = b->looping = 0;
    for (Buffer **p = &active; *p; p = &(*p)->link)
        if (*p == b) {
            *p = b->link;
            break;
        }
    b->link = NULL;
    for (u32 i = 0; i < b->event_count; ++i)
        if (b->events[i].offset == UINT32_MAX) SetEvent(b->events[i].event);
}
static int sample(const Buffer *b, u32 frame, u32 channel) {
    const u8 *p = b->data->pcm + frame * b->align;
    if (b->channels == 1) channel = 0;
    if (b->bits == 8) return ((int)p[channel] - 128) * 256;
    return ((const int16_t *)p)[channel];
}
// Source frames per output frame in 32.32 fixed point. The remainder is
// below the divisor, so the 64-by-32 division cannot overflow.
static uint64_t increment(u32 rate) {
    u32 low, rest;
    __asm__("divl %4" : "=a"(low), "=d"(rest) : "0"(0), "1"(rate % RATE), "r"(RATE));
    return (uint64_t)(rate / RATE) << 32 | low;
}
static void render(Buffer *b, float *mix, u32 count) {
    u32 total = frames(b), first = (u32)(b->at >> 32) * b->align;
    uint64_t end = (uint64_t)total << 32, step = increment(b->frequency);
    for (u32 i = 0; i < count; ++i) {
        u32 frame = (u32)(b->at >> 32), next = frame + 1;
        if (next >= total) next = b->looping ? 0 : frame;
        float t = (float)((u32)b->at >> 8) * (1.0f / 16777216.0f);
        float l0 = (float)sample(b, frame, 0), l1 = (float)sample(b, next, 0);
        float r0 = l0, r1 = l1;
        if (b->channels == 2) {
            r0 = (float)sample(b, frame, 1);
            r1 = (float)sample(b, next, 1);
        } else if (b->channels > 2) {
            l0 = l1 = r0 = r1 = 0.0f;
            for (u32 c = 0; c < b->channels; ++c) {
                float now = (float)sample(b, frame, c), then = (float)sample(b, next, c);
                l0 += now * b->fold[c][0];
                l1 += then * b->fold[c][0];
                r0 += now * b->fold[c][1];
                r1 += then * b->fold[c][1];
            }
        }
        mix[2 * i] += (l0 + (l1 - l0) * t) * b->left;
        mix[2 * i + 1] += (r0 + (r1 - r0) * t) * b->right;
        b->at += step;
        if (b->at < end) continue;
        fire(b, first, b->data->bytes);
        first = 0;
        if (!b->looping) {
            b->at = 0;
            halt(b);
            return;
        }
        // A short loop can wrap more than once per output frame.
        while (b->at >= end) b->at -= end;
    }
    fire(b, first, (u32)(b->at >> 32) * b->align);
}

// waveOut hands over a finished mix of its own. It waits here for the mixer.
enum { STREAM = 4096 };
static int16_t stream[STREAM * 2];
static u32 stream_at, stream_count;
static u32 mixed, unsent; // frames that left the mixer, and those not in the queue yet
static u32 stream_end;    // value of `mixed` after the last frame of the stream

// Less than a batch is only taken as the end of a sound. While more arrives,
// a part of a batch would leave a gap.
static int stream_ready(void) {
    static u32 before;
    u32 end = stream_at + stream_count;
    int still = end == before;
    before = end;
    return stream_count >= BATCH || (stream_count && still);
}
static void add_stream(float *mix) {
    u32 count = stream_count < BATCH ? stream_count : BATCH;
    for (u32 i = 0; i < count; ++i, stream_at = (stream_at + 1) % STREAM) {
        mix[2 * i] += (float)stream[2 * stream_at];
        mix[2 * i + 1] += (float)stream[2 * stream_at + 1];
    }
    stream_count -= count;
    if (count) stream_end = mixed + count;
}

static u32 CALL mixer(void *unused) {
    (void)unused;
    static float mix[BATCH * 2];
    static int16_t out[BATCH * 2];
    u32 ready = 0, sent = 0, ahead = AHEAD, running = 0;
    for (;;) {
        // A partially accepted batch must leave before the next one is mixed.
        while (sent < ready) {
            u32 n = playback(1, (u8 *)out + sent, ready - sent);
            if (n == UINT32_MAX) sent = ready;
            else if (!n) break;
            else sent += n;
        }
        u32 pending = playback(5, NULL, 0);
        if (sent < ready || pending >= ahead) {
            Sleep(5);
            continue;
        }
        enter();
        unsent = 0;
        int streaming = stream_ready();
        if (!active && !streaming) {
            leave(0);
            running = 0;
            Sleep(5);
            continue;
        }
        if (running && !pending && ahead < DEEPEST) ahead += DEEPER;
        running = 1;
        for (u32 i = 0; i < BATCH * 2; ++i) mix[i] = 0.0f;
        for (Buffer *b = active, *next; b; b = next) {
            next = b->link;
            Buffer *p = b->device->primary;
            float l = b->left, r = b->right;
            if (p) {
                b->left *= p->left;
                b->right *= p->right;
            }
            render(b, mix, BATCH);
            b->left = l;
            b->right = r;
        }
        if (streaming) add_stream(mix);
        mixed += BATCH;
        unsent = BATCH;
        leave(0);
        for (u32 i = 0; i < BATCH * 2; ++i) {
            float v = mix[i];
            out[i] = (int16_t)(v > 32767.0f ? 32767 : v < -32768.0f ? -32768 : (int)v);
        }
        ready = sizeof out;
        sent = 0;
    }
}

static int start_mixer(void) {
    if (worker) return 1;
    u32 thread = CreateThread(NULL, 0, (void *)mixer, NULL, 0, NULL);
    if (!thread) return 0;
    SetThreadPriority(thread, 2);
    CloseHandle(thread);
    return worker = 1;
}
int playback_ready(void) { return available(); }
u32 sound_add(const int16_t *stereo, u32 count) {
    enter();
    if (!start_mixer()) return leave(SOUND_FAILED);
    if (count > STREAM - stream_count) count = STREAM - stream_count;
    for (u32 i = 0; i < count; ++i) {
        u32 at = (stream_at + stream_count++) % STREAM;
        stream[2 * at] = stereo[2 * i];
        stream[2 * at + 1] = stereo[2 * i + 1];
    }
    return leave(count);
}
u32 sound_waiting(void) {
    enter();
    return leave(stream_count);
}
u32 sound_pending(void) {
    enter();
    // The queue is asked last. Frames that enter it meanwhile count twice for
    // a moment, but never too early as heard.
    u32 waiting = stream_count, left = mixed - unsent, end = stream_end;
    leave(0);
    u32 queued = playback(5, NULL, 0);
    if (queued == UINT32_MAX) return SOUND_FAILED;
    int ahead = (int)(end - (left - queued));
    return waiting + (ahead > 0 ? (u32)ahead : 0);
}
void sound_drop(void) {
    enter();
    stream_count = 0;
    leave(0);
}

static void device_gone(Device *d) {
    if (!d->refs && !d->buffers) free(d);
}
static u32 CALL device_retain(Device *d) { return __atomic_add_fetch(&d->refs, 1, __ATOMIC_RELAXED); }
static u32 CALL device_release(Device *d) {
    enter();
    u32 left = __atomic_sub_fetch(&d->refs, 1, __ATOMIC_ACQ_REL);
    if (!left) {
        // Buffers of a released device stay valid objects but fall silent.
        for (Buffer *b = active, *next; b; b = next) {
            next = b->link;
            if (b->device == d) halt(b);
        }
        device_gone(d);
    }
    return leave(left);
}
static const u32 unknown_iid[] = {0, 0, 0xc0, 0x46000000};
static const u32 sound_iid[] = {0x279afa83, 0x11ce4981, 0x200021a5, 0x60e50baf};
static const u32 sound8_iid[] = {0xc50a7e93, 0x4834f395, 0xa97ff69e, 0x6609e59d};
static const u32 buffer_iid[] = {0x279afa85, 0x11ce4981, 0x200021a5, 0x60e50baf};
static const u32 buffer8_iid[] = {0x6825a449, 0x4d827524, 0xe3500f92, 0x1eabb36a};
static const u32 listener_iid[] = {0x279afa84, 0x11ce4981, 0x200021a5, 0x60e50baf};
static const u32 source_iid[] = {0x279afa86, 0x11ce4981, 0x200021a5, 0x60e50baf};
static const u32 notify_iid[] = {0xb0210783, 0x11d089cd, 0xa00008af, 0x16cd25c9};
static u32 CALL device_query(Device *d, const u32 *iid, void **out) {
    if (!iid || !out) return POINTER;
    *out = NULL;
    if (!same(iid, unknown_iid) && !same(iid, sound_iid) && (!d->extended || !same(iid, sound8_iid)))
        return NO_INTERFACE;
    device_retain(d);
    *out = d;
    return 0;
}

#define FROM(field) ((Buffer *)((u8 *)face - __builtin_offsetof(Buffer, field)))
static u32 retain(Buffer *b) { return __atomic_add_fetch(&b->refs, 1, __ATOMIC_RELAXED); }
static void drop_storage(Storage *s) {
    if (s && !--s->refs) free(s);
}
static u32 release(Buffer *b) {
    enter();
    u32 left = __atomic_sub_fetch(&b->refs, 1, __ATOMIC_ACQ_REL);
    if (!left) {
        b->event_count = 0;
        halt(b);
        if (b->device->primary == b) b->device->primary = NULL;
        drop_storage(b->data);
        b->device->buffers--;
        device_gone(b->device);
        free(b->events);
        free(b);
    }
    return leave(left);
}
static u32 query(Buffer *b, const u32 *iid, void **out) {
    if (!iid || !out) return POINTER;
    *out = NULL;
    int primary = b->flags & PRIMARY;
    if (same(iid, unknown_iid) || same(iid, buffer_iid) || (!primary && b->device->extended && same(iid, buffer8_iid)))
        *out = &b->sound;
    else if (!primary && (b->flags & CTRLNOTIFY) && same(iid, notify_iid))
        *out = &b->notify;
    else if (!primary && (b->flags & CTRL3D) && same(iid, source_iid))
        *out = &b->source;
    else if (primary && (b->flags & CTRL3D) && same(iid, listener_iid))
        *out = &b->listener;
    else
        return NO_INTERFACE;
    retain(b);
    return 0;
}
#define UNKNOWN(prefix, field)                                                                        \
    static u32 CALL prefix##_query(Face *face, const u32 *iid, void **out) { return query(FROM(field), iid, out); } \
    static u32 CALL prefix##_retain(Face *face) { return retain(FROM(field)); }                       \
    static u32 CALL prefix##_release(Face *face) { return release(FROM(field)); }
UNKNOWN(sound, sound)
UNKNOWN(notify, notify)
UNKNOWN(source, source)
UNKNOWN(listener, listener)

typedef struct {
    u16 tag, channels;
    u32 rate, bytes;
    u16 align, bits, extra, valid;
    u32 mask;
    u32 subtype[4];
} __attribute__((packed)) Format;
static const u32 pcm[] = {1, 0x00100000, 0xaa000080, 0x719b3800}; // KSDATAFORMAT_SUBTYPE_PCM

// Fold surround channels to stereo with the ITU-R BS.775 coefficients. The
// channels follow the set bits of the speaker mask. The low-frequency channel
// and channels without a speaker stay silent.
static void fold(Buffer *b) {
    static const float share[][2] = {
        {1, 0}, {0, 1}, {0.7071f, 0.7071f}, {0, 0}, {0.7071f, 0}, {0, 0.7071f}, // FL FR FC LFE BL BR
        {1, 0}, {0, 1}, {0.5f, 0.5f}, {0.7071f, 0}, {0, 0.7071f}};              // FLC FRC BC SL SR
    u32 speaker = 0;
    for (u32 c = 0; c < b->channels; ++c, ++speaker) {
        while (speaker < 11 && !(b->mask >> speaker & 1)) ++speaker;
        b->fold[c][0] = speaker < 11 ? share[speaker][0] : 0.0f;
        b->fold[c][1] = speaker < 11 ? share[speaker][1] : 0.0f;
    }
}
static u32 set_format(Buffer *b, const Format *f) {
    if (f->tag == 0xfffe) {
        if (f->extra < 22 || !same(f->subtype, pcm) || (f->valid && f->valid != f->bits)) return BAD_FORMAT;
    } else if (f->tag != 1)
        return BAD_FORMAT;
    // Only the extensible format names the speakers of more than two channels.
    if (!f->channels || f->channels > (f->tag == 1 ? 2 : MAX_CHANNELS) || (f->bits != 8 && f->bits != 16) ||
        f->align != f->channels * f->bits / 8 || f->rate < 100 || f->rate > 200000)
        return BAD_FORMAT;
    b->channels = f->channels;
    b->bits = f->bits;
    b->align = f->align;
    b->rate = b->frequency = f->rate;
    b->mask = f->tag == 1 ? 0 : f->mask;
    fold(b);
    return 0;
}
static Buffer *create(Device *d, u32 flags) {
    Buffer *b = malloc(sizeof *b);
    if (!b) return NULL;
    __builtin_memset(b, 0, sizeof *b);
    b->sound.vt = buffer_vt;
    b->notify.vt = notify_vt;
    b->source.vt = source_vt;
    b->listener.vt = listener_vt;
    b->refs = 1;
    b->flags = flags;
    b->device = d;
    b->now = (Source){sizeof(Source), {0, 0, 0}, {0, 0, 0}, 360, 360, {0, 0, 1}, 0, 1.0f, 1e9f, 0};
    b->next = b->now;
    return b;
}
static void publish(Buffer *b) {
    enter();
    b->device->buffers++;
    update(b);
    leave(0);
}
static u32 CALL create_buffer(Device *d, const u32 *desc, void **out, void *outer) {
    if (!desc || !out) return BAD;
    *out = NULL;
    if (outer) return 0x80040110;
    if (!d->ready) return DSERR(170);
    if ((desc[0] != 20 && desc[0] != 36) || (desc[1] & ~KNOWN) || desc[3]) return BAD;
    u32 flags = desc[1], bytes = desc[2];
    const Format *format = PTR(desc[4]);
    if (flags & CTRLFX) return CONTROL;
    if (flags & PRIMARY) {
        if (bytes || format || (flags & (CTRLFREQUENCY | CTRLNOTIFY))) return BAD;
        enter();
        Buffer *b = d->primary;
        if (b) {
            b->flags |= flags;
            retain(b);
        }
        leave(0);
        if (!b) {
            if (!(b = create(d, flags))) return OOM;
            b->channels = 2;
            b->bits = 16;
            b->align = 4;
            b->rate = b->frequency = RATE;
            publish(b);
            enter();
            d->primary = b;
            leave(0);
        }
        *out = &b->sound;
        return 0;
    }
    if (!format || bytes < 4 || bytes > MAX_BYTES) return BAD;
    // A pan control and a 3D position are exclusive.
    if ((flags & CTRL3D) && (flags & CTRLPAN)) return BAD;
    Buffer *b = create(d, flags);
    if (!b) return OOM;
    u32 status = set_format(b, format);
    if (!status && (flags & CTRL3D) && b->channels != 1) status = BAD;
    if (!status) {
        bytes = (bytes + b->align - 1) / b->align * b->align;
        if (!(b->data = malloc(sizeof(Storage) + bytes))) status = OOM;
    }
    if (status) {
        free(b);
        return status;
    }
    b->data->refs = 1;
    b->data->bytes = bytes;
    __builtin_memset(b->data->pcm, b->bits == 8 ? 128 : 0, bytes);
    publish(b);
    *out = &b->sound;
    return 0;
}
static u32 CALL duplicate(Device *d, Face *face, void **out) {
    if (!face || !out) return BAD;
    *out = NULL;
    Buffer *from = FROM(sound);
    if (from->flags & PRIMARY) return INVALID_CALL;
    Buffer *b = create(d, from->flags);
    if (!b) return OOM;
    enter();
    b->channels = from->channels;
    b->bits = from->bits;
    b->align = from->align;
    b->mask = from->mask;
    fold(b);
    b->rate = from->rate;
    b->frequency = from->frequency;
    b->volume = from->volume;
    b->pan = from->pan;
    b->now = from->now;
    b->next = from->next;
    b->data = from->data;
    b->data->refs++;
    leave(0);
    publish(b);
    *out = &b->sound;
    return 0;
}
static u32 CALL device_caps(Device *d, u32 *caps) {
    if (!d->ready) return DSERR(170);
    if (!caps || caps[0] < 96) return BAD;
    for (u32 i = 1; i < 24; ++i) caps[i] = 0;
    caps[1] = 0xf1f; // continuous rate, 8/16 bit, mono and stereo
    caps[2] = 100;
    caps[3] = 200000;
    caps[4] = 1;
    return 0;
}
static u32 CALL cooperative(Device *d, u32 window, u32 level) {
    if (!d->ready) return DSERR(170);
    if (level < 1 || level > 4 || (window != GetDesktopWindow() && !IsWindow(window)))
        return BAD;
    if (level == 4) return UNSUPPORTED; // DSSCL_WRITEPRIMARY
    d->level = level;
    return 0;
}
static u32 CALL compact(Device *d) { return d->level >= 2 ? 0 : PRIORITY; }
static u32 CALL get_speakers(Device *d, u32 *out) {
    if (!out) return BAD;
    *out = d->speakers;
    return 0;
}
static u32 CALL set_speakers(Device *d, u32 config) {
    if ((config & 255) > 9) return BAD;
    d->speakers = config;
    return 0;
}
// Identifier of the native mixer in device enumeration.
static const u32 speaker[] = {0x3b1d5e10, 0x45c8a6f4, 0x574c5e8b, 0x01004558};
static int playback_device(const u32 *guid) {
    static const u32 devices[] = {0xdef00000, 0xdef00002};
    if (guid && same(guid, speaker)) return 1;
    static const u32 tail[] = {0x47ed9c6d, 0xda4df1aa, 0x035c2b8f};
    return !guid || same(guid, (const u32[4]){0}) ||
           ((guid[0] == devices[0] || guid[0] == devices[1]) && !__builtin_memcmp(guid + 1, tail, 12));
}
static u32 CALL device_init(Device *d, const u32 *guid) {
    if (d->ready) return INITIALIZED;
    if (!playback_device(guid)) return NO_DRIVER;
    if (!available()) return NO_DRIVER;
    d->ready = 1;
    return 0;
}
static u32 CALL certification(Device *d, u32 *out) {
    (void)d;
    if (!out) return BAD;
    *out = 1; // DS_UNCERTIFIED
    return 0;
}

static u32 CALL buffer_caps(Face *face, u32 *caps) {
    Buffer *b = FROM(sound);
    if (!caps || caps[0] < 20) return BAD;
    caps[1] = b->flags | ((b->flags & PRIMARY) ? 0 : 8); // DSBCAPS_LOCSOFTWARE
    caps[2] = b->data ? b->data->bytes : RATE * 4;
    caps[3] = caps[4] = 0;
    return 0;
}
static u32 CALL get_position(Face *face, u32 *play, u32 *write) {
    Buffer *b = FROM(sound);
    if (b->flags & PRIMARY) return PRIORITY;
    enter();
    u32 at = (u32)(b->at >> 32), ahead = b->playing ? b->frequency / 100 : 0;
    if (play) *play = at * b->align;
    if (write) *write = (at + ahead) % frames(b) * b->align;
    return leave(0);
}
static u32 CALL get_format(Face *face, void *out, u32 bytes, u32 *needed) {
    Buffer *b = FROM(sound);
    if (!out && !needed) return BAD;
    Format f = {1, b->channels, b->rate, b->rate * b->align, (u16)b->align, b->bits, 0, 0, 0, {0}};
    u32 size = 18;
    if (b->channels > 2) {
        f.tag = 0xfffe;
        f.extra = 22;
        f.valid = b->bits;
        f.mask = b->mask;
        __builtin_memcpy(f.subtype, pcm, sizeof pcm);
        size = sizeof f;
    }
    u32 n = bytes < size ? bytes : size;
    if (out) __builtin_memcpy(out, &f, n);
    if (needed) *needed = out ? n : size;
    return 0;
}
static u32 CALL get_volume(Face *face, int *out) {
    Buffer *b = FROM(sound);
    if (!out) return BAD;
    if (!(b->flags & CTRLVOLUME)) return CONTROL;
    *out = b->volume;
    return 0;
}
static u32 CALL get_pan(Face *face, int *out) {
    Buffer *b = FROM(sound);
    if (!out) return BAD;
    if (!(b->flags & CTRLPAN)) return CONTROL;
    *out = b->pan;
    return 0;
}
static u32 CALL get_frequency(Face *face, u32 *out) {
    Buffer *b = FROM(sound);
    if (!out) return BAD;
    if (!(b->flags & CTRLFREQUENCY)) return CONTROL;
    *out = b->frequency;
    return 0;
}
static u32 CALL get_status(Face *face, u32 *out) {
    Buffer *b = FROM(sound);
    if (!out) return BAD;
    enter();
    *out = (b->playing ? 1 : 0) | (b->playing && b->looping ? 4 : 0);
    return leave(0);
}
static u32 CALL buffer_init(Face *face, void *device, const void *desc) {
    (void)face, (void)device, (void)desc;
    return INITIALIZED;
}
static u32 CALL lock_buffer(Face *face, u32 offset, u32 bytes, void **p1, u32 *n1, void **p2, u32 *n2, u32 flags) {
    Buffer *b = FROM(sound);
    if (!p1 || !n1 || flags & ~3u) return BAD;
    *p1 = NULL;
    *n1 = 0;
    if (p2) *p2 = NULL;
    if (n2) *n2 = 0;
    if (b->flags & PRIMARY) return PRIORITY;
    u32 total = b->data->bytes;
    if (flags & 1) get_position(face, NULL, &offset); // DSBLOCK_FROMWRITECURSOR
    if (flags & 2) bytes = total;                     // DSBLOCK_ENTIREBUFFER
    if (offset >= total || !bytes || bytes > total) return BAD;
    u32 first = total - offset;
    if (first > bytes) first = bytes;
    *p1 = b->data->pcm + offset;
    *n1 = first;
    if (first < bytes && p2 && n2) {
        *p2 = b->data->pcm;
        *n2 = bytes - first;
    }
    return 0;
}
static u32 CALL unlock_buffer(Face *face, void *p1, u32 n1, void *p2, u32 n2) {
    (void)p2, (void)n2;
    Buffer *b = FROM(sound);
    if (b->flags & PRIMARY) return PRIORITY;
    u32 offset = U(p1) - U(b->data->pcm);
    return offset <= b->data->bytes && n1 <= b->data->bytes - offset ? 0 : BAD;
}
static u32 CALL play(Face *face, u32 reserved, u32 priority, u32 flags) {
    Buffer *b = FROM(sound);
    if (reserved || flags & ~0x3fu) return BAD;
    // Voice management flags need DSBCAPS_LOCDEFER. Software voices are free.
    if ((priority || flags & ~1u) && !(b->flags & 0x40000)) return BAD;
    if (b->flags & PRIMARY) return flags & 1 ? 0 : BAD;
    enter();
    if (!start_mixer()) return leave(OOM);
    b->looping = flags & 1;
    if (!b->playing) {
        b->playing = 1;
        b->now = b->next;
        update(b);
        b->link = active;
        active = b;
    }
    return leave(0);
}
static u32 CALL set_position(Face *face, u32 offset) {
    Buffer *b = FROM(sound);
    if (b->flags & PRIMARY) return INVALID_CALL;
    if (offset >= b->data->bytes) return BAD;
    enter();
    b->at = (uint64_t)(offset / b->align) << 32;
    return leave(0);
}
static u32 CALL buffer_format(Face *face, const Format *format) {
    Buffer *b = FROM(sound);
    if (!(b->flags & PRIMARY)) return INVALID_CALL;
    if (!format) return BAD;
    if (b->device->level < 2) return PRIORITY;
    // Mixing always runs at the native rate. Keep the requested description.
    return set_format(b, format);
}
static u32 CALL set_volume(Face *face, int value) {
    Buffer *b = FROM(sound);
    if (!(b->flags & CTRLVOLUME)) return CONTROL;
    if (value > 0 || value < -10000) return BAD;
    enter();
    b->volume = value;
    update(b);
    return leave(0);
}
static u32 CALL set_pan(Face *face, int value) {
    Buffer *b = FROM(sound);
    if (!(b->flags & CTRLPAN)) return CONTROL;
    if (value > 10000 || value < -10000) return BAD;
    enter();
    b->pan = value;
    update(b);
    return leave(0);
}
static u32 CALL set_frequency(Face *face, u32 value) {
    Buffer *b = FROM(sound);
    if (!(b->flags & CTRLFREQUENCY)) return CONTROL;
    if (value && (value < 100 || value > 200000)) return BAD;
    enter();
    b->frequency = value ? value : b->rate; // DSBFREQUENCY_ORIGINAL
    return leave(0);
}
static u32 CALL stop(Face *face) {
    Buffer *b = FROM(sound);
    enter();
    halt(b);
    return leave(0);
}
static u32 CALL restore(Face *face) {
    (void)face;
    return 0;
}
static u32 CALL set_fx(Face *face, u32 count, void *effects, u32 *results) {
    (void)face, (void)effects, (void)results;
    return count ? CONTROL : 0;
}
static u32 CALL acquire(Face *face, u32 flags, u32 count, u32 *results) {
    (void)face, (void)flags;
    if (count && !results) return BAD;
    for (u32 i = 0; i < count; ++i) results[i] = 2; // DSFXR_LOCSOFTWARE
    return 0;
}
static u32 CALL in_path(Face *face, const u32 *object, u32 index, const u32 *iid, void **out) {
    (void)face, (void)object, (void)index, (void)iid;
    if (!out) return BAD;
    *out = NULL;
    return DSERR(4449); // DSERR_OBJECTNOTFOUND
}

static u32 CALL set_events(Face *face, u32 count, const Position *events) {
    Buffer *b = FROM(notify);
    if (count > MAX_EVENTS || (count && !events)) return BAD;
    if (b->playing) return INVALID_CALL;
    for (u32 i = 0; i < count; ++i)
        if (events[i].offset != UINT32_MAX && events[i].offset >= b->data->bytes) return BAD;
    Position *copy = NULL;
    if (count) {
        if (!(copy = malloc(count * sizeof *copy))) return OOM;
        __builtin_memcpy(copy, events, count * sizeof *copy);
    }
    enter();
    Position *old = b->events;
    b->events = copy;
    b->event_count = count;
    leave(0);
    free(old);
    return 0;
}

// DS3D_DEFERRED leaves the change for CommitDeferredSettings.
#define STORE(state, field, value)                      \
    enter();                                            \
    (state)->next.field = value;                        \
    if (apply != 1) (state)->now.field = value;
#define SOURCE_DONE                                     \
    if (apply != 1) update(b);                          \
    return leave(0);
#define LISTENER_DONE                                   \
    if (apply != 1) update_all(d);                      \
    return leave(0);

static u32 CALL source_all(Face *face, Source *out) {
    if (!out || out->size < sizeof *out) return BAD;
    *out = FROM(source)->now;
    return 0;
}
static u32 CALL source_angles(Face *face, u32 *inside, u32 *outside) {
    if (!inside || !outside) return BAD;
    *inside = FROM(source)->now.inside;
    *outside = FROM(source)->now.outside;
    return 0;
}
#define GETTER(name, owner, type, value)                \
    static u32 CALL name(Face *face, type *out) {       \
        if (!out) return BAD;                           \
        *out = owner value;                             \
        return 0;                                       \
    }
GETTER(source_cone, FROM(source)->, Vector, now.cone)
GETTER(source_cone_volume, FROM(source)->, int, now.cone_volume)
GETTER(source_far, FROM(source)->, float, now.far)
GETTER(source_near, FROM(source)->, float, now.near)
GETTER(source_mode, FROM(source)->, u32, now.mode)
GETTER(source_position, FROM(source)->, Vector, now.position)
GETTER(source_velocity, FROM(source)->, Vector, now.velocity)
static int valid_source(const Source *s) {
    return finite3(s->position) && finite3(s->velocity) && finite3(s->cone) && finite(s->near) && finite(s->far) &&
           s->near > 0.0f && s->far >= s->near && s->inside <= s->outside && s->outside <= 360 &&
           s->cone_volume <= 0 && s->cone_volume >= -10000 && s->mode <= 2;
}
static u32 CALL source_set_all(Face *face, const Source *in, u32 apply) {
    Buffer *b = FROM(source);
    if (!in || in->size < sizeof *in || !valid_source(in)) return BAD;
    enter();
    b->next = *in;
    b->next.size = sizeof *in;
    if (apply != 1) b->now = b->next;
    SOURCE_DONE
}
static u32 CALL source_set_angles(Face *face, u32 inside, u32 outside, u32 apply) {
    Buffer *b = FROM(source);
    if (inside > outside || outside > 360) return BAD;
    STORE(b, inside, inside)
    b->next.outside = outside;
    if (apply != 1) b->now.outside = outside;
    SOURCE_DONE
}
#define SOURCE_VECTOR(name, field)                                              \
    static u32 CALL name(Face *face, float x, float y, float z, u32 apply) {    \
        Buffer *b = FROM(source);                                               \
        Vector v = {x, y, z};                                                   \
        if (!finite3(v)) return BAD;                                            \
        STORE(b, field, v)                                                      \
        SOURCE_DONE                                                             \
    }
SOURCE_VECTOR(source_set_cone, cone)
SOURCE_VECTOR(source_set_position, position)
SOURCE_VECTOR(source_set_velocity, velocity)
#define SOURCE_VALUE(name, type, field, valid)                                  \
    static u32 CALL name(Face *face, type value, u32 apply) {                   \
        Buffer *b = FROM(source);                                               \
        if (!(valid)) return BAD;                                               \
        STORE(b, field, value)                                                  \
        SOURCE_DONE                                                             \
    }
SOURCE_VALUE(source_set_cone_volume, int, cone_volume, value <= 0 && value >= -10000)
SOURCE_VALUE(source_set_far, float, far, finite(value) && value > 0.0f)
SOURCE_VALUE(source_set_near, float, near, finite(value) && value > 0.0f)
SOURCE_VALUE(source_set_mode, u32, mode, value <= 2)

static u32 CALL listener_all(Face *face, Listener *out) {
    if (!out || out->size < sizeof *out) return BAD;
    *out = FROM(listener)->device->now;
    return 0;
}
GETTER(listener_distance, FROM(listener)->device->, float, now.distance)
GETTER(listener_doppler, FROM(listener)->device->, float, now.doppler)
GETTER(listener_position, FROM(listener)->device->, Vector, now.position)
GETTER(listener_rolloff, FROM(listener)->device->, float, now.rolloff)
GETTER(listener_velocity, FROM(listener)->device->, Vector, now.velocity)
static u32 CALL listener_orientation(Face *face, Vector *front, Vector *top) {
    if (!front || !top) return BAD;
    *front = FROM(listener)->device->now.front;
    *top = FROM(listener)->device->now.top;
    return 0;
}
static u32 CALL listener_set_all(Face *face, const Listener *in, u32 apply) {
    Device *d = FROM(listener)->device;
    if (!in || in->size < sizeof *in || !finite3(in->position) || !finite3(in->velocity) || !finite3(in->front) ||
        !finite3(in->top) || !(in->distance > 0.0f) || !finite(in->distance) || !(in->rolloff >= 0.0f) ||
        in->rolloff > 10.0f || !(in->doppler >= 0.0f) || in->doppler > 10.0f)
        return BAD;
    enter();
    d->next = *in;
    d->next.size = sizeof *in;
    if (apply != 1) d->now = d->next;
    LISTENER_DONE
}
#define LISTENER_VALUE(name, field, valid)                                      \
    static u32 CALL name(Face *face, float value, u32 apply) {                  \
        Device *d = FROM(listener)->device;                                     \
        if (!finite(value) || !(valid)) return BAD;                             \
        STORE(d, field, value)                                                  \
        LISTENER_DONE                                                           \
    }
LISTENER_VALUE(listener_set_distance, distance, value > 0.0f)
LISTENER_VALUE(listener_set_doppler, doppler, value >= 0.0f && value <= 10.0f)
LISTENER_VALUE(listener_set_rolloff, rolloff, value >= 0.0f && value <= 10.0f)
#define LISTENER_VECTOR(name, field)                                            \
    static u32 CALL name(Face *face, float x, float y, float z, u32 apply) {    \
        Device *d = FROM(listener)->device;                                     \
        Vector v = {x, y, z};                                                   \
        if (!finite3(v)) return BAD;                                            \
        STORE(d, field, v)                                                      \
        LISTENER_DONE                                                           \
    }
LISTENER_VECTOR(listener_set_position, position)
LISTENER_VECTOR(listener_set_velocity, velocity)
static u32 CALL listener_set_orientation(Face *face, Vector front, Vector top, u32 apply) {
    Device *d = FROM(listener)->device;
    if (!finite3(front) || !finite3(top)) return BAD;
    STORE(d, front, front)
    d->next.top = top;
    if (apply != 1) d->now.top = top;
    LISTENER_DONE
}
static u32 CALL commit(Face *face) {
    Device *d = FROM(listener)->device;
    enter();
    d->now = d->next;
    // Stopped buffers adopt their pending state in Play.
    for (Buffer *b = active; b; b = b->link)
        if (b->device == d) b->now = b->next;
    update_all(d);
    return leave(0);
}

static void *const device_vt[12] = {
    device_query, device_retain, device_release, create_buffer, device_caps,  duplicate,
    cooperative,  compact,       get_speakers,   set_speakers,  device_init, certification,
};
static void *const buffer_vt[24] = {
    sound_query, sound_retain,  sound_release, buffer_caps, get_position, get_format,    get_volume,  get_pan,
    get_frequency, get_status,  buffer_init,   lock_buffer, play,         set_position,  buffer_format, set_volume,
    set_pan,     set_frequency, stop,          unlock_buffer, restore,    set_fx,        acquire,     in_path,
};
static void *const notify_vt[4] = {notify_query, notify_retain, notify_release, set_events};
static void *const source_vt[21] = {
    source_query,     source_retain,          source_release,  source_all,      source_angles,   source_cone,
    source_cone_volume, source_far,           source_near,     source_mode,     source_position, source_velocity,
    source_set_all,   source_set_angles,      source_set_cone, source_set_cone_volume, source_set_far, source_set_near,
    source_set_mode,  source_set_position,    source_set_velocity,
};
static void *const listener_vt[18] = {
    listener_query,        listener_retain,       listener_release,         listener_all,
    listener_distance,     listener_doppler,      listener_orientation,     listener_position,
    listener_rolloff,      listener_velocity,     listener_set_all,         listener_set_distance,
    listener_set_doppler,  listener_set_orientation, listener_set_position, listener_set_rolloff,
    listener_set_velocity, commit,
};

static Device *new_device(u32 extended) {
    Device *d = malloc(sizeof *d);
    if (!d) return NULL;
    __builtin_memset(d, 0, sizeof *d);
    d->vt = device_vt;
    d->refs = 1;
    d->extended = extended;
    d->speakers = 0x140004; // DSSPEAKER_STEREO, 20 degrees
    d->now = (Listener){sizeof(Listener), {0, 0, 0}, {0, 0, 0}, {0, 0, 1}, {0, 1, 0}, 1.0f, 1.0f, 1.0f};
    d->next = d->now;
    return d;
}
static u32 open(const u32 *guid, Device **out, void *outer, u32 extended) {
    if (!out) return BAD;
    *out = NULL;
    if (outer) return 0x80040110;
    if (!playback_device(guid) || !available()) return NO_DRIVER;
    Device *d = new_device(extended);
    if (!d) return OOM;
    d->ready = 1;
    *out = d;
    return 0;
}

// The classes DirectSound and DirectSound8. Their objects need Initialize.
static u32 CALL factory_ref(void *f) { return (void)f, 1; }
static u32 CALL factory_query(void *f, const u32 *iid, void **out) {
    static const u32 unknown[] = {0, 0, 0xc0, 0x46000000}, factory[] = {1, 0, 0xc0, 0x46000000};
    if (!iid || !out) return 0x80004003;
    *out = same(iid, unknown) || same(iid, factory) ? f : NULL;
    return *out ? 0 : 0x80004002;
}
static u32 create_object(u32 extended, void *outer, const u32 *iid, void **out) {
    if (!iid || !out) return 0x80004003;
    *out = NULL;
    if (outer) return 0x80040110; // CLASS_E_NOAGGREGATION
    Device *d = new_device(extended);
    if (!d) return OOM;
    u32 result = device_query(d, iid, out);
    device_release(d);
    return result;
}
static u32 CALL factory_create(void *f, void *outer, const u32 *iid, void **out) {
    return (void)f, create_object(0, outer, iid, out);
}
static u32 CALL factory_create8(void *f, void *outer, const u32 *iid, void **out) {
    return (void)f, create_object(1, outer, iid, out);
}
static u32 CALL factory_lock(void *f, int keep) { return (void)f, (void)keep, 0; }
static int sound_class(const void *id) { // 1 or 8
    static const u32 plain[] = {0x47d4d946, 0x11cf62e8, 0x4544bc93, 0x00005453};
    static const u32 extended[] = {0x3901cc3f, 0x4fa484b5, 0x81aa35ba, 0x9ba0b872};
    return same(id, plain) ? 1 : same(id, extended) ? 8 : 0;
}
int wxe_sound_class(const void *id) { return sound_class(id) != 0; }
u32 wxe_sound_factory(const void *id, const void *iid, void **out) {
    static void *const vt[5] = {factory_query, factory_ref, factory_ref, factory_create, factory_lock};
    static void *const vt8[5] = {factory_query, factory_ref, factory_ref, factory_create8, factory_lock};
    static void *const *const factory = vt, *const *const factory8 = vt8;
    return factory_query(sound_class(id) == 8 ? (void *)&factory8 : (void *)&factory, iid, out);
}

u32 WIN(DirectSoundCreate, 12) DirectSoundCreate(const u32 *guid, Device **out, void *outer) {
    return open(guid, out, outer, 0);
}
u32 WIN(DirectSoundCreate8, 12) DirectSoundCreate8(const u32 *guid, Device **out, void *outer) {
    return open(guid, out, outer, 1);
}
u32 WIN(DirectSoundCaptureCreate, 12) DirectSoundCaptureCreate(const u32 *guid, void **out, void *outer) {
    (void)guid;
    if (!out) return BAD;
    *out = NULL;
    return outer ? 0x80040110 : NO_DRIVER;
}
u32 WIN(DirectSoundCaptureCreate8, 12) DirectSoundCaptureCreate8(const u32 *guid, void **out, void *outer) {
    return DirectSoundCaptureCreate(guid, out, outer);
}
// Turns one of the DSDEVID_Default identifiers into that of a device. The
// native mixer plays for both roles, and there is no recording device.
u32 WIN(GetDeviceID, 8) GetDeviceID(const u32 *from, u32 *to) {
    if (!from || !to) return BAD;
    if (!playback_device(from) || same(from, (const u32[4]){0}) || !available()) return NO_DRIVER;
    __builtin_memcpy(to, speaker, sizeof speaker);
    return 0;
}
typedef int(CALL *EnumDevice)(const u32 *, const void *, const void *, void *);
static u32 enumerate(EnumDevice callback, void *context, int wide) {
    static const char text[2][24] = {"Primary Sound Driver", "anyOS Audio"};
    static const char module[2][8] = {"", "wxe"};
    if (!callback) return BAD;
    if (!available()) return 0;
    for (u32 i = 0; i < 2; ++i) {
        u16 name[24], driver[8];
        for (u32 j = 0; j < 24; ++j) name[j] = (u8)text[i][j];
        for (u32 j = 0; j < 8; ++j) driver[j] = (u8)module[i][j];
        if (!callback(i ? speaker : NULL, wide ? (void *)name : text[i], wide ? (void *)driver : module[i], context))
            break;
    }
    return 0;
}
u32 WIN(DirectSoundEnumerateA, 8) DirectSoundEnumerateA(EnumDevice callback, void *context) {
    return enumerate(callback, context, 0);
}
u32 WIN(DirectSoundEnumerateW, 8) DirectSoundEnumerateW(EnumDevice callback, void *context) {
    return enumerate(callback, context, 1);
}
u32 WIN(DirectSoundCaptureEnumerateA, 8) DirectSoundCaptureEnumerateA(EnumDevice callback, void *context) {
    (void)context;
    return callback ? 0 : BAD;
}
u32 WIN(DirectSoundCaptureEnumerateW, 8) DirectSoundCaptureEnumerateW(EnumDevice callback, void *context) {
    (void)context;
    return callback ? 0 : BAD;
}
