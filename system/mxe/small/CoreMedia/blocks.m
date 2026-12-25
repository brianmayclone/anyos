// Memory of samples. It can consist of several parts.
#include "samples.h"
#include "../../foundation/type.h"
enum { NO_MEMORY = -12700, BAD_CUSTOM = -12702, BAD_OFFSET = -12703, BAD_LENGTH = -12704, BAD_POINTER = -12705, EMPTY = -12706, MAKE_NOW = 1, ALWAYS_COPY = 2 };
CF_TYPE(CMBlockBuffer)
static void drop(struct Part *p) {
  if (p->keep) CFRelease(p->keep);
  else if (p->sourced) { if (p->own && p->source.give) p->source.give(p->source.info, p->own, 0); }
  else if (p->frees) free(p->own);
}
@implementation MXEBlock
TYPE_ID(CMBlockBuffer)
- (void)dealloc { for (size_t i = 0; i < count; i++) drop(parts + i); free(parts); [super dealloc]; }
@end
static MXEBlock *block(CFTypeRef b) { return [(id)b isKindOfClass:[MXEBlock class]] ? (MXEBlock *)b : nil; }
static OSStatus add(MXEBlock *b, struct Part p) {
  struct Part *all = realloc(b->parts, (b->count + 1) * sizeof *all); if (!all) return NO_MEMORY;
  b->parts = all; all[b->count++] = p; b->length += p.length; return 0;
}
static OSStatus fill(struct Part *p, size_t length, size_t at, size_t n) {
  char *m = p->sourced && p->source.make ? p->source.make(p->source.info, length) : malloc(length ? length : 1); if (!m) return NO_MEMORY;
  if (!p->sourced || !p->source.make) { p->frees = true; p->sourced = false; } p->own = m; p->memory = m + at; p->length = n; return 0;
}
OSStatus CMBlockBufferAppendMemoryBlock(CFTypeRef to, void *memory, size_t length, CFAllocatorRef a, const Source *source, size_t at, size_t n, uint32_t flags) {
  MXEBlock *b = block(to); if (!b) return BAD_POINTER; if (at > length || n > length - at) return BAD_LENGTH; if (!n) n = length - at;
  struct Part p = {.length = n}; if (source) { p.source = *source; p.sourced = true; }
  if (memory) { p.own = memory; p.memory = (char *)memory + at; p.frees = a != kCFAllocatorNull; }
  else { p.length = length; if (flags & MAKE_NOW || !source) { OSStatus e = fill(&p, length, at, n); if (e) return e; } }
  return add(b, p);
}
OSStatus CMBlockBufferCreateEmpty(CFAllocatorRef a, uint32_t room, uint32_t flags, CFTypeRef *out) { if (!out) return BAD_POINTER; *out = (CFTypeRef)[[MXEBlock alloc] init]; return 0; }
OSStatus CMBlockBufferCreateWithMemoryBlock(CFAllocatorRef a, void *memory, size_t length, CFAllocatorRef b, const Source *source, size_t at, size_t n, uint32_t flags, CFTypeRef *out) {
  if (!out) return BAD_POINTER; *out = NULL; MXEBlock *x = [[MXEBlock alloc] init]; OSStatus e = CMBlockBufferAppendMemoryBlock(x, memory, length, b, source, at, n, flags);
  if (e) [x release]; else *out = (CFTypeRef)x; return e;
}
OSStatus CMBlockBufferAssureBlockMemory(CFTypeRef of) {
  MXEBlock *b = block(of); if (!b) return BAD_POINTER; for (size_t i = 0; i < b->count; i++) if (!b->parts[i].memory) { OSStatus e = fill(b->parts + i, b->parts[i].length, 0, b->parts[i].length); if (e) return e; } return 0;
}
size_t CMBlockBufferGetDataLength(CFTypeRef b) { MXEBlock *x = block(b); return x ? x->length : 0; }
Boolean CMBlockBufferIsEmpty(CFTypeRef b) { MXEBlock *x = block(b); return !x || !x->count; }
OSStatus CMBlockBufferGetDataPointer(CFTypeRef of, size_t at, size_t *here, size_t *all, char **out) {
  MXEBlock *b = block(of); if (!b) return BAD_POINTER; if (at >= b->length) return BAD_OFFSET; if (all) *all = b->length;
  for (size_t i = 0; i < b->count; at -= b->parts[i++].length) if (at < b->parts[i].length) { if (!b->parts[i].memory) { OSStatus e = CMBlockBufferAssureBlockMemory(of); if (e) return e; } if (here) *here = b->parts[i].length - at; if (out) *out = b->parts[i].memory + at; return 0; }
  return BAD_OFFSET;
}
Boolean CMBlockBufferIsRangeContiguous(CFTypeRef b, size_t at, size_t n) { size_t here = 0; return CMBlockBufferGetDataPointer(b, at, &here, NULL, NULL) == 0 && here >= (n ? n : CMBlockBufferGetDataLength(b) - at); }
static OSStatus each(CFTypeRef b, size_t at, size_t n, void (^with)(char *, size_t)) {
  size_t all = CMBlockBufferGetDataLength(b); if (at > all || n > all - at) return BAD_LENGTH;
  while (n) { char *p; size_t here; OSStatus e = CMBlockBufferGetDataPointer(b, at, &here, NULL, &p); if (e) return e; if (here > n) here = n; with(p, here); at += here; n -= here; } return 0;
}
OSStatus CMBlockBufferCopyDataBytes(CFTypeRef b, size_t at, size_t n, void *out) { if (!out) return BAD_POINTER; __block char *to = out; return each(b, at, n, ^(char *p, size_t k) { memcpy(to, p, k); to += k; }); }
OSStatus CMBlockBufferReplaceDataBytes(const void *from, CFTypeRef b, size_t at, size_t n) { if (!from) return BAD_POINTER; __block const char *in = from; return each(b, at, n, ^(char *p, size_t k) { memcpy(p, in, k); in += k; }); }
OSStatus CMBlockBufferFillDataBytes(char value, CFTypeRef b, size_t at, size_t n) { return each(b, at, n, ^(char *p, size_t k) { memset(p, value, k); }); }
OSStatus CMBlockBufferAccessDataBytes(CFTypeRef b, size_t at, size_t n, void *room, char **out) {
  if (!out || !room) return BAD_POINTER; if (CMBlockBufferIsRangeContiguous(b, at, n)) return CMBlockBufferGetDataPointer(b, at, NULL, NULL, out); *out = room; return CMBlockBufferCopyDataBytes(b, at, n, room);
}
OSStatus CMBlockBufferAppendBufferReference(CFTypeRef to, CFTypeRef from, size_t at, size_t n, uint32_t flags) {
  MXEBlock *b = block(to); if (!b || !block(from)) return BAD_POINTER; if (!n) n = CMBlockBufferGetDataLength(from) - at; __block OSStatus bad = 0;
  OSStatus e = each(from, at, n, ^(char *p, size_t k) { if (!bad) bad = add(b, (struct Part){.memory = p, .length = k, .keep = CFRetain(from)}); }); return e ? e : bad;
}
OSStatus CMBlockBufferCreateWithBufferReference(CFAllocatorRef a, CFTypeRef from, size_t at, size_t n, uint32_t flags, CFTypeRef *out) {
  if (!out) return BAD_POINTER; *out = NULL; MXEBlock *x = [[MXEBlock alloc] init]; OSStatus e = CMBlockBufferAppendBufferReference(x, from, at, n, flags); if (e) [x release]; else *out = (CFTypeRef)x; return e;
}
OSStatus CMBlockBufferCreateContiguous(CFAllocatorRef a, CFTypeRef from, CFAllocatorRef b, const Source *source, size_t at, size_t n, uint32_t flags, CFTypeRef *out) {
  if (!out) return BAD_POINTER; *out = NULL; if (!block(from)) return BAD_POINTER; if (!n) n = CMBlockBufferGetDataLength(from) - at;
  if (!(flags & ALWAYS_COPY) && CMBlockBufferIsRangeContiguous(from, at, n)) return CMBlockBufferCreateWithBufferReference(a, from, at, n, 0, out);
  CFTypeRef x; OSStatus e = CMBlockBufferCreateWithMemoryBlock(a, NULL, n, b, source, 0, n, MAKE_NOW, &x); if (e) return e; char *p; if (n && !(e = CMBlockBufferGetDataPointer(x, 0, NULL, NULL, &p))) e = CMBlockBufferCopyDataBytes(from, at, n, p);
  if (e) CFRelease(x); else *out = x; return e;
}
