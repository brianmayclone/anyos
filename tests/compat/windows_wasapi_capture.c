// SPDX-License-Identifier: MIT
// Records from the microphone through WASAPI for up to 20 seconds, shared mode
// with events, at 48 kHz float and at 44.1 kHz in 16 bits. The user allows it
// meanwhile. Exits with 0 after half a second of sound, with 30 when it heard
// only silence, and with 20 without a microphone. Other codes name the check.
// With LOOPBACK it plays a tone of 1 kHz and records the sound of the system.
#include <stdint.h>
typedef uintptr_t H;
typedef unsigned U;
typedef unsigned short W;
#define API __declspec(dllimport)
#define STD __stdcall
typedef struct { U a; W b, c; unsigned char d[8]; } Guid;
typedef struct Com { void **v; } Com;
#pragma pack(push, 1)
typedef struct { W tag, channels; U rate, bytes; W align, bits, extra; } Format;
#pragma pack(pop)
#define M(o, n, ...) ((U(STD *)(__VA_ARGS__))(o)->v[n])
API __declspec(noreturn) void STD ExitProcess(U);
API H STD CreateEventW(void *, int, int, const W *);
API U STD WaitForSingleObject(H, U);
API U STD GetTickCount(void);
API U STD CoInitializeEx(void *, U);
API U STD CoCreateInstance(const Guid *, void *, U, const Guid *, void **);
#define CHECK(n, what) do { if (!(what)) ExitProcess(n); } while (0)
int _fltused = 1;
static const Guid cls = {0xbcde0395, 0xe52f, 0x467c, {0x8e, 0x3d, 0xc4, 0x57, 0x92, 0x91, 0x69, 0x2e}};
static const Guid list = {0xa95664d2, 0x9614, 0x4f35, {0xa7, 0x46, 0xde, 0x8d, 0xb6, 0x36, 0x17, 0xe6}};
static const Guid client_id = {0x1cb9ad4c, 0xdbfa, 0x4c32, {0xb1, 0x78, 0xc2, 0xf5, 0x68, 0xa7, 0x03, 0xb2}};
static const Guid render_id = {0xf294acfc, 0x3146, 0x4483, {0xa7, 0xbf, 0xad, 0xdc, 0xa7, 0xc2, 0x60, 0xe2}};
static const Guid capture_id = {0xc8adbd64, 0xe71e, 0x48a0, {0xa4, 0xde, 0x18, 0x5c, 0x39, 0x5c, 0xd3, 0x17}};

#ifdef LOOPBACK
enum { FLOW = 0, FLAGS = 0x20000 };
static Com *player, *play;
static U phase, room;
static void tone(void) {
    static const Format f = {1, 2, 48000, 192000, 4, 16, 0};
    static const Guid *const id = &render_id;
    U waiting = 0;
    if (!room) {
        CHECK(40, !M(player, 3, Com *, U, U, int64_t, int64_t, const Format *, void *)(player, 0, 0, 2000000, 0, &f, 0));
        CHECK(41, !M(player, 14, Com *, const Guid *, Com **)(player, id, &play) && !M(player, 4, Com *, U *)(player, &room));
        CHECK(42, !M(player, 10, Com *)(player));
    }
    CHECK(43, !M(player, 6, Com *, U *)(player, &waiting) && waiting <= room);
    short *out = 0;
    U n = room - waiting;
    if (!n) return;
    CHECK(44, !M(play, 3, Com *, U, void **)(play, n, (void **)&out));
    // A triangle of 48 frames
    for (U i = 0; i < n; ++i, phase = (phase + 1) % 48) {
        int x = (int)(phase < 24 ? phase : 48 - phase) * 800 - 9600;
        out[2 * i] = out[2 * i + 1] = (short)x;
    }
    CHECK(45, !M(play, 4, Com *, U, U)(play, n, 0));
}
#else
enum { FLOW = 1, FLAGS = 0 };
static void tone(void) {}
#endif

