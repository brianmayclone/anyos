// SPDX-License-Identifier: MIT
// PE32 DirectShow filter graph: plays an MP3 and a WAV file, seeks, changes
// the stop time and rate and waits for EC_COMPLETE. Expect exit 0.
#include <stdint.h>
typedef uint32_t U;
typedef int32_t I;
typedef int64_t L;
typedef struct {
    void **vt;
} Object;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U WaitForSingleObject(U, U);
API void Sleep(U);
API U GetTickCount(void);
API U CreateFileW(const uint16_t *, U, U, void *, U, U, U);
API int WriteFile(U, const void *, U, U *, void *);
API int CloseHandle(U);
API int DeleteFileW(const uint16_t *);
API U GetTempPathW(U, uint16_t *);
API U CoInitialize(void *);
API U CoCreateInstance(const U *, void *, U, const U *, void **);
#define M(o, n, ...) ((U(__stdcall *)(Object *, ##__VA_ARGS__))((o)->vt[n]))
#define NEED(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define OK(x) NEED((x) == 0)
int _fltused;
void *memset(void *p, int v, unsigned n) { for (char *c = p; n--;) *c++ = (char)v; return p; }
void *memcpy(void *p, const void *q, unsigned n) { const char *s = q; for (char *c = p; n--;) *c++ = *s++; return p; }
__asm__(".section .rdata,\"dr\"\n.globl _tone\n.globl _tone_end\n_tone: .incbin \"tone.mp3\"\n_tone_end: .byte 0\n.text");
extern const uint8_t tone[], tone_end[];

#define DS(a) {a, 0x11ce0ad4, 0x20003ab0, 0x70a70baf}
static const U graph_class[] = {0xe436ebb3, 0x11ce524f, 0x2000539f, 0x70a70baf};
static const U graph_iid[] = DS(0x56a868a9), control_iid[] = DS(0x56a868b1), event_iid[] = DS(0x56a868c0);
static const U place_iid[] = DS(0x56a868b2), audio_iid[] = DS(0x56a868b3), video_iid[] = DS(0x56a868b4);
static const U seek_iid[] = {0x36b73880, 0x11cfc2c8, 0x8000468b, 0x60ef6c5f};
static uint16_t path[300];
static const uint16_t *file(const char *name) {
    U n = GetTempPathW(280, path);
    NEED(n && n < 280);
    do path[n++] = (uint8_t)*name; while (*name++);
    return path;
}
static void save(const uint16_t *name, const void *a, U an, const void *b, U bn) {
    U done, h = CreateFileW(name, 0x40000000, 0, 0, 2, 0, 0);
    NEED(h != UINT32_MAX);
    NEED(WriteFile(h, a, an, &done, 0) && done == an);
    NEED(WriteFile(h, b, bn, &done, 0) && done == bn);
    NEED(CloseHandle(h));
}
typedef struct {
    Object *graph, *control, *event, *seek, *place, *audio;
} Player;
static Player open(void) {
    Player p;
    OK(CoCreateInstance(graph_class, 0, 3, graph_iid, (void **)&p.graph));
#define FACE(f, i) OK(M(p.graph, 0, const U *, Object **)(p.graph, i, &p.f))
    FACE(control, control_iid);
    FACE(event, event_iid);
    FACE(seek, seek_iid);
    FACE(place, place_iid);
    FACE(audio, audio_iid);
    return p;
}
static void close(Player *p) {
    M(p->control, 2)(p->control);
    M(p->event, 2)(p->event);
    M(p->seek, 2)(p->seek);
    M(p->place, 2)(p->place);
    M(p->audio, 2)(p->audio);
    NEED(M(p->graph, 2)(p->graph) == 0);
}
static L at(Player *p) {
    L now = -1;
    OK(M(p->seek, 12, L *)(p->seek, &now));
    return now;
}
static void run(Player *p) { NEED(M(p->control, 7)(p->control) <= 1); }

