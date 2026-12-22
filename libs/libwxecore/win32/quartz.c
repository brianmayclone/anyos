// SPDX-License-Identifier: MIT
// PE32 DirectShow filter graph for audio files (CLSID_FilterGraph).
// RenderFile accepts MPEG audio and PCM WAV and plays through DirectSound.
// There are no pins, custom filters, video renderers or type libraries.
#include "runtime.h"

#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Weverything"
#define MINIMP3_IMPLEMENTATION
#define MINIMP3_NO_SIMD
#include "../../../third_party/minimp3/minimp3.h"
#pragma clang diagnostic pop

void *malloc(size_t);
void free(void *);
u32 __stdcall CreateFileW(const u16 *, u32, u32, const u32 *, u32, u32, u32);
int __stdcall ReadFile(u32, void *, u32, u32 *, void *);
int __stdcall GetFileSizeEx(u32, int64_t *);
int __stdcall CloseHandle(u32);
u32 __stdcall CreateEventW(const u32 *, int, int, const u16 *);
int __stdcall SetEvent(u32);
int __stdcall ResetEvent(u32);
u32 __stdcall WaitForSingleObject(u32, u32);
u32 __stdcall CreateThread(void *, u32, void *, void *, u32, u32 *);
int __stdcall SetThreadPriority(u32, int);
int __stdcall PostMessageW(uintptr_t, u32, uintptr_t, uintptr_t);
void __stdcall AcquireSRWLockExclusive(u32 *);
void __stdcall ReleaseSRWLockExclusive(u32 *);
u32 __stdcall DirectSoundCreate8(const u32 *, void **, void *);

#define CALL __stdcall
#define POINTER 0x80004003u
#define BAD 0x80070057u
#define OOM 0x8007000eu
#define UNSUPPORTED 0x80004001u
#define NO_INTERFACE 0x80004002u
#define ABORTED 0x80004004u
#define FAILED 0x80004005u
#define NOT_CONNECTED 0x80040209u
#define NOT_FOUND 0x80040216u
#define CANNOT_RENDER 0x80040218u
#define WRONG_STATE 0x80040227u
#define UNKNOWN_TYPE 0x80040240u
#define NO_HARDWARE 0x80040256u
enum {
    GRAPH, CONTROL, EVENT, SEEKING, POSITION, AUDIO, FACES,
    STOPPED = 0, PAUSED, RUNNING,
    EC_COMPLETE = 1,
    MAX_FILE = 256 << 20,
    MAX_EVENTS = 32,
    // Frames decoded ahead of a seek target to refill the bit reservoir.
    PREROLL = 10
};
#define SECOND 1e7 // reference time units

typedef struct {
    void **vt;
} Object;
#define M(o, n, ...) ((u32(CALL *)(Object *, ##__VA_ARGS__))((o)->vt[n]))
typedef struct Graph Graph;
typedef struct {
    void *const *vt;
    Graph *graph;
} Face;
typedef struct {
    u32 code, first, second;
} Event;
struct Graph {
    Face face[FACES];
    u32 refs, lock, state, quit, thread, wake, signal;
    // Source. All frame numbers count from the start of the file.
    u8 *file;
    u32 bytes, data, size, compressed, rate, channels, bits;
    double total;
    mp3dec_t decoder;
    u32 at, skip, block, taken;
    int16_t pcm[MINIMP3_MAX_SAMPLES_PER_FRAME];
    // Playback.
    Object *device, *sound;
    u32 cursor, ready, done;
    double base, played, written, stop, speed;
    int volume, balance;
    Event events[MAX_EVENTS];
    u32 event_count, notify_window, notify_message, notify_data, notify_flags;
};
static void *const graph_vt[18], *const control_vt[16], *const event_vt[16], *const seeking_vt[20], *const position_vt[18],
    *const audio_vt[11];

// The decoder keeps its scratch state on the stack.
__attribute__((naked)) void _chkstk(void) {
    __asm__("pushl %ecx\n leal 8(%esp), %ecx\n"
            "1: cmpl $4096, %eax\n jb 2f\n subl $4096, %ecx\n testl %ecx, (%ecx)\n subl $4096, %eax\n jmp 1b\n"
            "2: subl %eax, %ecx\n testl %ecx, (%ecx)\n movl %esp, %eax\n movl %ecx, %esp\n"
            "movl (%eax), %ecx\n movl 4(%eax), %eax\n pushl %eax\n ret");
}

