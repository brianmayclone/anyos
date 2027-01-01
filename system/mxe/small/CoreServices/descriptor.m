// Pieces of data with a type, as Apple events consist of.
#import <Foundation/Foundation.h>

#import "../../foundation/apple_event.h"

enum { NO_MEMORY = -108, WRONG = -50 };

OSErr AECreateDesc(uint32_t type, const void *data, long length, Descriptor *out) {
  if (!out || length < 0 || (length && !data)) return WRONG;
  AEBlock *b = aeCopy(data, length);
  if (!b) return NO_MEMORY;
  *out = (Descriptor){type, &b->bytes};
  return 0;
}
OSErr AEDisposeDesc(Descriptor *d) {
  if (!d) return WRONG;
  free(d->data);
  *d = (Descriptor){'null', NULL};
  return 0;
}
long AEGetDescDataSize(const Descriptor *d) { return d && d->data ? aeBlock(d)->length : 0; }
OSErr AEGetDescData(const Descriptor *d, void *to, long room) {
  if (!d || room < 0 || (room && !to)) return WRONG;
  long length = AEGetDescDataSize(d);
  if (length && room) memcpy(to, *d->data, length < room ? length : room);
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

static const AECollection *collection(const Descriptor *d) {
  AEBlock *b = aeBlock(d);
  if (!b || b->length < sizeof(AECollection)) return NULL;
  const AECollection *c = b->bytes;
  return c->count <= (b->length - sizeof *c) / sizeof(AEItem) ? c : NULL;
}

static OSErr copyItem(const Descriptor *from, const AEItem *item, uint32_t type, Descriptor *out) {
  AEBlock *b = aeBlock(from);
  if (item->offset > b->length || item->length > b->length - item->offset) return WRONG;
  if (type != '****' && type != item->type) return -1700; // errAECoercionFail
  return AECreateDesc(item->type, (const char *)b->bytes + item->offset, item->length, out);
}

OSErr AEGetParamDesc(const Descriptor *e, uint32_t key, uint32_t kind, Descriptor *out) {
  if (!out || out == e) return WRONG;
  *out = (Descriptor){'null', NULL};
  const AECollection *c = collection(e);
  if (!c || (e->type != 'aevt' && e->type != 'reco')) return NOT_FOUND;
  const AEItem *items = (const AEItem *)(c + 1);
  for (size_t i = 0; i < c->count; ++i)
    if (items[i].key == key) return copyItem(e, &items[i], kind, out);
  return NOT_FOUND;
}

OSErr AECountItems(const Descriptor *list, long *count) {
  if (!count) return WRONG;
  *count = 0;
  const AECollection *c = collection(list);
  if (!c || (list->type != 'list' && list->type != 'reco')) return WRONG;
  *count = c->count;
  return 0;
}

OSErr AEGetNthDesc(const Descriptor *list, long index, uint32_t kind, uint32_t *key, Descriptor *out) {
  if (!out || out == list) return WRONG;
  *out = (Descriptor){'null', NULL};
  long count;
  if (AECountItems(list, &count)) return WRONG;
  if (index < 1 || index > count) return -1719; // errAEIllegalIndex
  const AEItem *items = (const AEItem *)(collection(list) + 1);
  const AEItem *item = &items[index - 1];
  if (key) *key = item->key;
  return copyItem(list, item, kind, out);
}
