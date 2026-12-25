// What the samples of a film or a sound are.
#include "samples.h"
#include "../../foundation/type.h"
#include <CoreGraphics/CoreGraphics.h>
enum { WRONG = -12710, NO_VALUE = -12718 };
extern size_t CVPixelBufferGetWidth(CFTypeRef), CVPixelBufferGetHeight(CFTypeRef); extern uint32_t CVPixelBufferGetPixelFormatType(CFTypeRef); extern CFDictionaryRef CVBufferGetAttachments(CFTypeRef, uint32_t);
CF_TYPE(CMFormatDescription)
@implementation MXEMediaFormat
TYPE_ID(CMFormatDescription)
- (void)dealloc { [notes release]; [layout release]; [cookie release]; [super dealloc]; }
- (BOOL)isEqual:(id)o {
  if (![o isKindOfClass:[MXEMediaFormat class]]) return NO; MXEMediaFormat *f = o; if (kind != f->kind || codec != f->codec || width != f->width || height != f->height || memcmp(&sound, &f->sound, sizeof sound)) return NO;
  return (notes == f->notes || [notes isEqual:f->notes]) && (layout == f->layout || [layout isEqual:f->layout]) && (cookie == f->cookie || [cookie isEqual:f->cookie]);
}
- (NSUInteger)hash { return codec ^ (NSUInteger)width << 16 ^ (NSUInteger)height; }
@end
static MXEMediaFormat *format(CFTypeRef f) { return [(id)f isKindOfClass:[MXEMediaFormat class]] ? (MXEMediaFormat *)f : nil; }
OSStatus CMFormatDescriptionCreate(CFAllocatorRef a, uint32_t kind, uint32_t codec, CFDictionaryRef notes, CFTypeRef *out) { if (!out) return WRONG; MXEMediaFormat *f = [[MXEMediaFormat alloc] init]; f->kind = kind; f->codec = codec; f->notes = [(id)notes copy]; *out = (CFTypeRef)f; return 0; }
OSStatus CMVideoFormatDescriptionCreate(CFAllocatorRef a, uint32_t codec, int32_t w, int32_t h, CFDictionaryRef notes, CFTypeRef *out) { OSStatus e = CMFormatDescriptionCreate(a, 'vide', codec, notes, out); if (!e) { format(*out)->width = w; format(*out)->height = h; } return e; }
OSStatus CMAudioFormatDescriptionCreate(CFAllocatorRef a, const Sound *s, size_t layout, const void *places, size_t cookie, const void *setup, CFDictionaryRef notes, CFTypeRef *out) {
  if (!s) return WRONG; OSStatus e = CMFormatDescriptionCreate(a, 'soun', s->kind, notes, out); if (e) return e; MXEMediaFormat *f = format(*out); f->sound = *s; if (layout) f->layout = [[NSData alloc] initWithBytes:places length:layout]; if (cookie) f->cookie = [[NSData alloc] initWithBytes:setup length:cookie]; return 0;
}
uint32_t CMFormatDescriptionGetMediaType(CFTypeRef f) { MXEMediaFormat *x = format(f); return x ? x->kind : 0; } uint32_t CMFormatDescriptionGetMediaSubType(CFTypeRef f) { MXEMediaFormat *x = format(f); return x ? x->codec : 0; }
CFDictionaryRef CMFormatDescriptionGetExtensions(CFTypeRef f) { MXEMediaFormat *x = format(f); return x ? (CFDictionaryRef)x->notes : NULL; } CFTypeRef CMFormatDescriptionGetExtension(CFTypeRef f, CFStringRef k) { MXEMediaFormat *x = format(f); return x && k ? (CFTypeRef)[x->notes objectForKey:(id)k] : NULL; }
Boolean CMFormatDescriptionEqual(CFTypeRef a, CFTypeRef b) { return a == b || (a && b && [(id)a isEqual:(id)b]); }
const Sound *CMAudioFormatDescriptionGetStreamBasicDescription(CFTypeRef f) { MXEMediaFormat *x = format(f); return x && x->kind == 'soun' ? &x->sound : NULL; }
const void *CMAudioFormatDescriptionGetChannelLayout(CFTypeRef f, size_t *n) { MXEMediaFormat *x = format(f); if (n) *n = x ? x->layout.length : 0; return x ? x->layout.bytes : NULL; } const void *CMAudioFormatDescriptionGetMagicCookie(CFTypeRef f, size_t *n) { MXEMediaFormat *x = format(f); if (n) *n = x ? x->cookie.length : 0; return x ? x->cookie.bytes : NULL; }
typedef struct { int32_t width, height; } Extent;
Extent CMVideoFormatDescriptionGetDimensions(CFTypeRef f) { MXEMediaFormat *x = format(f); return x ? (Extent){x->width, x->height} : (Extent){0, 0}; }
static double note(id d, NSString *k, double other) { id v = [d objectForKey:k]; if ([v isKindOfClass:[NSArray class]] && [v count] == 2 && [v[1] doubleValue]) return [v[0] doubleValue] / [v[1] doubleValue]; return v ? [v doubleValue] : other; }
CGSize CMVideoFormatDescriptionGetPresentationDimensions(CFTypeRef f, Boolean shape, Boolean part) {
  MXEMediaFormat *x = format(f); if (!x) return CGSizeZero; CGSize s = CGSizeMake(x->width, x->height); id c = [x->notes objectForKey:@"CVCleanAperture"], p = [x->notes objectForKey:@"CVPixelAspectRatio"];
  if (part && c) s = CGSizeMake(note(c, @"Width", s.width), note(c, @"Height", s.height)); double v = note(p, @"VerticalSpacing", 1); if (shape && p && v) s.width *= note(p, @"HorizontalSpacing", 1) / v; return s;
}
CGRect CMVideoFormatDescriptionGetCleanAperture(CFTypeRef f, Boolean lower) {
  MXEMediaFormat *x = format(f); if (!x) return CGRectZero; id c = [x->notes objectForKey:@"CVCleanAperture"]; if (!c) return CGRectMake(0, 0, x->width, x->height); double w = note(c, @"Width", x->width), h = note(c, @"Height", x->height), y = note(c, @"VerticalOffset", 0);
  return CGRectMake((x->width - w) / 2 + note(c, @"HorizontalOffset", 0), (x->height - h) / 2 + (lower ? -y : y), w, h);
}
OSStatus CMVideoFormatDescriptionCreateForImageBuffer(CFAllocatorRef a, CFTypeRef image, CFTypeRef *out) { if (!image || !out) return WRONG; return CMVideoFormatDescriptionCreate(a, CVPixelBufferGetPixelFormatType(image), (int32_t)CVPixelBufferGetWidth(image), (int32_t)CVPixelBufferGetHeight(image), CVBufferGetAttachments(image, 1), out); }
Boolean CMVideoFormatDescriptionMatchesImageBuffer(CFTypeRef f, CFTypeRef image) { MXEMediaFormat *x = format(f); return x && image && x->codec == CVPixelBufferGetPixelFormatType(image) && x->width == (int32_t)CVPixelBufferGetWidth(image) && x->height == (int32_t)CVPixelBufferGetHeight(image); }