static void enter(Graph *g) { AcquireSRWLockExclusive(&g->lock); }
static u32 leave(Graph *g, u32 result) {
    ReleaseSRWLockExclusive(&g->lock);
    return result;
}
static int same(const u32 *a, const u32 *b) { return !__builtin_memcmp(a, b, 16); }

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

// The sound buffer is a ring of one second. Callers hold the lock.
static void track(Graph *g) {
    u32 play = 0;
    if (!g->ready || M(g->sound, 4, u32 *, u32 *)(g->sound, &play, NULL)) return;
    play /= g->channels * g->bits / 8;
    g->played += (play + g->rate - g->cursor) % g->rate;
    g->cursor = play;
}
static void fill(Graph *g, u32 ahead) {
    u32 align = g->channels * g->bits / 8;
    double missing = g->played + ahead - g->written;
    while (missing >= 1) {
        u32 n = (u32)missing, bytes = 0;
        // written stays below 2^53, its remainder is exact.
        u32 at = (u32)(g->written - (double)(u32)(g->written / g->rate) * g->rate);
        u8 *p = NULL;
        if (n > g->rate - at) n = g->rate - at;
        if (M(g->sound, 11, u32, u32, u8 **, u32 *, void *, void *, u32)(g->sound, at * align, n * align, &p, &bytes,
                                                                         NULL, NULL, 0))
            return;
        read_source(g, p, n);
        M(g->sound, 19, u8 *, u32, void *, u32)(g->sound, p, bytes, NULL, 0);
        g->written += n;
        missing -= n;
    }
}
static double current(Graph *g) {
    track(g);
    double at = g->base + g->played;
    return at < g->stop ? at : g->stop > g->base ? g->stop : g->base;
}
static void prepare(Graph *g) {
    if (g->ready) return;
    M(g->sound, 13, u32)(g->sound, 0);
    g->cursor = 0;
    g->played = g->written = 0;
    seek_source(g, (u32)g->base);
    g->ready = 1;
    fill(g, g->rate / 5);
}
static void silence(Graph *g) {
    if (g->sound) M(g->sound, 18)(g->sound);
}
static void rewind_to(Graph *g, double frame) {
    silence(g);
    g->base = frame;
    g->played = 0;
    g->ready = g->done = 0;
}
static void push(Graph *g, u32 code, u32 first, u32 second) {
    if (g->event_count == MAX_EVENTS) return;
    g->events[g->event_count++] = (Event){code, first, second};
    SetEvent(g->signal);
    if (g->notify_window) PostMessageW(g->notify_window, g->notify_message, 0, g->notify_data);
}
static u32 CALL feeder(Graph *g) {
    for (;;) {
        enter(g);
        if (g->quit) return leave(g, 0);
        int busy = g->state == RUNNING && !g->done;
        if (busy) {
            track(g);
            if (g->base + g->played >= g->stop) {
                rewind_to(g, g->stop > g->base ? g->stop : g->base);
                g->done = 1;
                push(g, EC_COMPLETE, 0, 0);
                busy = 0;
            } else
                fill(g, g->rate - g->rate / 20);
        }
        leave(g, 0);
        WaitForSingleObject(g->wake, busy ? 20 : UINT32_MAX);
    }
}
static u32 change(Graph *g, u32 state) {
    u32 result = 0;
    enter(g);
    if (g->sound) {
        if (state != STOPPED && !g->thread) {
            g->thread = CreateThread(NULL, 0, (void *)feeder, g, 0, NULL);
            if (!g->thread) return leave(g, OOM);
            SetThreadPriority(g->thread, 1);
        }
        if (state == RUNNING) {
            g->done = 0;
            prepare(g);
            result = M(g->sound, 12, u32, u32, u32)(g->sound, 0, 0, 1);
        } else {
            silence(g);
            if (state == STOPPED) rewind_to(g, current(g));
            else if (!g->done) prepare(g);
        }
    }
    if (!result) g->state = state;
    SetEvent(g->wake);
    return leave(g, result);
}
static void set_rate(Graph *g) { M(g->sound, 17, u32)(g->sound, (u32)(g->rate * g->speed)); }

