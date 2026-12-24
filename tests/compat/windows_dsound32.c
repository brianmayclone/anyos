// SPDX-License-Identifier: MIT
// PE32 DirectSound 8. Plays 440 Hz left, 880 Hz right through a looping
// buffer, then 1000 Hz from a 3D source on the right. Expect exit 0.
#include <stdint.h>
typedef uint32_t U;
typedef int32_t I;
typedef struct {
    void **vt;
} Object;
#define API __declspec(dllimport) __stdcall
API __declspec(noreturn) void ExitProcess(U);
API U LoadLibraryA(const char *);
API void *GetProcAddress(U, const char *);
API U CreateEventA(void *, int, int, const char *);
API U WaitForSingleObject(U, U);
API void Sleep(U);
API U GetTickCount(void);
API U GetDesktopWindow(void);
API U CoInitialize(void *);
API void CoUninitialize(void);
API U CoCreateInstance(const U *, void *, U, const U *, void *);
#ifdef STATIC_IMPORT
API U DirectSoundCreate8(const U *, Object **, void *);
#endif
#define M(o, n, ...) ((U(__stdcall *)(Object *, ##__VA_ARGS__))((o)->vt[n]))
#define NEED(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define OK(x) NEED((x) == 0)
#define BAD 0x80070057u
#define CONTROL 0x8878001eu
int _fltused;
void *memset(void *p, int v, unsigned n) { for (char *c = p; n--;) *c++ = (char)v; return p; }
void *memcpy(void *p, const void *q, unsigned n) { const char *s = q; for (char *c = p; n--;) *c++ = *s++; return p; }

static const U sound8[] = {0xc50a7e93, 0x4834f395, 0xa97ff69e, 0x6609e59d};
static const U buffer8[] = {0x6825a449, 0x4d827524, 0xe3500f92, 0x1eabb36a};
static const U listener[] = {0x279afa84, 0x11ce4981, 0x200021a5, 0x60e50baf};
static const U source[] = {0x279afa86, 0x11ce4981, 0x200021a5, 0x60e50baf};
static const U notify[] = {0xb0210783, 0x11d089cd, 0xa00008af, 0x16cd25c9};
typedef struct { uint16_t tag, channels; U rate, bytes; uint16_t align, bits, extra; } __attribute__((packed)) Format;
typedef struct { Format base; uint16_t valid; U mask, subtype[4]; } __attribute__((packed)) Wide;
typedef struct { U size, flags, bytes, reserved; const Format *format; U guid[4]; } Desc;

