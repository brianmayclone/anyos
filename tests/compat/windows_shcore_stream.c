// SPDX-License-Identifier: MIT
// Win64 SHCore stream projection and reverse projection over a real OLE stream.
__declspec(dllimport) unsigned GetLastError(void);
#include "windows_stream.h"
#define IMPORT __declspec(dllimport)
typedef uint32_t HR;
typedef uint64_t U64;
typedef struct Random Random;
struct Random {
    const struct {
        HR (*query)(Random *, const void *, void **);
        HR (*add)(Random *);
        HR (*release)(Random *);
        HR (*ids)(Random *, HR *, void **);
        HR (*name)(Random *, void **);
        HR (*trust)(Random *, HR *);
        HR (*size)(Random *, U64 *);
        HR (*resize)(Random *, U64);
        HR (*input)(Random *, U64, void **);
        HR (*output)(Random *, U64, void **);
        HR (*position)(Random *, U64 *);
        HR (*seek)(Random *, U64);
        HR (*clone)(Random *, Random **);
        HR (*readable)(Random *, unsigned char *);
        HR (*writable)(Random *, unsigned char *);
    } *v;
};
IMPORT __declspec(noreturn) void ExitProcess(unsigned);
IMPORT HR CreateRandomAccessStreamOverStream(MemoryStream *, HR, const void *, Random **);
IMPORT HR CreateStreamOverRandomAccessStream(Random *, const void *, MemoryStream **);

static int probe(void) {
    const HR stream[] = {12, 0, 0xc0, 0x46000000};
    const HR random[] = {0x905a0fe1, 0x11dfbc53, 0x1e00498c, 0xda86c64f};
    const HR inspectable[] = {0xaf86e2e0, 0x4c6ab12d, 0xaad75a9c, 0x901e1065};
    MemoryStream *s = NULL, *back = NULL;
    Random *r = NULL, *copy = NULL;
    if (CreateStreamOnHGlobal(NULL, 1, &s) || s->v->write(s, "XYZ", 3, NULL))
        return 1;
    if (!CreateRandomAccessStreamOverStream(s, 0, stream, &r) || r ||
        !CreateRandomAccessStreamOverStream(s, 2, random, &r) || r ||
        CreateRandomAccessStreamOverStream(s, 0, random, &r) || !r)
        return 2;
    s->v->release(s);
    void *other = NULL;
    if (r->v->query(r, inspectable, &other) || other != r)
        return 3;
    r->v->release(r);
    unsigned char access;
    U64 n;
    if (r->v->readable(r, &access) || !access || r->v->writable(r, &access) || !access ||
        r->v->size(r, &n) || n != 3 || r->v->resize(r, 7) || r->v->seek(r, 1) ||
        r->v->clone(r, &copy) || !copy || copy->v->seek(copy, 2) ||
        r->v->position(r, &n) || n != 1 || copy->v->size(copy, &n) || n != 7)
        return 4;
    r->v->release(r);
    if (CreateStreamOverRandomAccessStream(copy, stream, &back) || !back)
        return 5;
    copy->v->release(copy);
    char c = 0;
    HR done = 0;
    if (back->v->read(back, &c, 1, &done) || done != 1 || c != 'Z' || back->v->release(back))
        return 6;
    return 0;
}
void mainCRTStartup(void) {
    int result = test_memory_stream();
    ExitProcess(result ? result : probe());
}