static u32 render(Graph *g, const u16 *name) {
    if (!name) return POINTER;
    if (g->sound) return UNSUPPORTED; // One source for each graph.
    u32 h = CreateFileW(name, 0x80000000u, 1, NULL, 3, 0, 0);
    if (h == UINT32_MAX) return NOT_FOUND;
    int64_t size = 0;
    u32 status = 0, done = 0;
    if (!GetFileSizeEx(h, &size) || size <= 0) status = UNKNOWN_TYPE;
    else if (size > MAX_FILE) status = CANNOT_RENDER;
    else if (!(g->file = malloc((u32)size))) status = OOM;
    while (!status && g->bytes < (u32)size) {
        if (!ReadFile(h, g->file + g->bytes, (u32)size - g->bytes, &done, NULL)) status = FAILED;
        else if (!done) break;
        g->bytes += done;
    }
    CloseHandle(h);
    if (!status) status = open_source(g);
    if (!status && DirectSoundCreate8(NULL, (void **)&g->device, NULL)) status = NO_HARDWARE;
    if (!status) {
        u32 align = g->channels * g->bits / 8;
        struct {
            u16 tag, channels;
            u32 rate, bytes;
            u16 align, bits, extra;
        } format = {1, (u16)g->channels, g->rate, g->rate * align, (u16)align, (u16)g->bits, 0};
        // Position, global focus, volume, pan and frequency control.
        u32 desc[9] = {36, 0x180e0, g->rate * align, 0, U(&format)};
        if (M(g->device, 3, u32 *, Object **, void *)(g->device, desc, &g->sound, NULL)) status = CANNOT_RENDER;
    }
    if (status) {
        if (g->device) M(g->device, 2)(g->device);
        free(g->file);
        g->device = NULL;
        g->file = NULL;
        g->bytes = g->compressed = 0;
        g->total = 0;
        return status;
    }
    g->stop = g->total;
    M(g->sound, 15, int)(g->sound, g->volume);
    M(g->sound, 16, int)(g->sound, g->balance);
    set_rate(g);
    return 0;
}

static u32 CALL retain(Face *f) { return __atomic_add_fetch(&f->graph->refs, 1, __ATOMIC_RELAXED); }
static u32 CALL release(Face *f) {
    Graph *g = f->graph;
    u32 left = __atomic_sub_fetch(&g->refs, 1, __ATOMIC_ACQ_REL);
    if (left) return left;
    if (g->thread) {
        enter(g);
        g->quit = 1;
        leave(g, 0);
        SetEvent(g->wake);
        WaitForSingleObject(g->thread, UINT32_MAX);
        CloseHandle(g->thread);
    }
    if (g->sound) M(g->sound, 2)(g->sound);
    if (g->device) M(g->device, 2)(g->device);
    CloseHandle(g->wake);
    CloseHandle(g->signal);
    free(g->file);
    free(g);
    return 0;
}
static const u32 unknown_iid[] = {0, 0, 0xc0, 0x46000000}, factory_iid[] = {1, 0, 0xc0, 0x46000000};
static u32 CALL query(Face *f, const u32 *iid, void **out) {
    static const struct {
        u32 iid[4], face;
    } table[] = {
        {{0, 0, 0xc0, 0x46000000}, GRAPH},
        {{0x56a8689f, 0x11ce0ad4, 0x20003ab0, 0x70a70baf}, GRAPH}, // IFilterGraph
        {{0x56a868a9, 0x11ce0ad4, 0x20003ab0, 0x70a70baf}, GRAPH}, // IGraphBuilder
        {{0x00020400, 0, 0xc0, 0x46000000}, CONTROL},              // IDispatch
        {{0x56a868b1, 0x11ce0ad4, 0x20003ab0, 0x70a70baf}, CONTROL},
        {{0x56a868b6, 0x11ce0ad4, 0x20003ab0, 0x70a70baf}, EVENT}, // IMediaEvent
        {{0x56a868c0, 0x11ce0ad4, 0x20003ab0, 0x70a70baf}, EVENT}, // IMediaEventEx
        {{0x36b73880, 0x11cfc2c8, 0x8000468b, 0x60ef6c5f}, SEEKING},
        {{0x56a868b2, 0x11ce0ad4, 0x20003ab0, 0x70a70baf}, POSITION},
        {{0x56a868b3, 0x11ce0ad4, 0x20003ab0, 0x70a70baf}, AUDIO},
    };
    if (!iid || !out) return POINTER;
    *out = NULL;
    for (u32 i = 0; i < sizeof table / sizeof *table; ++i)
        if (same(iid, table[i].iid)) {
            retain(f);
            *out = &f->graph->face[table[i].face];
            return 0;
        }
    return NO_INTERFACE;
}

