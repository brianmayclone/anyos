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