static Com *open_client(Com *device, const Format *f, U flags, H event, Com **capture) {
    Com *c = 0, *wrong = 0;
    U size = 0;
    CHECK(4, !M(device, 3, Com *, const Guid *, U, void *, Com **)(device, &client_id, 23, 0, &c));
    CHECK(5, !M(c, 3, Com *, U, U, int64_t, int64_t, const Format *, void *)(c, 0, flags | FLAGS, 2000000, 0, f, 0));
    CHECK(6, !M(c, 13, Com *, H)(c, event) && !M(c, 4, Com *, U *)(c, &size) && size >= f->rate / 5);
    CHECK(7, M(c, 14, Com *, const Guid *, Com **)(c, &render_id, &wrong) && !wrong);
    CHECK(8, !M(c, 14, Com *, const Guid *, Com **)(c, &capture_id, capture));
    CHECK(9, !M(c, 10, Com *)(c));
    return c;
}
// Frames with sound within the given time. Every second has to bring its frames.
static U listen(Com *c, Com *capture, const Format *f, H event, U ms, U enough) {
    U loud = 0, total = 0, start = GetTickCount(), spent;
    uint64_t expected = 0;
    U rises = 0;
    float before = 0;
    while ((spent = GetTickCount() - start) < ms && loud < enough) {
        tone();
        CHECK(10, !WaitForSingleObject(event, 2000));
        for (;;) {
            U next = 0, n = 0, flags = 0;
            uint64_t position = 0, when = 0;
            void *data = 0;
            CHECK(11, !M(capture, 5, Com *, U *)(capture, &next));
            if (!next) break;
            CHECK(12, !M(capture, 3, Com *, void **, U *, U *, uint64_t *, uint64_t *)(capture, &data, &n, &flags, &position, &when));
            CHECK(13, data && n == next && when && position >= expected);
            CHECK(14, M(capture, 4, Com *, U)(capture, n - 1) == 0x88890009u); // all or nothing
            for (U i = 0; i < n; ++i) {
                float x = f->bits == 32 ? ((float *)data)[i * f->channels] : ((short *)data)[i * f->channels] / 32768.0f;
                if (flags & 2) CHECK(15, x == 0);
                loud += x > 0.01f || x < -0.01f;
                rises += before < 0 && x >= 0;
                before = x;
            }
            CHECK(16, !M(capture, 4, Com *, U)(capture, n));
            expected = position + n;
            total += n;
        }
    }
    // Silence and sound both come at the pace of the clock.
    if (spent >= 2000) CHECK(17, total > f->rate / 1000 * spent / 2 && total < f->rate / 1000 * spent * 3 / 2);
    // 1 kHz has one rise in 48 frames, a gap or a click adds or takes some.
    if (FLAGS != 0 && loud >= enough) CHECK(19, rises > enough / (f->rate / 1000) - 12 && rises < enough / (f->rate / 1000) + 40);
    CHECK(18, !M(c, 11, Com *)(c) && !M(c, 12, Com *)(c));
    M(capture, 2, Com *)(capture);
    M(c, 2, Com *)(c);
    return loud;
}
void mainCRTStartup(void) {
    static const Format native = {3, 2, 48000, 384000, 8, 32, 0}, other = {1, 1, 44100, 88200, 2, 16, 0};
    Com *e = 0, *d = 0, *all = 0, *capture = 0;
    U count = 0, flow = 9;
    CoInitializeEx(0, 0);
    CHECK(3, !CoCreateInstance(&cls, 0, 23, &list, (void **)&e));
    if (M(e, 4, Com *, U, U, Com **)(e, FLOW, 0, &d)) ExitProcess(20);
#ifdef LOOPBACK
    CHECK(46, !M(d, 3, Com *, const Guid *, U, void *, Com **)(d, &client_id, 23, 0, &player));
#endif
    CHECK(21, !M(e, 3, Com *, U, U, Com **)(e, FLOW, 1, &all) && !M(all, 3, Com *, U *)(all, &count) && count == 1);
    static const Guid endpoint = {0x1be09788, 0x6894, 0x4089, {0x85, 0x86, 0x9a, 0x2a, 0x6c, 0x26, 0x5a, 0xc5}};
    Com *view = 0;
    CHECK(22, !M(d, 0, Com *, const Guid *, Com **)(d, &endpoint, &view) && !M(view, 3, Com *, U *)(view, &flow) && flow == FLOW);
    H event = CreateEventW(0, 0, 0, 0);
    Com *c = open_client(d, &native, 0x40000, event, &capture);
    if (listen(c, capture, &native, event, 20000, 24000) < 24000) ExitProcess(30);
    c = open_client(d, &other, 0x80040000u, event, &capture);
    if (listen(c, capture, &other, event, 20000, 22050) < 22050) ExitProcess(31);
    ExitProcess(0);
}