// IFilterGraph and IGraphBuilder
static u32 CALL no_filter(Face *f, void *filter, const u16 *name) { return (void)f, (void)filter, (void)name, UNSUPPORTED; }
static u32 CALL no_pin(Face *f, void *pin) { return (void)f, (void)pin, UNSUPPORTED; }
static u32 CALL no_link(Face *f, void *from, void *to, void *type) {
    return (void)f, (void)from, (void)to, (void)type, UNSUPPORTED;
}
static u32 CALL no_enum(Face *f, void **out) {
    (void)f;
    if (!out) return POINTER;
    *out = NULL;
    return UNSUPPORTED;
}
static u32 CALL no_find(Face *f, const u16 *name, void **out) {
    (void)f;
    if (!name || !out) return POINTER;
    *out = NULL;
    return NOT_FOUND;
}
static u32 CALL no_source(Face *f, const u16 *file, const u16 *name, void **out) {
    (void)file, (void)name;
    return no_enum(f, out);
}
static u32 CALL sync_source(Face *f, void *clock) { return (void)f, (void)clock, 0; }
static u32 CALL proceed(Face *f) { return (void)f, 0; }
static u32 CALL render_file(Face *f, const u16 *name, const u16 *list) {
    (void)list;
    enter(f->graph);
    return leave(f->graph, render(f->graph, name));
}
static u32 CALL log_file(Face *f, u32 file) { return (void)f, (void)file, 0; }

// IDispatch without type information
static u32 CALL type_count(Face *f, u32 *out) {
    (void)f;
    if (!out) return POINTER;
    *out = 0;
    return 0;
}
static u32 CALL no_type(Face *f, u32 index, u32 locale, void **out) { return (void)index, (void)locale, no_enum(f, out); }
static u32 CALL no_names(Face *f, const void *iid, void *names, u32 count, u32 locale, void *ids) {
    return (void)f, (void)iid, (void)names, (void)count, (void)locale, (void)ids, UNSUPPORTED;
}
static u32 CALL no_invoke(Face *f, u32 id, const void *iid, u32 locale, u32 flags, void *args, void *result, void *info,
                          u32 *bad) {
    return (void)f, (void)id, (void)iid, (void)locale, (void)flags, (void)args, (void)result, (void)info, (void)bad,
           UNSUPPORTED;
}

// IMediaControl
static u32 CALL run(Face *f) { return change(f->graph, RUNNING); }
static u32 CALL pause(Face *f) { return change(f->graph, PAUSED); }
static u32 CALL stop(Face *f) { return change(f->graph, STOPPED); }
static u32 CALL get_state(Face *f, u32 wait, u32 *out) {
    (void)wait; // Transitions finish before the control call returns.
    if (!out) return POINTER;
    enter(f->graph);
    *out = f->graph->state;
    return leave(f->graph, 0);
}
static u32 CALL control_render(Face *f, const u16 *name) { return render_file(f, name, NULL); }

