// Universal MIDI packets: lists of events in 32-bit words, for MIDI 1 and 2.
#include <CoreFoundation/CoreFoundation.h>
typedef uint32_t Object;
enum { BAD_PORT = -10831, UNKNOWN_ENDPOINT = -10842, WORDS = 64 };
OSStatus MIDIInputPortCreate(Object c, CFStringRef n, void *read, void *x, Object *out);

#pragma pack(push, 4)
typedef struct { uint64_t time; uint32_t count, words[WORDS]; } Packet;
typedef struct { int32_t protocol; uint32_t count; Packet first[1]; } List;
#pragma pack(pop)

Packet *MIDIEventListInit(List *l, int32_t protocol) { l->protocol = protocol; l->count = 0; l->first[0].count = 0; return l->first; }
Packet *MIDIEventListAdd(List *l, unsigned long room, Packet *last, uint64_t time, unsigned long n, const uint32_t *words) {
  const bool join = l->count && last->time == time && last->count + n <= WORDS;
  Packet *p = l->count && !join ? (Packet *)(last->words + last->count) : last;
  uint32_t *to = join ? p->words + p->count : p->words;
  if (n > WORDS || (uint8_t *)(to + n) > (uint8_t *)l + room) return NULL;
  memcpy(to, words, n * sizeof *words);
  if (join) { p->count += (uint32_t)n; return p; }
  p->time = time; p->count = (uint32_t)n; l->count++; return p;
}
OSStatus MIDIInputPortCreateWithProtocol(Object c, CFStringRef n, int32_t protocol, Object *out, void *read) { return MIDIInputPortCreate(c, n, NULL, NULL, out); }
OSStatus MIDIDestinationCreateWithProtocol(Object c, CFStringRef n, int32_t protocol, Object *out, void *read) { return MIDIInputPortCreate(c, n, NULL, NULL, out); }
OSStatus MIDISourceCreateWithProtocol(Object c, CFStringRef n, int32_t protocol, Object *out) { return MIDIInputPortCreate(c, n, NULL, NULL, out); }
OSStatus MIDISendEventList(Object p, Object to, const List *l) { return UNKNOWN_ENDPOINT; }
OSStatus MIDIReceivedEventList(Object from, const List *l) { return 0; }