// Integer rotation: a sine of amplitude 8000 without a math library.
static void tone(int16_t *out, U stride, U frames, int cosine, int sine) {
    int64_t x = 8000 << 16, y = 0;
    for (U i = 0; i < frames; ++i) {
        out[i * stride] = (int16_t)(y >> 16);
        int64_t t = (x * cosine - y * sine) >> 30;
        y = (x * sine + y * cosine) >> 30;
        x = t;
    }
}
// Both classes make objects that work only after Initialize.
static void classes(void) {
    static const U plain[] = {0x47d4d946, 0x11cf62e8, 0x4544bc93, 0x00005453};
    static const U extended[] = {0x3901cc3f, 0x4fa484b5, 0x81aa35ba, 0x9ba0b872};
    static const U sound[] = {0x279afa83, 0x11ce4981, 0x200021a5, 0x60e50baf};
    U caps[24] = {sizeof caps};
    Object *o = 0;
    OK(CoInitialize(0));
    NEED(CoCreateInstance(plain, 0, 1, sound8, &o) == 0x80004002u && !o);
    for (U i = 0; i < 2; ++i) {
        OK(CoCreateInstance(i ? extended : plain, 0, 1, i ? sound8 : sound, &o));
        NEED(o && M(o, 4, U *)(o, caps) == 0x887800aau); // DSERR_UNINITIALIZED
        OK(M(o, 10, const U *)(o, 0));
        OK(M(o, 4, U *)(o, caps));
        NEED(M(o, 10, const U *)(o, 0) == 0x88780082u); // DSERR_ALREADYINITIALIZED
        NEED(M(o, 2)(o) == 0);
        o = 0;
    }
    CoUninitialize();
}
// One second of sound ends by itself. A busy computer may play it later.
static void ends(Object *sound) {
    U start = GetTickCount(), status = 1;
    while (status) {
        NEED(GetTickCount() - start < 5000);
        Sleep(20);
        OK(M(sound, 9, U *)(sound, &status));
    }
    NEED(GetTickCount() - start > 500);
}
static U devices;
static int __stdcall device(const U *guid, const char *text, const char *module, void *context) {
    NEED(text && text[0] && module && context == &devices);
    NEED(devices || !guid);
    ++devices;
    return 1;
}
void mainCRTStartup(void) {
    U dll = LoadLibraryA("DSOUND.DLL");
    NEED(dll);
    classes();
#ifdef STATIC_IMPORT
    U(__stdcall *create)(const U *, Object **, void *) = DirectSoundCreate8;
#else
    U(__stdcall *create)(const U *, Object **, void *) = GetProcAddress(dll, "DirectSoundCreate8");
#endif
    U(__stdcall *enumerate)(void *, void *) = GetProcAddress(dll, "DirectSoundEnumerateA");
    NEED(create && enumerate);
    OK(enumerate(device, &devices));
    NEED(devices == 2);
    Object *ds = 0, *other = 0;
    static const U nobody[] = {1, 2, 3, 4};
    NEED(create(nobody, &ds, 0) == 0x88780078 && !ds);
    OK(create(0, &ds, 0));
    OK(M(ds, 0, const U *, Object **)(ds, sound8, &other));
    NEED(other == ds && M(ds, 2)(ds) == 1);
    // DSDEVID_DefaultPlayback
    static const U standard[] = {0xdef00000, 0x47ed9c6d, 0xda4df1aa, 0x035c2b8f};
    U(__stdcall *resolve)(const U *, U *) = GetProcAddress(dll, "GetDeviceID");
    U found[4] = {0}, unknown[4] = {0};
    NEED(resolve && resolve(0, found) == 0x80070057 && resolve(standard, 0) == 0x80070057);
    NEED(resolve(nobody, unknown) == 0x88780078 && !unknown[0]);
    OK(resolve(standard, found));
    NEED(found[0] && found[0] != standard[0]);
    OK(create(found, &other, 0));
    NEED(M(other, 2)(other) == 0);
    OK(create(standard, &other, 0));
    NEED(M(other, 2)(other) == 0);
    U caps[24] = {96};
    OK(M(ds, 4, U *)(ds, caps));
    NEED((caps[1] & 0xf00) == 0xf00);
    OK(M(ds, 6, U, U)(ds, GetDesktopWindow(), 2));

    Desc d = {36, 0x11, 0, 0, 0, {0}};
    Object *primary = 0, *ears = 0;
    OK(M(ds, 3, Desc *, Object **, void *)(ds, &d, &primary, 0));
    Format f = {1, 2, 44100, 176400, 4, 16, 0};
    OK(M(primary, 14, Format *)(primary, &f));
    OK(M(primary, 0, const U *, Object **)(primary, listener, &ears));
    OK(M(primary, 12, U, U, U)(primary, 0, 0, 1));

    // One second of 44.1 kHz stereo with an exact number of periods.
    d = (Desc){36, 0x101e8, f.bytes, 0, &f, {0}};
    Object *b = 0, *b8 = 0, *events = 0;
    OK(M(ds, 3, Desc *, Object **, void *)(ds, &d, &b, 0));
    OK(M(b, 0, const U *, Object **)(b, buffer8, &b8));
    M(b8, 2)(b8);
    int16_t *p = 0; void *p2 = 0; U n = 0, n2 = 0;
    // A wrapping lock returns both parts.
    OK(M(b, 11, U, U, void *, U *, void *, U *, U)(b, f.bytes - 8, 16, &p, &n, &p2, &n2, 0));
    NEED(n == 8 && n2 == 8 && (char *)p2 == (char *)p - (f.bytes - 8));
    OK(M(b, 19, void *, U, void *, U)(b, p, n, p2, n2));
    OK(M(b, 11, U, U, void *, U *, void *, U *, U)(b, 0, 0, &p, &n, &p2, &n2, 2));
    NEED(n == f.bytes && !p2);
    // 2^30 * cos and sin of 2 pi 440 / 44100 and 2 pi 880 / 44100
    tone(p, 2, 44100, 1071632635, 67268126);
    tone(p + 1, 2, 44100, 1065313353, 134271977);
    OK(M(b, 19, void *, U, void *, U)(b, p, n, 0, 0));
    NEED(M(b, 15, I)(b, 1) == BAD && M(b, 16, I)(b, -10001) == BAD && M(b, 17, U)(b, 99) == BAD);
    OK(M(b, 0, const U *, Object **)(b, notify, &events));
    U half = CreateEventA(0, 0, 0, 0), end = CreateEventA(0, 0, 0, 0);
    U positions[] = {f.bytes / 2, half, 0xffffffff, end};
    OK(M(events, 3, U, U *)(events, 2, positions));
    U status = 9, play = 0, write = 0;
    OK(M(b, 9, U *)(b, &status));
    NEED(!status);
    U start = GetTickCount();
    OK(M(b, 12, U, U, U)(b, 0, 0, 0));
    OK(M(b, 9, U *)(b, &status));
    NEED(status == 1);
    NEED(WaitForSingleObject(half, 3000) == 0);
    U middle = GetTickCount() - start;
    NEED(middle > 300 && middle < 800);
    OK(M(b, 4, U *, U *)(b, &play, &write));
    NEED(play >= f.bytes / 2 && play < f.bytes && play % 4 == 0 && write != play);
    NEED(WaitForSingleObject(end, 3000) == 0);
    middle = GetTickCount() - start;
    NEED(middle > 800 && middle < 1400);
    OK(M(b, 9, U *)(b, &status));
    NEED(!status);

    // Loop at double rate and -6 dB. Position must wrap.
    OK(M(b, 15, I)(b, -600));
    OK(M(b, 17, U)(b, 88200));
    OK(M(b, 13, U)(b, f.bytes - 17640));
    OK(M(b, 12, U, U, U)(b, 0, 0, 1));
    OK(M(b, 9, U *)(b, &status));
    NEED(status == 5);
    Sleep(400);
    OK(M(b, 4, U *, U *)(b, &play, &write));
    NEED(play < f.bytes / 2 + 88200 && play > 0);
    OK(M(b, 18)(b));
    NEED(WaitForSingleObject(end, 0) == 0);

    // A mono 3D source to the right. Duplicates share the samples.
    Format mono = {1, 1, 48000, 96000, 2, 16, 0};
    d = (Desc){36, 0x10090, 96000, 0, &mono, {0}};
    Object *s = 0, *copy = 0, *space = 0;
    OK(M(ds, 3, Desc *, Object **, void *)(ds, &d, &s, 0));
    NEED(M(s, 16, I)(s, 0) == CONTROL && M(s, 17, U)(s, 44100) == CONTROL);
    OK(M(s, 11, U, U, void *, U *, void *, U *, U)(s, 0, 0, &p, &n, &p2, &n2, 2));
    tone(p, 1, 48000, 1064555814, 140151432); // 1000 Hz
    OK(M(s, 19, void *, U, void *, U)(s, p, n, 0, 0));
    OK(M(ds, 5, Object *, Object **)(ds, s, &copy));
    M(s, 2)(s);
    OK(M(copy, 0, const U *, Object **)(copy, source, &space));
    float at[3] = {0};
    OK(M(ears, 13, float, float, float, float, float, float, U)(ears, 0, 0, 1, 0, 1, 0, 1));
    OK(M(space, 19, float, float, float, U)(space, 2, 0, 0, 1));
    OK(M(space, 10, float *)(space, at));
    NEED(at[0] == 0); // deferred
    OK(M(ears, 17)(ears));
    NEED(M(space, 17, float, U)(space, 0, 0) == BAD);
    OK(M(copy, 12, U, U, U)(copy, 0, 0, 0));
    OK(M(space, 10, float *)(space, at));
    NEED(at[0] == 2);
    ends(copy);
    M(space, 2)(space);
    NEED(M(copy, 2)(copy) == 0);

    // One second of 5.1 sound with 660 Hz in the rear left channel. It plays
    // on the left only, 3 dB down. A plain header cannot name the speakers.
    Wide wide = {{0xfffe, 6, 48000, 576000, 12, 16, 22}, 16, 0x3f, {1, 0x00100000, 0xaa000080, 0x719b3800}}, back = {0};
    Format plain = wide.base;
    plain.tag = 1;
    plain.extra = 0;
    d = (Desc){36, 0x580a0, 576000, 0, &plain, {0}};
    NEED(M(ds, 3, Desc *, Object **, void *)(ds, &d, &s, 0) == 0x88780064);
    d.format = &wide.base;
    OK(M(ds, 3, Desc *, Object **, void *)(ds, &d, &s, 0));
    U needed = 0;
    OK(M(s, 5, void *, U, U *)(s, 0, 0, &needed));
    NEED(needed == sizeof wide && sizeof wide == 40);
    OK(M(s, 5, void *, U, U *)(s, &back, sizeof back, &needed));
    NEED(back.base.tag == 0xfffe && back.base.channels == 6 && back.mask == 0x3f && back.subtype[3] == 0x719b3800);
    OK(M(s, 11, U, U, void *, U *, void *, U *, U)(s, 0, 0, &p, &n, &p2, &n2, 2));
    NEED(n == 576000);
    tone(p + 4, 6, 48000, 1069737171, 92649280);
    OK(M(s, 19, void *, U, void *, U)(s, p, n, 0, 0));
    OK(M(s, 12, U, U, U)(s, 0, 0, 0));
    ends(s);
    NEED(M(s, 2)(s) == 0);
    M(events, 2)(events);
    NEED(M(b, 2)(b) == 0);
    M(ears, 2)(ears);
    NEED(M(primary, 2)(primary) == 0);
    NEED(M(ds, 2)(ds) == 0);
    ExitProcess(0);
}