// IMediaEventEx
static u32 CALL event_handle(Face *f, u32 *out) {
    if (!out) return POINTER;
    *out = f->graph->signal;
    return 0;
}
static u32 pop(Graph *g, u32 index, Event *out) {
    *out = g->events[index];
    --g->event_count;
    for (u32 i = index; i < g->event_count; ++i) g->events[i] = g->events[i + 1];
    if (!g->event_count) ResetEvent(g->signal);
    return 0;
}
static u32 CALL get_event(Face *f, u32 *code, u32 *first, u32 *second, u32 wait) {
    Graph *g = f->graph;
    if (!code || !first || !second) return POINTER;
    Event e = {0};
    u32 begin = GetTickCount(), result = ABORTED;
    for (;;) {
        enter(g);
        if (g->event_count) result = pop(g, 0, &e);
        leave(g, 0);
        u32 spent = GetTickCount() - begin;
        if (!result || (wait != UINT32_MAX && spent >= wait)) break;
        WaitForSingleObject(g->signal, wait == UINT32_MAX ? wait : wait - spent);
    }
    *code = e.code;
    *first = e.first;
    *second = e.second;
    return result;
}
static u32 CALL wait_complete(Face *f, u32 wait, u32 *code) {
    Graph *g = f->graph;
    if (!code) return POINTER;
    *code = 0;
    u32 begin = GetTickCount();
    for (;;) {
        enter(g);
        if (g->state != RUNNING) return leave(g, WRONG_STATE);
        if (g->done || !g->sound) {
            for (u32 i = 0; i < g->event_count; ++i)
                if (g->events[i].code == EC_COMPLETE) {
                    Event e;
                    pop(g, i, &e);
                    break;
                }
            *code = EC_COMPLETE;
            return leave(g, 0);
        }
        leave(g, 0);
        if (wait != UINT32_MAX && GetTickCount() - begin >= wait) return ABORTED;
        Sleep(10);
    }
}
static u32 CALL handling(Face *f, u32 code) { return (void)f, code == EC_COMPLETE ? 0 : 1; }
static u32 CALL free_params(Face *f, u32 code, u32 first, u32 second) {
    return (void)f, (void)code, (void)first, (void)second, 0;
}
static u32 CALL notify_window(Face *f, u32 window, u32 message, u32 data) {
    Graph *g = f->graph;
    enter(g);
    g->notify_window = window;
    g->notify_message = message;
    g->notify_data = data;
    return leave(g, 0);
}
static u32 CALL set_flags(Face *f, u32 flags) {
    if (flags & ~1u) return BAD;
    f->graph->notify_flags = flags;
    return 0;
}
static u32 CALL get_flags(Face *f, u32 *out) {
    if (!out) return POINTER;
    *out = f->graph->notify_flags;
    return 0;
}

// IMediaSeeking and IMediaPosition
static const u32 media_time[] = {0x7b785574, 0x11cf8c82, 0xaa000cbc, 0xf674ac00};
static double seconds(Graph *g, double frames) { return g->rate ? frames / g->rate : 0; }
static u32 read_time(Graph *g, int which, double unit, double *out) {
    enter(g);
    if (!g->sound) return leave(g, NOT_CONNECTED);
    *out = seconds(g, which == 0 ? g->total : which == 1 ? g->stop : current(g)) * unit;
    return leave(g, 0);
}
static double frame_of(Graph *g, double time) {
    double frame = time * g->rate;
    // Finish on whole sample frames, inside the file.
    return frame <= 0 ? 0 : frame >= g->total ? g->total : (double)(u32)(frame + 0.5);
}
// Negative times leave a value as it is.
static u32 move(Graph *g, double at, double stop) {
    enter(g);
    if (!g->sound) return leave(g, NOT_CONNECTED);
    if (stop >= 0) g->stop = frame_of(g, stop);
    if (at >= 0) {
        rewind_to(g, frame_of(g, at));
        if (g->state != STOPPED) prepare(g);
        if (g->state == RUNNING) M(g->sound, 12, u32, u32, u32)(g->sound, 0, 0, 1);
    }
    SetEvent(g->wake);
    return leave(g, 0);
}
static u32 speed(Graph *g, double value) {
    if (!(value > 0)) return value < 0 ? UNSUPPORTED : BAD;
    enter(g);
    if (g->sound && (g->rate * value < 100 || g->rate * value > 200000)) return leave(g, UNSUPPORTED);
    g->speed = value;
    if (g->sound) set_rate(g);
    return leave(g, 0);
}
static u32 CALL capabilities(Face *f, u32 *out) {
    (void)f;
    if (!out) return POINTER;
    *out = 0x3f; // absolute, forwards, backwards, current, stop, duration
    return 0;
}
static u32 CALL check_capabilities(Face *f, u32 *flags) {
    (void)f;
    if (!flags) return POINTER;
    u32 wanted = *flags;
    *flags &= 0x3f;
    return *flags == wanted ? 0 : *flags ? 1 : FAILED;
}
static u32 CALL supported_format(Face *f, const u32 *format) {
    (void)f;
    return !format ? POINTER : same(format, media_time) ? 0 : 1;
}
static u32 CALL get_format(Face *f, u32 *out) {
    (void)f;
    if (!out) return POINTER;
    __builtin_memcpy(out, media_time, 16);
    return 0;
}
static u32 CALL set_format(Face *f, const u32 *format) {
    if (!format) return POINTER;
    return same(format, media_time) ? f->graph->state == STOPPED ? 0 : WRONG_STATE : BAD;
}
#define TIME(name, which)                                                              \
    static u32 CALL name(Face *f, int64_t *out) {                                      \
        double value = 0;                                                              \
        if (!out) return POINTER;                                                      \
        u32 result = read_time(f->graph, which, SECOND, &value);                       \
        *out = (int64_t)value;                                                         \
        return result;                                                                 \
    }                                                                                  \
    static u32 CALL name##_seconds(Face *f, double *out) {                             \
        return out ? read_time(f->graph, which, 1, out) : POINTER;                     \
    }
