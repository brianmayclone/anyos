// Musical instruments. anyOS has no driver for them yet: a program can open
// ports, but there is no source and no destination.
#include <CoreFoundation/CoreFoundation.h>
#include <mach/mach_time.h>
typedef uint32_t Object;
enum { BAD_PORT = -10831, UNKNOWN = -10835, UNKNOWN_ENDPOINT = -10842, NOT_ENOUGH_SPACE = -10839, HEAD = 10 };
#define NAMED(k, v) const CFStringRef k = CFSTR(v);
NAMED(kMIDIPropertyName, "name") NAMED(kMIDIPropertyManufacturer, "manufacturer") NAMED(kMIDIPropertyModel, "model") NAMED(kMIDIPropertyUniqueID, "uniqueID") NAMED(kMIDIPropertyDisplayName, "displayName")
NAMED(kMIDIPropertyOffline, "offline") NAMED(kMIDIPropertyDriverOwner, "driver") NAMED(kMIDIPropertyDriverVersion, "driverVersion") NAMED(kMIDIPropertyConnectionUniqueID, "connectionUniqueID")
static OSStatus new_object(Object *out) { static Object last; if (!out) return -50; *out = __atomic_add_fetch(&last, 1, __ATOMIC_RELAXED); return 0; }

OSStatus MIDIClientCreate(CFStringRef n, void *notify, void *x, Object *out) { return new_object(out); }
OSStatus MIDIClientCreateWithBlock(CFStringRef n, Object *out, void *notify) { return new_object(out); }
OSStatus MIDIClientDispose(Object c) { return 0; }
OSStatus MIDIInputPortCreate(Object c, CFStringRef n, void *read, void *x, Object *out) { return new_object(out); }
OSStatus MIDIInputPortCreateWithBlock(Object c, CFStringRef n, Object *out, void *read) { return new_object(out); }
OSStatus MIDIOutputPortCreate(Object c, CFStringRef n, Object *out) { return new_object(out); }
OSStatus MIDIDestinationCreate(Object c, CFStringRef n, void *read, void *x, Object *out) { return new_object(out); }
OSStatus MIDISourceCreate(Object c, CFStringRef n, Object *out) { return new_object(out); }
OSStatus MIDIPortDispose(Object p) { return 0; }
OSStatus MIDIEndpointDispose(Object e) { return 0; }
OSStatus MIDIPortConnectSource(Object p, Object s, void *x) { return UNKNOWN_ENDPOINT; }
OSStatus MIDIPortDisconnectSource(Object p, Object s) { return UNKNOWN_ENDPOINT; }

unsigned long MIDIGetNumberOfSources(void) { return 0; }
unsigned long MIDIGetNumberOfDestinations(void) { return 0; }
unsigned long MIDIGetNumberOfDevices(void) { return 0; }
unsigned long MIDIGetNumberOfExternalDevices(void) { return 0; }
Object MIDIGetSource(unsigned long i) { return 0; }
Object MIDIGetDestination(unsigned long i) { return 0; }
Object MIDIGetDevice(unsigned long i) { return 0; }
// Nothing has a number that lasts, so none is found.
OSStatus MIDIObjectFindByUniqueID(SInt32 number, Object *out, int *type) { if (out) *out = 0; return UNKNOWN_ENDPOINT; }
OSStatus MIDIObjectGetStringProperty(Object o, CFStringRef k, CFStringRef *out) { if (out) *out = NULL; return UNKNOWN; }
OSStatus MIDIObjectGetIntegerProperty(Object o, CFStringRef k, SInt32 *out) { return UNKNOWN; }
OSStatus MIDISend(Object p, Object to, const void *list) { return UNKNOWN_ENDPOINT; }
OSStatus MIDIReceived(Object from, const void *list) { return 0; }

// A list of packets: how many, then for each the time, the length and the
// bytes. On ARM64 each packet starts at a multiple of four.
#pragma pack(push, 4)
typedef struct { uint64_t time; uint16_t length; uint8_t bytes[256]; } Packet;
typedef struct { uint32_t count; Packet first[1]; } List;
#pragma pack(pop)
static Packet *after(Packet *p) {
  uintptr_t at = (uintptr_t)p + HEAD + p->length;
#if defined(__arm64__)
  at = (at + 3) & ~(uintptr_t)3;
#endif
  return (Packet *)at;
}
Packet *MIDIPacketListInit(List *l) { l->count = 0; l->first[0].length = 0; return l->first; }
Packet *MIDIPacketListAdd(List *l, unsigned long room, Packet *last, uint64_t time, unsigned long n, const uint8_t *bytes) {
  Packet *p = l->count ? after(last) : last;
  bool join = l->count && last->time == time && n && last->length && bytes[0] != 0xf0 && last->bytes[0] != 0xf0;
  uint8_t *to = join ? last->bytes + last->length : p->bytes;
  if (n > 65535 || (join && last->length + n > 65535) || to + n > (uint8_t *)l + room) return NULL;
  memcpy(to, bytes, n);
  if (join) { last->length += (uint16_t)n; return last; }
  p->time = time; p->length = (uint16_t)n; l->count++; return p;
}
