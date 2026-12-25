// SPDX-License-Identifier: MIT
// Writes an image of the imaging component to a PNG file and reads it back.
#include <stddef.h>
#include <stdint.h>
#define API __declspec(dllimport) __stdcall
typedef uint32_t U;
typedef struct { const void *const *v; } O;
API void ExitProcess(U);
API U WICCreateImagingFactory_Proxy(U, O **);
API U WICSetEncoderFormat_Proxy(O *, void *, O *, O **);
API U CreateStreamOnHGlobal(void *, int, O **);
#define FN(o, i, ...) ((U (__stdcall *)(O *, __VA_ARGS__))(o)->v[i])
#define F0(o, i) ((U (__stdcall *)(O *))(o)->v[i])(o)
static const U png[] = {0x1b7cfaf4,0x473c713f,0x3761cdbb,0xafae5f42}, tiff[] = {0x163bcc30,0x4f0be2e9,0x67961dcd,0x71a3ae52};
static const U bgra[] = {0x6fddc324,0x4bfe4e03,0x773d85b1,0x0fc98d76}, pbgra[] = {0x6fddc324,0x4bfe4e03,0x773d85b1,0x10c98d76};
typedef struct { U type; uint16_t vt, clip; U hint; const uint16_t *name; U clsid[4]; } Prop;
typedef struct { uint16_t vt, r[3]; union { int16_t truth; uint8_t byte; void *pad[2]; uint64_t wide; } u; } Var;

static U run(void) {
    static const U pixels[6] = {0x80402010,0xff123456,0x00000000,0xffffffff,0x40101010,0xff0000ff};
    static const U straight[6] = {0x80804020,0xff123456,0x00000000,0xffffffff,0x40404040,0xff0000ff};
    O *f, *e, *b, *s, *fr, *opt, *d, *in, *no, *info;
    U got[6], w, h, n, id[4];
    double x, y;
    if (WICCreateImagingFactory_Proxy(0x236, &f)) return 1;
    if (FN(f,8,const void *,const void *,O **)(f, tiff, 0, &no) != 0x88982f50 || no) return 2;
    if (FN(f,8,const void *,const void *,O **)(f, png, 0, &e) || !e) return 3;
    if (FN(e,4,U *)(e, id) || id[0] != png[0] || FN(e,5,O **)(e, &info) || FN(info,3,U *)(info, &n) || n != 2 || F0(info,2)) return 4;
    if (FN(f,20,U,U,const void *,U,U,const void *,O **)(f, 3, 2, pbgra, 12, 24, pixels, &b)) return 5;
    if (FN(e,10,O **,O **)(e, &fr, &opt) != 0x88982f0c || fr || opt || F0(e,11) != 0x88982f0c) return 6;
    if (CreateStreamOnHGlobal(0, 1, &s) || FN(e,3,O *,U)(e, s, 2) || FN(e,3,O *,U)(e, s, 2) != 0x88982f04) return 7;
    if (F0(e,11) != 0x88982f62 || FN(e,10,O **,O **)(e, &fr, &opt) || !fr || !opt) return 8;
    static const uint16_t name[] = u"InterlaceOption", filter[] = u"FilterOption", other[] = u"ImageQuality";
    Prop p = {.type = 1, .vt = 11, .name = name};
    Var v = {.vt = 11};
    if (FN(opt,4,U,const Prop *,const Var *)(opt, 1, &p, &v)) return 9;
    v.u.truth = -1;
    if (FN(opt,4,U,const Prop *,const Var *)(opt, 1, &p, &v) != 0x88982f81) return 10;
    p.name = filter, v.vt = 17, v.u.wide = 3;
    if (FN(opt,4,U,const Prop *,const Var *)(opt, 1, &p, &v)) return 11;
    p.name = other;
    if (!FN(opt,4,U,const Prop *,const Var *)(opt, 1, &p, &v) || FN(opt,5,U *)(opt, &n) || n != 2) return 12;
    if (FN(fr,4,U,U)(fr, 3, 2) != 0x88982f0c || FN(fr,3,O *)(fr, opt) || F0(opt,2) || FN(fr,4,U,U)(fr, 3, 2)) return 13;
    if (FN(fr,5,double,double)(fr, 144, 72)) return 14;
    if (WICSetEncoderFormat_Proxy(b, 0, fr, &no) || !no || no == b || FN(no,4,U *)(no, id) || id[3] != bgra[3]) return 26;
    F0(no,2);
    int top[] = {0,0,3,1}, bottom[] = {0,1,3,1}, narrow[] = {0,0,2,1};
    if (FN(fr,11,O *,const int *)(fr, b, narrow) != 0x80070057 || FN(fr,11,O *,const int *)(fr, b, top)) return 15;
    if (F0(fr,12) != 0x88982f04 || F0(e,11) != 0x88982f04) return 16;
    if (FN(fr,11,O *,const int *)(fr, b, bottom) || F0(fr,12) || F0(fr,12) != 0x88982f04) return 17;
    if (FN(e,10,O **,O **)(e, &no, 0) != 0x88982f81 || no) return 18;
    if (F0(fr,2) != 1 || F0(e,11) || F0(e,11) != 0x88982f04 || F0(e,2) || F0(b,2)) return 19;
    // Signature, header, then the resolution in dots per meter.
    unsigned char head[54];
    uint64_t at;
    if (FN(s,5,int64_t,U,uint64_t *)(s, 0, 0, &at) || FN(s,3,void *,U,U *)(s, head, 54, &n) || n != 54) return 20;
    if (head[1] != 'P' || head[19] != 3 || head[23] != 2 || head[37] != 'p' || head[38] != 'H' ||
        head[43] * 256 + head[44] != 5669 || head[47] * 256 + head[48] != 2835 || head[49] != 1) return 21;
    if (FN(s,5,int64_t,U,uint64_t *)(s, 0, 0, &at) || FN(f,4,O *,const void *,U,O **)(f, s, 0, 0, &d)) return 22;
    if (FN(d,13,U,O **)(d, 0, &in) || FN(in,3,U *,U *)(in, &w, &h) || w != 3 || h != 2) return 23;
    if (FN(in,5,double *,double *)(in, &x, &y) || FN(in,7,const void *,U,U,void *)(in, 0, 12, 24, got)) return 24;
    for (n = 0; n < 6; ++n)
        if (got[n] != straight[n]) return 30 + n;
    // An empty area is the whole image, and the size then comes from it.
    int empty[4] = {0};
    O *s2, *e2;
    if (CreateStreamOnHGlobal(0, 1, &s2) || FN(f,8,const void *,const void *,O **)(f, png, 0, &e2) ||
        FN(e2,3,O *,U)(e2, s2, 2) || FN(e2,10,O **,O **)(e2, &fr, 0) || FN(fr,3,O *)(fr, 0) ||
        FN(fr,11,O *,const int *)(fr, in, empty) || F0(fr,12) || F0(e2,11) || F0(fr,2) != 1 || F0(e2,2) || F0(s2,2))
        return 27;
    if (F0(in,2) != 1 || F0(d,2) || F0(s,2) || F0(f,2)) return 25;
    return 0;
}
void mainCRTStartup(void) { ExitProcess(run()); }
int _fltused;