TIME(duration, 0)
TIME(stop_time, 1)
TIME(position, 2)
static u32 CALL convert(Face *f, int64_t *out, const u32 *to, int64_t in, const u32 *from) {
    (void)f;
    if (!out) return POINTER;
    if ((to && !same(to, media_time)) || (from && !same(from, media_time))) return BAD;
    *out = in;
    return 0;
}
static u32 CALL positions(Face *f, int64_t *at, int64_t *stop) {
    int64_t skip;
    u32 result = position(f, at ? at : &skip);
    return result ? result : stop_time(f, stop ? stop : &skip);
}
static u32 CALL set_positions(Face *f, int64_t *at, u32 at_flags, int64_t *stop, u32 stop_flags) {
    Graph *g = f->graph;
    u32 first = at_flags & 3, last = stop_flags & 3;
    int64_t now, end;
    if ((first && !at) || (last && !stop)) return POINTER;
    if (first == 3) return BAD; // Only a stop time can be incremental.
    u32 result = positions(f, &now, &end);
    if (result) return result;
    if (first) now = first == 2 ? now + *at : *at;
    if (last) end = last == 1 ? *stop : last == 2 ? end + *stop : now + *stop;
    if (now < 0) now = 0;
    if (end < 0) end = 0;
    result = move(g, first ? (double)now / SECOND : -1, last ? (double)end / SECOND : -1);
    if (at && at_flags & 8) *at = now;
    if (stop && stop_flags & 8) *stop = end;
    return result ? result : first || last ? 0 : 1;
}
static u32 CALL available(Face *f, int64_t *first, int64_t *last) {
    int64_t end;
    u32 result = duration(f, &end);
    if (first) *first = 0;
    if (last) *last = end;
    return result;
}
static u32 CALL put_speed(Face *f, double value) { return speed(f->graph, value); }
static u32 CALL get_speed(Face *f, double *out) {
    if (!out) return POINTER;
    *out = f->graph->speed;
    return 0;
}
static u32 CALL preroll(Face *f, int64_t *out) {
    (void)f;
    if (!out) return POINTER;
    *out = 0;
    return 0;
}
static u32 CALL preroll_seconds(Face *f, double *out) {
    (void)f;
    if (!out) return POINTER;
    *out = 0;
    return 0;
}
static u32 CALL no_preroll(Face *f, double value) { return (void)f, (void)value, UNSUPPORTED; }
static u32 CALL put_position(Face *f, double value) { return value >= 0 ? move(f->graph, value, -1) : BAD; }
static u32 CALL put_stop(Face *f, double value) { return value >= 0 ? move(f->graph, -1, value) : BAD; }
static u32 CALL can_seek(Face *f, int *out) {
    (void)f;
    if (!out) return POINTER;
    *out = -1; // OATRUE
    return 0;
}

