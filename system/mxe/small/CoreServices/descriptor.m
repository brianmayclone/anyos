// Pieces of data with a type, as Apple events consist of.
#import <Foundation/Foundation.h>

#pragma pack(push, 2)
typedef struct { uint32_t type; void **data; } Descriptor;
#pragma pack(pop)
// The handle points to this. The first member is what a handle leads to.
typedef struct { void *bytes; size_t length; char room[]; } Block;

enum { NO_MEMORY = -108, WRONG = -50 };

OSErr AECreateDesc(uint32_t type, const void *data, long length, Descriptor *out) {
  if (!out || length < 0 || (length && !data)) return WRONG;
  Block *b = malloc(sizeof *b + length);
  if (!b) return NO_MEMORY;
  b->bytes = b->room;
  b->length = length;
  memcpy(b->room, data ?: "", length);
  *out = (Descriptor){type, &b->bytes};
  return 0;
}
OSErr AEDisposeDesc(Descriptor *d) {
  if (!d) return WRONG;
  free(d->data);
  *d = (Descriptor){'null', NULL};
  return 0;
}
long AEGetDescDataSize(const Descriptor *d) { return d && d->data ? ((Block *)d->data)->length : 0; }
OSErr AEGetDescData(const Descriptor *d, void *to, long room) {
  long length = AEGetDescDataSize(d);
  if (length) memcpy(to, *d->data, length < room ? length : room);
  return 0;
}

// Events between programs do not come here, and none can be sent. The handlers
// for them may be there; what the desktop opens reaches a program through AppKit.
enum { NOT_HANDLED = -1708, NOT_FOUND = -1701 };
OSErr AEInstallEventHandler(uint32_t kind, uint32_t id, void *f, void *x, Boolean system) { return f ? 0 : WRONG; }
OSErr AERemoveEventHandler(uint32_t kind, uint32_t id, void *f, Boolean system) { return 0; }
OSStatus AEProcessEvent(void *e) { return NOT_HANDLED; }
OSErr AECreateAppleEvent(uint32_t kind, uint32_t id, const Descriptor *to, int16_t back, int32_t number, Descriptor *out) { if (out) *out = (Descriptor){'null', NULL}; return NOT_HANDLED; }
OSErr AEPutParamDesc(Descriptor *e, uint32_t key, const Descriptor *d) { return NOT_HANDLED; }
OSErr AEGetParamDesc(const Descriptor *e, uint32_t key, uint32_t kind, Descriptor *out) { if (out) *out = (Descriptor){'null', NULL}; return NOT_FOUND; }
