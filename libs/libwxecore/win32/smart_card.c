// SPDX-License-Identifier: MIT
// WinSCard for PE32 and PE32+: anyOS has no smart card service. Programs learn
// this the way Windows tells them without one, and offer other sign-ins.
#include "dispatcher.h"
typedef uintptr_t Context;
enum { NO_SERVICE = (int)0x8010001d, NO_READERS = (int)0x8010002e, BAD_PARAMETER = (int)0x80100004, BAD_HANDLE = 6 };
#ifdef _M_IX86
#define SHOWN(name) __pragma(comment(linker, "/export:" #name "=_" #name ",DATA"))
#else
#define SHOWN(name) __pragma(comment(linker, "/export:" #name ",DATA"))
#endif
typedef struct { u32 protocol, length; } Header; // SCARD_IO_REQUEST
// Not const: the PE32 loader accepts exported data only in a writable section.
SHOWN(g_rgSCardT0Pci) Header g_rgSCardT0Pci = {1, sizeof(Header)};
SHOWN(g_rgSCardT1Pci) Header g_rgSCardT1Pci = {2, sizeof(Header)};
SHOWN(g_rgSCardRawPci) Header g_rgSCardRawPci = {0x10000, sizeof(Header)};

int WIN(SCardEstablishContext, 16) SCardEstablishContext(u32 scope, const void *a, const void *b, Context *out) {
    (void)a; (void)b;
    if (!out || scope > 2) return BAD_PARAMETER;
    *out = 0;
    return NO_SERVICE;
}
// Nobody has a context or a card, so every use of one names none.
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunused-parameter"
#define WITHOUT(name, bytes, ...) int WIN(name, bytes) name(__VA_ARGS__) { return BAD_HANDLE; }
WITHOUT(SCardReleaseContext, 4, Context a)
WITHOUT(SCardIsValidContext, 4, Context a)
WITHOUT(SCardCancel, 4, Context a)
WITHOUT(SCardGetStatusChangeA, 16, Context a, u32 b, void *c, u32 d)
WITHOUT(SCardGetStatusChangeW, 16, Context a, u32 b, void *c, u32 d)
WITHOUT(SCardConnectA, 24, Context a, const char *b, u32 c, u32 d, Context *e, u32 *f)
WITHOUT(SCardConnectW, 24, Context a, const u16 *b, u32 c, u32 d, Context *e, u32 *f)
WITHOUT(SCardReconnect, 20, Context a, u32 b, u32 c, u32 d, u32 *e)
WITHOUT(SCardDisconnect, 8, Context a, u32 b)
WITHOUT(SCardBeginTransaction, 4, Context a)
WITHOUT(SCardEndTransaction, 8, Context a, u32 b)
WITHOUT(SCardStatusA, 28, Context a, char *b, u32 *c, u32 *d, u32 *e, void *f, u32 *g)
WITHOUT(SCardStatusW, 28, Context a, u16 *b, u32 *c, u32 *d, u32 *e, void *f, u32 *g)
WITHOUT(SCardTransmit, 28, Context a, const Header *b, const void *c, u32 d, Header *e, void *f, u32 *g)
WITHOUT(SCardControl, 28, Context a, u32 b, const void *c, u32 d, void *e, u32 f, u32 *g)
WITHOUT(SCardGetAttrib, 16, Context a, u32 b, void *c, u32 *d)
WITHOUT(SCardSetAttrib, 16, Context a, u32 b, const void *c, u32 d)
#pragma clang diagnostic pop

// Lists may be asked for without a context.
static int no_readers(Context context, u32 *count) {
    if (context) return BAD_HANDLE;
    if (!count) return BAD_PARAMETER;
    *count = 0;
    return NO_READERS;
}
int WIN(SCardListReadersA, 16) SCardListReadersA(Context context, const char *groups, char *out, u32 *count) {
    (void)groups; (void)out;
    return no_readers(context, count);
}
int WIN(SCardListReadersW, 16) SCardListReadersW(Context context, const u16 *groups, u16 *out, u32 *count) {
    (void)groups; (void)out;
    return no_readers(context, count);
}
int WIN(SCardFreeMemory, 8) SCardFreeMemory(Context context, const void *memory) {
    (void)context;
    return memory ? BAD_PARAMETER : 0; // no call here gives any
}
uintptr_t WIN(SCardAccessStartedEvent, 0) SCardAccessStartedEvent(void) { return 0; }
void WIN(SCardReleaseStartedEvent, 0) SCardReleaseStartedEvent(void) {}