void mainCRTStartup(void) {
    NEED(CoInitialize(0) <= 1);
    Player p = open();
    void *none = &p;
    NEED(M(p.graph, 0, const U *, void **)(p.graph, video_iid, &none) == 0x80004002u && !none);
    NEED(M(p.graph, 13, const uint16_t *, void *)(p.graph, file("missing.mp3"), 0) == 0x80040216u);
    save(file("quartz.bin"), "not a sound file", 16, "", 0);
    NEED(M(p.graph, 13, const uint16_t *, void *)(p.graph, path, 0) & 0x80000000u);
    DeleteFileW(path);

    // MP3: two seconds and at most three padding frames.
    save(file("quartz.mp3"), tone, (U)(tone_end - tone), "", 0);
    OK(M(p.graph, 13, const uint16_t *, void *)(p.graph, path, 0));
    DeleteFileW(path);
    L length = 0, stop = 0, time;
    OK(M(p.seek, 10, L *)(p.seek, &length));
    NEED(length >= 20000000 && length < 20900000);
    OK(M(p.seek, 11, L *)(p.seek, &stop));
    NEED(stop == length && at(&p) == 0);
    U state = 9, signal = 0, code = 0, tick;
    OK(M(p.control, 10, U, U *)(p.control, 0, &state));
    NEED(state == 0);
    OK(M(p.audio, 7, I)(p.audio, -300));
    NEED(M(p.audio, 7, I)(p.audio, 1) == 0x80070057u);
    I volume = 0;
    OK(M(p.audio, 8, I *)(p.audio, &volume));
    NEED(volume == -300);
    OK(M(p.event, 7, U *)(p.event, &signal));
    NEED(M(p.event, 9, U, U *)(p.event, 0, &code) == 0x80040227u);
    NEED(WaitForSingleObject(signal, 0) == 258);
    tick = GetTickCount();
    run(&p);
    OK(M(p.control, 10, U, U *)(p.control, 0, &state));
    NEED(state == 2);
    Sleep(500);
    time = at(&p);
    NEED(time > 2500000 && time < 7000000);
    NEED(M(p.event, 9, U, U *)(p.event, 50, &code) == 0x80004004u && !code);
    NEED(WaitForSingleObject(signal, 4000) == 0);
    tick = GetTickCount() - tick;
    NEED(tick > 1800 && tick < 2800);
    U a, b;
    OK(M(p.event, 8, U *, U *, U *, U)(p.event, &code, &a, &b, 0));
    NEED(code == 1 && a == 0);
    OK(M(p.event, 12, U, U, U)(p.event, code, a, b));
    NEED(M(p.event, 8, U *, U *, U *, U)(p.event, &code, &a, &b, 20) == 0x80004004u);
    NEED(at(&p) == length);

    // Pause keeps the position. Stop does not rewind.
    time = 5000000;
    OK(M(p.seek, 14, L *, U, L *, U)(p.seek, &time, 1, 0, 0));
    Sleep(200);
    NEED(M(p.control, 8)(p.control) <= 1);
    time = at(&p);
    NEED(time > 5500000 && time < 9000000);
    Sleep(100);
    NEED(at(&p) == time);
    OK(M(p.control, 9)(p.control));
    L still = at(&p);
    NEED(still >= time - 1000 && still <= time + 1000);

    // Play 1.0 to 1.4 s through the relative stop flag and the double view.
    time = 10000000;
    stop = 4000000;
    OK(M(p.seek, 14, L *, U, L *, U)(p.seek, &time, 1 | 8, &stop, 3 | 8));
    NEED(time == 10000000 && stop == 14000000);
    double seconds = 0;
    OK(M(p.place, 9, double *)(p.place, &seconds));
    NEED(seconds > 0.999 && seconds < 1.001);
    tick = GetTickCount();
    run(&p);
    OK(M(p.event, 9, U, U *)(p.event, 3000, &code));
    tick = GetTickCount() - tick;
    NEED(code == 1 && tick >= 330 && tick < 900);
    close(&p);

    // WAV, 0.5 s stereo at half speed. One graph can end while it plays.
    static int16_t pcm[2 * 11025];
    for (U i = 0; i < 11025; ++i) pcm[2 * i] = (int16_t)((i / 25 & 1) ? 6000 : -6000);
    static const U head[] = {0x46464952, 36 + sizeof pcm, 0x45564157, 0x20746d66, 16, 0x20001,
                             22050, 88200, 0x100004, 0x61746164, sizeof pcm};
    save(file("quartz.wav"), head, 44, pcm, sizeof pcm);
    p = open();
    OK(M(p.graph, 13, const uint16_t *, void *)(p.graph, path, 0));
    DeleteFileW(path);
    OK(M(p.seek, 10, L *)(p.seek, &length));
    NEED(length == 5000000);
    OK(M(p.seek, 17, double)(p.seek, 0.5));
    tick = GetTickCount();
    run(&p);
    OK(M(p.event, 9, U, U *)(p.event, 3000, &code));
    tick = GetTickCount() - tick;
    NEED(tick > 850 && tick < 1600);
    OK(M(p.place, 8, double)(p.place, 0));
    Sleep(50);
    close(&p);
    ExitProcess(0);
}