// ---- H.264 and HEVC: their parameters lie in the box "avcC" or "hvcC", as in a film.
static NSData *box(CFTypeRef f, NSString *name) { MXEMediaFormat *x = format(f); id all = [x->notes objectForKey:(id)kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms]; id d = [all isKindOfClass:[NSDictionary class]] ? [all objectForKey:name] : nil; if ([d isKindOfClass:[NSArray class]]) d = [d firstObject]; return [d isKindOfClass:[NSData class]] ? d : nil; }
static void number(NSMutableData *d, uint32_t v, int bytes) { while (bytes--) { uint8_t b = (uint8_t)(v >> 8 * bytes); [d appendBytes:&b length:1]; } }
static OSStatus described(uint32_t codec, NSString *name, NSData *setup, const uint8_t *set, size_t n, CFDictionaryRef more, CFTypeRef *out) {
  int32_t w, h; if (!MXEMediaSize(set, n, codec == 'hvc1', &w, &h)) return NO_VALUE; NSMutableDictionary *d = more ? [[(id)more mutableCopy] autorelease] : [NSMutableDictionary dictionary]; [d setObject:@{name: setup} forKey:(id)kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms];
  return CMVideoFormatDescriptionCreate(NULL, codec, w, h, (CFDictionaryRef)d, out);
}
OSStatus CMVideoFormatDescriptionCreateFromH264ParameterSets(CFAllocatorRef a, size_t count, const uint8_t *const *sets, const size_t *sizes, int header, CFTypeRef *out) {
  if (!out || !sets || !sizes || count < 2 || (header != 1 && header != 2 && header != 4)) return WRONG; *out = NULL; NSMutableData *d = [NSMutableData data], *second = [NSMutableData data]; size_t main = count; uint32_t n[2] = {0, 0}; NSMutableData *first = [NSMutableData data];
  for (size_t i = 0; i < count; i++) { if (sizes[i] < 4 && (sets[i][0] & 31) == 7) return NO_VALUE; int kind = sets[i][0] & 31; if (kind != 7 && kind != 8) continue; if (kind == 7 && main == count) main = i; NSMutableData *to = kind == 7 ? first : second; n[kind == 8]++; number(to, (uint32_t)sizes[i], 2); [to appendBytes:sets[i] length:sizes[i]]; }
  if (main == count || !n[1]) return NO_VALUE; number(d, 1, 1); [d appendBytes:sets[main] + 1 length:3]; number(d, 0xfc | (uint32_t)(header - 1), 1); number(d, 0xe0 | n[0], 1); [d appendData:first]; number(d, n[1], 1); [d appendData:second];
  return described('avc1', @"avcC", d, sets[main], sizes[main], NULL, out);
}
OSStatus CMVideoFormatDescriptionCreateFromHEVCParameterSets(CFAllocatorRef a, size_t count, const uint8_t *const *sets, const size_t *sizes, int header, CFDictionaryRef more, CFTypeRef *out) {
  if (!out || !sets || !sizes || count < 3 || (header != 1 && header != 2 && header != 4)) return WRONG; *out = NULL; NSMutableData *d = [NSMutableData data], *body = [NSMutableData data]; size_t main = count; uint32_t groups = 0;
  for (int kind = 32; kind <= 34; kind++) {
    NSMutableData *g = [NSMutableData data]; uint32_t n = 0; for (size_t i = 0; i < count; i++) if ((sets[i][0] >> 1 & 63) == kind) { if (kind == 33 && main == count) main = i; number(g, (uint32_t)sizes[i], 2); [g appendBytes:sets[i] length:sizes[i]]; n++; }
    if (n) { groups++; number(body, 0x80 | (uint32_t)kind, 1); number(body, n, 2); [body appendData:g]; }
  }
  if (main == count || sizes[main] < 15) return NO_VALUE; number(d, 1, 1); [d appendBytes:sets[main] + 3 length:12]; number(d, 0xf000, 2); number(d, 0xfc, 1); number(d, 0xfd, 1); number(d, 0xf8, 1); number(d, 0xf8, 1); number(d, 0, 2); number(d, 0x0c | (uint32_t)(header - 1), 1); number(d, groups, 1); [d appendData:body];
  return described('hvc1', @"hvcC", d, sets[main], sizes[main], more, out);
}
typedef struct { const uint8_t *data; size_t size, count; int header; } Set;
static bool given(Set s, const uint8_t **data, size_t *size, size_t *count, int *header, bool found) { if (count) *count = s.count; if (header) *header = s.header; if (found) { if (data) *data = s.data; if (size) *size = s.size; } return found; }
OSStatus CMVideoFormatDescriptionGetH264ParameterSetAtIndex(CFTypeRef f, size_t want, const uint8_t **data, size_t *size, size_t *count, int *header) {
  NSData *b = format(f) ? box(f, @"avcC") : nil; const uint8_t *p = b.bytes, *end = p + b.length; if (b.length < 7) return NO_VALUE; Set s = {.header = (p[4] & 3) + 1}; bool found = false; p += 5;
  for (int pass = 0; pass < 2 && p < end; pass++) { int n = *p++ & (pass ? 255 : 31); while (n-- && end - p >= 2) { size_t k = (size_t)p[0] << 8 | p[1]; p += 2; if (k > (size_t)(end - p)) return NO_VALUE; if (s.count++ == want) { s.data = p; s.size = k; found = true; } p += k; } }
  return given(s, data, size, count, header, found) || (!data && !size) ? 0 : WRONG;
}
OSStatus CMVideoFormatDescriptionGetHEVCParameterSetAtIndex(CFTypeRef f, size_t want, const uint8_t **data, size_t *size, size_t *count, int *header) {
  NSData *b = format(f) ? box(f, @"hvcC") : nil; const uint8_t *p = b.bytes, *end = p + b.length; if (b.length < 23) return NO_VALUE; Set s = {.header = (p[21] & 3) + 1}; bool found = false; int groups = p[22]; p += 23;
  while (groups-- && end - p >= 3) { int n = p[1] << 8 | p[2]; p += 3; while (n-- && end - p >= 2) { size_t k = (size_t)p[0] << 8 | p[1]; p += 2; if (k > (size_t)(end - p)) return NO_VALUE; if (s.count++ == want) { s.data = p; s.size = k; found = true; } p += k; } }
  return given(s, data, size, count, header, found) || (!data && !size) ? 0 : WRONG;
}