// IBasicAudio in hundredths of a decibel
#define LEVEL(name, field, method, low, high)                                          \
    static u32 CALL put_##name(Face *f, int value) {                                   \
        Graph *g = f->graph;                                                           \
        if (value < (low) || value > (high)) return BAD;                               \
        enter(g);                                                                      \
        if (!g->sound) return leave(g, NOT_CONNECTED);                                 \
        g->field = value;                                                              \
        return leave(g, M(g->sound, method, int)(g->sound, value));                    \
    }                                                                                  \
    static u32 CALL get_##name(Face *f, int *out) {                                    \
        if (!out) return POINTER;                                                      \
        *out = f->graph->field;                                                        \
        return f->graph->sound ? 0 : NOT_CONNECTED;                                    \
    }
LEVEL(volume, volume, 15, -10000, 0)
LEVEL(balance, balance, 16, -10000, 10000)

#define UNKNOWN query, retain, release
#define DISPATCH UNKNOWN, type_count, no_type, no_names, no_invoke
static void *const graph_vt[18] = {
    UNKNOWN,       no_filter, no_pin,  no_enum,     no_find,   no_link,  no_pin,      no_pin,
    sync_source,   no_filter, no_pin,  render_file, no_source, log_file, proceed, proceed,
};
static void *const control_vt[16] = {
    DISPATCH, run, pause, stop, get_state, control_render, no_find, no_enum, no_enum, stop,
};
static void *const event_vt[16] = {
    DISPATCH, event_handle, get_event, wait_complete, handling, handling, free_params, notify_window, set_flags, get_flags,
};
static void *const seeking_vt[20] = {
    UNKNOWN,   capabilities, check_capabilities, supported_format, get_format, get_format, supported_format,
    set_format, duration,    stop_time,          position,         convert,    set_positions, positions,
    available, put_speed,    get_speed,          preroll,
};
static void *const position_vt[18] = {
    DISPATCH,        duration_seconds, put_position, position_seconds, stop_time_seconds, put_stop,
    preroll_seconds, no_preroll,       put_speed,    get_speed,        can_seek,          can_seek,
};
static void *const audio_vt[11] = {DISPATCH, put_volume, get_volume, put_balance, get_balance};

// A stateless class factory
static u32 CALL factory_ref(void *f) { return (void)f, 1; }
static u32 CALL factory_query(void *f, const u32 *iid, void **out) {
    if (!iid || !out) return POINTER;
    *out = same(iid, unknown_iid) || same(iid, factory_iid) ? f : NULL;
    return *out ? 0 : NO_INTERFACE;
}
static u32 CALL factory_create(void *f, void *outer, const u32 *iid, void **out) {
    (void)f;
    if (!iid || !out) return POINTER;
    *out = NULL;
    if (outer) return 0x80040110; // CLASS_E_NOAGGREGATION
    Graph *g = malloc(sizeof *g);
    if (!g) return OOM;
    __builtin_memset(g, 0, sizeof *g);
    static void *const *const tables[FACES] = {graph_vt, control_vt, event_vt, seeking_vt, position_vt, audio_vt};
    for (u32 i = 0; i < FACES; ++i) g->face[i] = (Face){tables[i], g};
    g->refs = 1;
    g->speed = 1;
    g->wake = CreateEventW(NULL, 0, 0, NULL);
    g->signal = CreateEventW(NULL, 1, 0, NULL);
    u32 result = g->wake && g->signal ? query(g->face, iid, out) : OOM;
    release(g->face);
    return result;
}
static u32 CALL factory_lock(void *f, int lock) { return (void)f, (void)lock, 0; }

int wxe_graph_class(const void *id) {
    static const u32 graph[] = {0xe436ebb3, 0x11ce524f, 0x2000539f, 0x70a70baf};
    static const u32 no_thread[] = {0xe436ebb8, 0x11ce524f, 0x2000539f, 0x70a70baf};
    return same(id, graph) || same(id, no_thread);
}
u32 wxe_graph_factory(const void *iid, void **out) {
    static void *const vt[5] = {factory_query, factory_ref, factory_ref, factory_create, factory_lock};
    static void *const *const factory = vt;
    return factory_query((void *)&factory, iid, out);
}
