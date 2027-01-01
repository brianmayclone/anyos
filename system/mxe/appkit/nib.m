// Interface files. The compact format has four tables: objects, names of
// keys, values and names of classes. An object is a class and a run of values.
// Files for older systems are keyed archives, which become the same tables.
#import "nib.h"

typedef struct { uint32_t type, first, count; } Object;
typedef struct { uint32_t key; uint8_t kind; union { int64_t n; double d; struct { const uint8_t *at; uint32_t size; } bytes; } v; } Value;
enum { VALUE_INT8, VALUE_INT16, VALUE_INT32, VALUE_INT64, VALUE_NO, VALUE_YES, VALUE_FLOAT, VALUE_DOUBLE, VALUE_BYTES, VALUE_NIL, VALUE_OBJECT };

// Stands for objects of classes that are not there. It accepts every value.
@interface MXEUnknown : NSObject
@end
@implementation MXEUnknown
- (void)setValue:(id)v forUndefinedKey:(NSString *)k { } - (id)valueForUndefinedKey:(NSString *)k { return nil; }
@end

@interface MXENib : NSCoder { @public NSData *_data; NSBundle *_bundle; NSString *_table; id _owner; NSDictionary *_outside; Object *_objects; Value *_values; uint32_t _objectCount, _valueCount, _here; NSMutableDictionary *_keys; NSMutableArray *_classes, *_windows, *_made; id *_ready; uint8_t *_state; NSMutableArray *_kept; }
@end
@interface NSObject (MXENib)
- (void)_connect;
@end
static bool number_at(const uint8_t *b, size_t n, size_t *p, uint32_t *out) { uint32_t v = 0; for (int s = 0; s < 32; s += 7) { if (*p >= n) return false; uint8_t c = b[(*p)++]; v |= (uint32_t)(c & 127) << s; if (c & 128) { *out = v; return true; } } return false; }
static uint32_t word(const uint8_t *b, size_t at) { uint32_t v; memcpy(&v, b + at, 4); return v; }
static BOOL debugging(void) { static int d = -1; if (d < 0) d = getenv("MXE_DEBUG") != NULL; return d; }

@implementation MXENib
- (id)initWithData:(NSData *)d { if ((self = [super init])) { _data = [d retain]; _keys = [[NSMutableDictionary alloc] init]; _classes = [[NSMutableArray alloc] init]; _windows = [[NSMutableArray alloc] init]; _made = [[NSMutableArray alloc] init]; if (![self _read]) { [self release]; return nil; } } return self; }
- (void)dealloc { [_outside release]; if (_ready) for (uint32_t i = 0; i < _objectCount; i++) [_ready[i] release]; free(_ready); free(_state); free(_objects); free(_values); [_data release]; [_keys release]; [_classes release]; [_windows release]; [_made release]; [_table release]; [_bundle release]; [_kept release]; [super dealloc]; }
// Every number of the file is checked, files come from anywhere.
- (BOOL)_read {
  const uint8_t *b = [_data bytes]; size_t n = [_data length], p; if (n > 8 && !memcmp(b, "bplist00", 8)) return [self _readArchive]; if (n < 50 || memcmp(b, "NIBArchive", 10)) return NO; uint32_t h[8]; for (int i = 0; i < 8; i++) h[i] = word(b, 18 + (size_t)i * 4); for (int i = 0; i < 8; i += 2) if (h[i] > n || h[i + 1] > n) return NO;
  _objects = calloc(h[0] + 1u, sizeof *_objects); _values = calloc(h[4] + 1u, sizeof *_values); _ready = calloc(h[0] + 1u, sizeof *_ready); _state = calloc(h[0] + 1u, 1); if (!_objects || !_values || !_ready || !_state) return NO; uint32_t v;
  p = h[3]; for (uint32_t i = 0; i < h[2]; i++) { if (!number_at(b, n, &p, &v) || v > n - p) return NO; NSString *s = [[NSString alloc] initWithBytes:b + p length:v encoding:NSUTF8StringEncoding]; if (!s) return NO; [_keys setObject:[NSNumber numberWithUnsignedInt:i] forKey:s]; [s release]; p += v; }
  p = h[7]; for (uint32_t i = 0; i < h[6]; i++) { uint32_t more; if (!number_at(b, n, &p, &v) || !number_at(b, n, &p, &more) || more > n || (size_t)more * 4 > n - p || v > n - p - (size_t)more * 4) return NO; p += (size_t)more * 4; NSString *s = [[NSString alloc] initWithBytes:b + p length:v && !b[p + v - 1] ? v - 1 : v encoding:NSUTF8StringEncoding]; if (!s) return NO; [_classes addObject:s]; [s release]; p += v; }
  static const uint8_t sizes[] = {1, 2, 4, 8, 0, 0, 4, 8, 0, 0, 4}; p = h[5]; for (uint32_t i = 0; i < h[4]; i++) { Value *w = _values + i; if (!number_at(b, n, &p, &w->key) || p >= n || (w->kind = b[p++]) > VALUE_OBJECT || sizes[w->kind] > n - p) return NO; const uint8_t *q = b + p; switch (w->kind) { case VALUE_INT8: w->v.n = (int8_t)*q; break; case VALUE_INT16: { int16_t x; memcpy(&x, q, 2); w->v.n = x; break; } case VALUE_INT32: { int32_t x; memcpy(&x, q, 4); w->v.n = x; break; } case VALUE_INT64: memcpy(&w->v.n, q, 8); break; case VALUE_YES: w->v.n = 1; break; case VALUE_FLOAT: { float x; memcpy(&x, q, 4); w->v.d = x; break; } case VALUE_DOUBLE: memcpy(&w->v.d, q, 8); break; case VALUE_OBJECT: w->v.n = word(q, 0); if (w->v.n >= h[0]) return NO; break; case VALUE_BYTES: if (!number_at(b, n, &p, &v) || v > n - p) return NO; w->v.bytes.at = b + p; w->v.bytes.size = v; p += v; break; } p += sizes[w->kind]; }
  p = h[1]; for (uint32_t i = 0; i < h[0]; i++) { Object *o = _objects + i; if (!number_at(b, n, &p, &o->type) || !number_at(b, n, &p, &o->first) || !number_at(b, n, &p, &o->count) || o->type >= h[6] || o->first > h[4] || o->count > h[4] - o->first) return NO; } _objectCount = h[0]; _valueCount = h[4]; return _objectCount > 0;
}
extern CFTypeID _CFKeyedArchiverUIDGetTypeID(void); extern uint32_t _CFKeyedArchiverUIDGetValue(const struct __CFKeyedArchiverUID *u);
static BOOL is(id v, Class c) { return [v isKindOfClass:c]; }
- (uint32_t)_index:(NSMutableDictionary *)d of:(NSString *)k { NSNumber *n = [d objectForKey:k]; if (!n) { n = [NSNumber numberWithUnsignedInt:(uint32_t)[d count]]; [d setObject:n forKey:k]; } return [n unsignedIntValue]; }
- (uint32_t)_type:(NSString *)n in:(NSMutableDictionary *)d { NSUInteger c = [d count]; uint32_t i = [self _index:d of:n]; if ([d count] > c) [_classes addObject:n]; return i; }
// The number of objects is checked here, so every reference is safe later.
- (BOOL)_add:(id)v key:(NSString *)k room:(uint32_t *)room {
  if (_valueCount == *room) { uint32_t more = *room ? *room * 2 : 256; Value *w = more > *room ? realloc(_values, (size_t)more * sizeof *w) : NULL; if (!w) return NO; _values = w; *room = more; }
  Value *w = _values + _valueCount++; memset(w, 0, sizeof *w); w->key = [self _index:_keys of:k]; w->kind = VALUE_NIL; if (!v) return YES;
  if (CFGetTypeID((CFTypeRef)v) == _CFKeyedArchiverUIDGetTypeID()) { uint32_t i = _CFKeyedArchiverUIDGetValue((const void *)v); if (i >= _objectCount) return NO; if (i) { w->kind = VALUE_OBJECT; w->v.n = i; } return YES; }
  if (is(v, [NSString class])) { v = [v dataUsingEncoding:NSUTF8StringEncoding]; if (!v) return NO; [_kept addObject:v]; }
  if (is(v, [NSData class])) { if ([v length] > UINT32_MAX) return NO; w->kind = VALUE_BYTES; w->v.bytes.at = [v bytes]; w->v.bytes.size = (uint32_t)[v length]; return YES; }
  if (is(v, [NSNumber class])) { if (CFGetTypeID((CFTypeRef)v) == CFBooleanGetTypeID()) { w->kind = [v boolValue] ? VALUE_YES : VALUE_NO; w->v.n = [v boolValue]; } else if (CFNumberIsFloatType((CFNumberRef)v)) { w->kind = VALUE_DOUBLE; w->v.d = [v doubleValue]; } else { w->kind = VALUE_INT64; w->v.n = [v longLongValue]; } }
  return YES;
}
- (BOOL)_readArchive {
  NSDictionary *tree = [NSPropertyListSerialization propertyListWithData:_data options:0 format:NULL error:NULL]; if (!is(tree, [NSDictionary class])) return NO; NSArray *objects = [tree objectForKey:@"$objects"]; NSDictionary *top = [tree objectForKey:@"$top"]; if (!is(objects, [NSArray class]) || !is(top, [NSDictionary class]) || ![objects count] || [objects count] > UINT32_MAX / 2) return NO;
  _kept = [[NSMutableArray alloc] initWithObjects:tree, nil]; uint32_t n = (uint32_t)[objects count], room = 0; _objects = calloc(n, sizeof *_objects); _ready = calloc(n, sizeof *_ready); _state = calloc(n, 1); if (!_objects || !_ready || !_state) return NO; _objectCount = n; NSMutableDictionary *types = [NSMutableDictionary dictionary]; NSString *member = @"UINibEncoderEmptyKey";
  for (uint32_t i = 0; i < n; i++) { @autoreleasepool {
    // The first object of an archive is nothing. It holds the names of the roots here.
    id x = i ? [objects objectAtIndex:i] : top; Object *o = _objects + i; o->first = _valueCount; NSString *type = @"MXENothing"; BOOL good = YES;
    if (!i) { for (NSString *k in x) good = good && [self _add:[x objectForKey:k] key:k room:&room]; _state[0] = 2; }
    else if (is(x, [NSString class])) { type = @"NSString"; good = [self _add:x key:@"NS.bytes" room:&room]; } else if (is(x, [NSNumber class])) { type = @"NSNumber"; good = [self _add:x key:@"NS.number" room:&room]; } else if (is(x, [NSData class])) { type = @"NSData"; good = [self _add:x key:@"NS.bytes" room:&room]; }
    else if (is(x, [NSDictionary class]) && [x objectForKey:@"$class"]) {
      id u = [x objectForKey:@"$class"]; uint32_t c = CFGetTypeID((CFTypeRef)u) == _CFKeyedArchiverUIDGetTypeID() ? _CFKeyedArchiverUIDGetValue((const void *)u) : n; NSDictionary *info = c < n ? [objects objectAtIndex:c] : nil; type = is(info, [NSDictionary class]) ? [info objectForKey:@"$classname"] : nil; if (!is(type, [NSString class])) return NO;
      NSArray *values = [x objectForKey:@"NS.objects"], *names = [x objectForKey:@"NS.keys"];
      if (is(values, [NSArray class])) { BOOL pairs = is(names, [NSArray class]); if (pairs && [names count] != [values count]) return NO; for (NSUInteger m = 0; good && m < [values count]; m++) good = (!pairs || [self _add:[names objectAtIndex:m] key:member room:&room]) && [self _add:[values objectAtIndex:m] key:member room:&room]; }
      else for (NSString *k in x) if (good && ![k isEqual:@"$class"]) good = [self _add:[x objectForKey:k] key:[k isEqual:@"NS.string"] || [k isEqual:@"NS.data"] ? @"NS.bytes" : k room:&room]; }
    if (!good) return NO; o->type = [self _type:type in:types]; o->count = _valueCount - o->first; } }
  return YES;
}
- (Value *)_value:(NSString *)k of:(uint32_t)o { NSNumber *i = [_keys objectForKey:k]; if (!i) return NULL; uint32_t key = [i unsignedIntValue]; Value *v = _values + _objects[o].first; for (uint32_t c = _objects[o].count; c--; v++) if (v->key == key) return v; return NULL; }
- (NSString *)_text:(NSString *)k of:(uint32_t)o { Value *v = [self _value:k of:o]; id s = v && v->kind == VALUE_OBJECT ? [self _object:(uint32_t)v->v.n] : nil; return [s isKindOfClass:[NSString class]] ? s : nil; }

static Class known(NSString *a, NSString *b) {
  Class c = a ? NSClassFromString(a) : Nil;
  if ([b hasPrefix:@"IBNS"]) b = [b substringFromIndex:2];
  return c ? c : b ? NSClassFromString(b) : Nil;
}
- (id)_object:(uint32_t)i {
  if (_state[i]) return _ready[i]; NSString *type = [_classes objectAtIndex:_objects[i].type]; _state[i] = 1; uint32_t before = _here; id made = nil; _here = i;
#define IS(name) [type isEqual:@name]
  if (IS("NSString") || IS("NSMutableString") || IS("NSLocalizableString")) { Value *v = [self _value:@"NS.bytes" of:i]; made = v && v->kind == VALUE_BYTES ? [[NSString alloc] initWithBytes:v->v.bytes.at length:v->v.bytes.size encoding:NSUTF8StringEncoding] : [[NSString alloc] init]; if (IS("NSLocalizableString")) { NSString *k = [self _text:@"NSKey" of:i]; if (k && _table) { NSString *t = [_bundle localizedStringForKey:k value:made table:_table]; if (t) { [t retain]; [made release]; made = t; } } } else if (IS("NSMutableString")) { id m = [made mutableCopy]; [made release]; made = m; } }
  else if (IS("NSNumber")) { Value *v = _values + _objects[i].first; made = !_objects[i].count ? [[NSNumber alloc] initWithInt:0] : v->kind == VALUE_YES || v->kind == VALUE_NO ? [[NSNumber alloc] initWithBool:v->v.n != 0] : v->kind == VALUE_FLOAT || v->kind == VALUE_DOUBLE ? [[NSNumber alloc] initWithDouble:v->v.d] : [[NSNumber alloc] initWithLongLong:v->kind == VALUE_BYTES ? 0 : v->v.n]; }
  else if (IS("NSData") || IS("NSMutableData")) { Value *v = [self _value:@"NS.bytes" of:i]; made = v && v->kind == VALUE_BYTES ? [[NSData alloc] initWithBytes:v->v.bytes.at length:v->v.bytes.size] : [[NSData alloc] init]; }
  else if (IS("NSArray") || IS("NSMutableArray") || IS("NSSet") || IS("NSMutableSet") || IS("NSOrderedSet") || IS("NSDictionary") || IS("NSMutableDictionary")) {
    // The collection is there before its members, which can lead back to it.
    BOOL pairs = [type hasSuffix:@"Dictionary"]; made = pairs ? (id)[[NSMutableDictionary alloc] init] : [type hasSuffix:@"Array"] || IS("NSOrderedSet") ? (id)[[NSMutableArray alloc] init] : (id)[[NSMutableSet alloc] init]; _ready[i] = made; NSNumber *member = [_keys objectForKey:@"UINibEncoderEmptyKey"]; id key = nil; BOOL odd = NO;
    for (uint32_t c = 0; member && c < _objects[i].count; c++) { Value *v = _values + _objects[i].first + c; if (v->key != [member unsignedIntValue]) continue; id o = v->kind == VALUE_OBJECT ? [self _object:(uint32_t)v->v.n] : nil; if (!pairs) { if (o) [made addObject:o]; } else if ((odd = !odd)) key = o; else if (key && o) [made setObject:o forKey:key]; } }
  else if (IS("NSCustomObject")) { NSString *n = [self _text:@"NSClassName" of:i]; Class c = known(n, nil); if ([n isEqual:@"FirstResponder"]) made = nil; else if ([c isSubclassOfClass:[NSApplication class]]) made = [[NSApplication sharedApplication] retain]; else { if (!c && debugging()) NSLog(@"interface file: no class %@", n); made = [[c ? c : [MXEUnknown class] alloc] init]; [_made addObject:made]; } }
  else if (IS("NSCustomView")) { Class c = known([self _text:@"NSClassName" of:i], @"NSView"); NSSize s = [self decodeSizeForKey:@"NSFrameSize"]; NSRect r = [self containsValueForKey:@"NSFrame"] ? [self decodeRectForKey:@"NSFrame"] : NSMakeRect(0, 0, s.width, s.height); made = [[c alloc] initWithFrame:r]; _ready[i] = made; [made _nib:self]; [_made addObject:made]; }
  else if (IS("NSCustomResource") && [[self _text:@"NSClassName" of:i] isEqual:@"NSImage"]) { NSString *n = [self _text:@"NSResourceName" of:i]; made = [[[self _text:@"NSCatalogName" of:i] isEqual:@"system"] ? [NSImage imageWithSystemSymbolName:n accessibilityDescription:nil] : [NSImage imageNamed:n] retain]; }
  else if (IS("NSNibExternalObjectPlaceholder")) { NSString *n = [self _text:@"NSExternalObjectPlaceholderIdentifier" of:i]; made = n ? [[_outside objectForKey:n] retain] : nil; }
  else if (IS("NSCustomResource") || IS("NSButtonImageSource") || IS("IBClassReference")) made = nil;
  else {
    NSString *n = type; Class c = IS("NSClassSwapper") ? known([self _text:@"NSClassName" of:i], [self _text:@"NSOriginalClassName" of:i]) : known(type, nil); if (!c) { if (debugging()) NSLog(@"interface file: no class %@", n); c = [self _value:@"NSvFlags" of:i] ? [NSView class] : [MXEUnknown class]; }
    id raw = [c alloc]; _ready[i] = raw; made = [raw respondsToSelector:@selector(initWithCoder:)] ? [raw initWithCoder:self] : [raw init]; if (made) [_made addObject:made]; }
  _here = before; _ready[i] = made; _state[i] = 2; return made;
}
- (BOOL)allowsKeyedCoding { return YES; } - (BOOL)requiresSecureCoding { return NO; }
- (BOOL)containsValueForKey:(NSString *)k { return [self _value:k of:_here] != NULL; }
- (id)decodeObjectForKey:(NSString *)k { Value *v = [self _value:k of:_here]; if (!v) return nil; switch (v->kind) { case VALUE_OBJECT: return [[[self _object:(uint32_t)v->v.n] retain] autorelease]; case VALUE_NIL: return nil; case VALUE_BYTES: return [NSData dataWithBytes:v->v.bytes.at length:v->v.bytes.size]; case VALUE_FLOAT: case VALUE_DOUBLE: return [NSNumber numberWithDouble:v->v.d]; default: return [NSNumber numberWithLongLong:v->v.n]; } }
- (id)decodeObjectOfClass:(Class)c forKey:(NSString *)k { id o = [self decodeObjectForKey:k]; return !o || [o isKindOfClass:c] ? o : nil; } - (id)decodeObjectOfClasses:(NSSet *)c forKey:(NSString *)k { return [self decodeObjectForKey:k]; } - (id)decodePropertyListForKey:(NSString *)k { return [self decodeObjectForKey:k]; }
- (id)_plainForKey:(NSString *)k { return [self decodeObjectForKey:k]; }
static int64_t whole(Value *v) { return !v || v->kind == VALUE_BYTES || v->kind == VALUE_NIL || v->kind == VALUE_OBJECT ? 0 : v->kind == VALUE_FLOAT || v->kind == VALUE_DOUBLE ? (v->v.d > -9e18 && v->v.d < 9e18 ? (int64_t)v->v.d : 0) : v->v.n; }
- (int64_t)decodeInt64ForKey:(NSString *)k { return whole([self _value:k of:_here]); } - (NSInteger)decodeIntegerForKey:(NSString *)k { return [self decodeInt64ForKey:k]; } - (int)decodeIntForKey:(NSString *)k { return (int)[self decodeInt64ForKey:k]; } - (int32_t)decodeInt32ForKey:(NSString *)k { return (int32_t)[self decodeInt64ForKey:k]; } - (BOOL)decodeBoolForKey:(NSString *)k { return [self decodeInt64ForKey:k] != 0; }
- (double)decodeDoubleForKey:(NSString *)k { Value *v = [self _value:k of:_here]; return v && (v->kind == VALUE_FLOAT || v->kind == VALUE_DOUBLE) ? v->v.d : (double)whole(v); } - (float)decodeFloatForKey:(NSString *)k { return (float)[self decodeDoubleForKey:k]; }
- (const uint8_t *)decodeBytesForKey:(NSString *)k returnedLength:(NSUInteger *)n { Value *v = [self _value:k of:_here]; BOOL y = v && v->kind == VALUE_BYTES; if (n) *n = y ? v->v.bytes.size : 0; return y ? v->v.bytes.at : NULL; }
- (NSRect)decodeRectForKey:(NSString *)k { NSString *s = [self _text:k of:_here]; return s ? NSRectFromString(s) : NSZeroRect; } - (NSSize)decodeSizeForKey:(NSString *)k { NSString *s = [self _text:k of:_here]; return s ? NSSizeFromString(s) : NSZeroSize; } - (NSPoint)decodePointForKey:(NSString *)k { NSString *s = [self _text:k of:_here]; return s ? NSPointFromString(s) : NSZeroPoint; }

- (BOOL)_build:(NSArray **)top {
  Value *v = [self _value:@"IB.objectdata" of:0]; if (!v || v->kind != VALUE_OBJECT) return NO; uint32_t root = _here = (uint32_t)v->v.n; Value *o = [self _value:@"NSRoot" of:root]; if (o && o->kind == VALUE_OBJECT) { uint32_t i = (uint32_t)o->v.n; _state[i] = 2; _ready[i] = [_owner retain]; }
  NSSet *shown = [self decodeObjectForKey:@"NSVisibleWindows"]; NSArray *links = [self decodeObjectForKey:@"NSConnections"], *all = [self decodeObjectForKey:@"NSObjectsKeys"];
  // Actions and outlets first, as the objects expect them when they awake.
  for (id l in links) if ([l respondsToSelector:@selector(_connect)]) @try { [l _connect]; } @catch (NSException *x) { if (debugging()) NSLog(@"interface file: %@", x); }
  NSMutableArray *waking = [NSMutableArray arrayWithArray:_made]; if (_owner && ![waking containsObject:_owner]) [waking addObject:_owner]; for (id x in waking) if ([x respondsToSelector:@selector(awakeFromNib)]) [x awakeFromNib];
  NSMenu *menu = nil; for (id x in all) if ([x isKindOfClass:[NSMenu class]] && [x _isMain]) menu = x; if (menu && ![NSApp mainMenu]) [NSApp setMainMenu:menu]; for (id w in shown) if ([w isKindOfClass:[NSWindow class]]) [w orderFront:nil];
  // The table of parents names the objects that belong to the owner.
  NSMutableArray *t = [NSMutableArray array]; Value *a = [self _value:@"NSObjectsKeys" of:root], *b = [self _value:@"NSObjectsValues" of:root]; NSNumber *member = [_keys objectForKey:@"UINibEncoderEmptyKey"]; if (a && b && o && member && a->kind == VALUE_OBJECT && b->kind == VALUE_OBJECT) { Object *x = _objects + a->v.n, *y = _objects + b->v.n; for (uint32_t i = 0; i < MIN(x->count, y->count); i++) { Value *k = _values + x->first + i, *p = _values + y->first + i; if (k->key != [member unsignedIntValue] || k->kind != VALUE_OBJECT || p->kind != VALUE_OBJECT || p->v.n != o->v.n) continue; id m = [self _object:(uint32_t)k->v.n]; if (m && m != _owner && m != NSApp) [t addObject:m]; } }
  if (top) *top = t; else [t retain]; return YES;
}
@end

// ---- Connections

@interface NSNibConnector : NSObject { @public id _source, _destination; NSString *_label; }
@end
@implementation NSNibConnector
- (id)initWithCoder:(NSCoder *)c { if ((self = [super init])) { _source = [[c decodeObjectForKey:@"NSSource"] retain]; _destination = [[c decodeObjectForKey:@"NSDestination"] retain]; _label = [[c decodeObjectForKey:@"NSLabel"] copy]; } return self; }
- (void)dealloc { [_source release]; [_destination release]; [_label release]; [super dealloc]; }
@end
@interface NSNibOutletConnector : NSNibConnector
@end
@implementation NSNibOutletConnector
// The object may answer to the setter without having the method, as proxies do.
- (void)_connect {
  if (!_source || ![_label length]) return; SEL s = NSSelectorFromString([NSString stringWithFormat:@"set%@%@:", [[_label substringToIndex:1] uppercaseString], [_label substringFromIndex:1]]);
  if ([_source respondsToSelector:s]) [_source performSelector:s withObject:_destination]; else [_source setValue:_destination forKey:_label];
}
@end
@interface NSNibControlConnector : NSNibConnector
@end
@implementation NSNibControlConnector
- (void)_connect { if (![_source respondsToSelector:@selector(setAction:)]) return; [_source setTarget:_destination]; [_source setAction:NSSelectorFromString(_label)]; }
@end
// The text that appears when the pointer rests on a view.
@interface NSIBHelpConnector : NSNibConnector { NSString *_marker, *_text; }
@end
@implementation NSIBHelpConnector
- (id)initWithCoder:(NSCoder *)c {
  if ((self = [super initWithCoder:c])) {
    _marker = [[c decodeObjectForKey:@"NSMarker"] copy];
    _text = [[c decodeObjectForKey:@"NSFile"] copy];
  }
  return self;
}
- (void)dealloc { [_marker release]; [_text release]; [super dealloc]; }
- (void)_connect {
  if ([_marker isEqual:@"NSToolTipHelpKey"] && [_destination respondsToSelector:@selector(setToolTip:)]) [_destination setToolTip:_text];
}
@end
@interface NSIBUserDefinedRuntimeAttributesConnector : NSObject { id _object; NSArray *_paths, *_values; }
@end
@implementation NSIBUserDefinedRuntimeAttributesConnector
- (id)initWithCoder:(NSCoder *)c { if ((self = [super init])) { _object = [[c decodeObjectForKey:@"NSObject"] retain]; _paths = [[c decodeObjectForKey:@"NSKeyPaths"] retain]; _values = [[c decodeObjectForKey:@"NSValues"] retain]; } return self; }
- (void)dealloc { [_object release]; [_paths release]; [_values release]; [super dealloc]; }
- (void)_connect { for (NSUInteger i = 0; i < MIN([_paths count], [_values count]); i++) [_object setValue:[_values objectAtIndex:i] forKeyPath:[_paths objectAtIndex:i]]; }
@end
// In a file a window is a description, and the window takes its place.
@interface NSWindowTemplate : NSObject
@end
@implementation NSWindowTemplate
- (id)initWithCoder:(NSCoder *)c {
  [self release]; NSString *n = [c decodeObjectForKey:@"NSWindowClass"]; Class k = known(n, @"NSWindow"); if (![k isSubclassOfClass:[NSWindow class]]) k = [NSWindow class]; NSRect r = [c decodeRectForKey:@"NSWindowRect"]; uint32_t f = (uint32_t)[c decodeIntForKey:@"NSWTFlags"]; NSWindow *w = [[k alloc] initWithContentRect:r styleMask:(NSWindowStyleMask)[c decodeIntegerForKey:@"NSWindowStyleMask"] backing:NSBackingStoreBuffered defer:YES];
  NSString *t = [c decodeObjectForKey:@"NSWindowTitle"]; if (t) [w setTitle:t]; [w setReleasedWhenClosed:!(f & 0x40000000)]; [w setHidesOnDeactivate:(f & 0x80000000) != 0]; if ([c containsValueForKey:@"NSWindowContentMinSize"]) [w setContentMinSize:[c decodeSizeForKey:@"NSWindowContentMinSize"]]; NSView *v = [c decodeObjectForKey:@"NSWindowView"]; if (v) [w setContentView:v]; [w setContentSize:r.size];
  // The screen of the developer had another size.
  NSRect s = [[NSScreen mainScreen] visibleFrame]; if (!NSContainsRect(s, [w frame])) [w center]; return (id)w;
}
@end

// ---- Loading

@implementation NSObject (NSNibAwaking)
- (void)awakeFromNib { }
@end
int nibs_loading;
@implementation NSNib { NSData *_data; NSBundle *_bundle; NSString *_name; }
- (id)initWithNibData:(NSData *)d bundle:(NSBundle *)b { if ((self = [super init])) { _data = [d retain]; _bundle = [b ? b : [NSBundle mainBundle] retain]; } return self; }
- (id)initWithNibNamed:(NSString *)n bundle:(NSBundle *)b {
  if (!b) b = [NSBundle mainBundle]; if ([[n pathExtension] isEqual:@"nib"]) n = [n stringByDeletingPathExtension]; NSString *p = [n hasPrefix:@"/"] ? [n stringByAppendingPathExtension:@"nib"] : [b pathForResource:n ofType:@"nib"]; NSData *d = p ? [NSData dataWithContentsOfFile:p] : nil; if (p && !d) for (NSString *s in [NSArray arrayWithObjects:@"keyedobjects.nib", @"keyedobjects-101300.nib", nil]) if (!d) d = [NSData dataWithContentsOfFile:[p stringByAppendingPathComponent:s]];
  if (!d) { [self release]; return nil; } if ((self = [self initWithNibData:d bundle:b])) _name = [[n lastPathComponent] copy]; return self;
}
- (id)initWithCoder:(NSCoder *)c { return [self initWithNibData:[c decodeObjectForKey:@"NSNibFileData"] bundle:nil]; } - (void)encodeWithCoder:(NSCoder *)c { [c encodeObject:_data forKey:@"NSNibFileData"]; }
- (void)dealloc { [_data release]; [_bundle release]; [_name release]; [super dealloc]; }
- (BOOL)instantiateWithOwner:(id)o topLevelObjects:(NSArray **)t { return [self _instantiateWithOwner:o objects:t outside:nil]; }
- (BOOL)_instantiateWithOwner:(id)o objects:(NSArray **)t outside:(NSDictionary *)outside { nibs_loading++; @try { return [self _instantiate:o objects:t outside:outside]; } @finally { if (!--nibs_loading) menu_changed(); } }
- (BOOL)_instantiate:(id)o objects:(NSArray **)t outside:(NSDictionary *)outside { @autoreleasepool { MXENib *n = [[[MXENib alloc] initWithData:_data] autorelease]; if (!n) { NSLog(@"The interface file %@ has a format that MXE cannot read.", _name); return NO; } n->_owner = o; n->_outside = [outside retain]; n->_bundle = [_bundle retain]; n->_table = [_name copy]; NSArray *top = nil; BOOL r = [n _build:t ? &top : NULL]; [top retain]; if (t) *t = top; } if (t) [*t autorelease]; return YES; }
- (BOOL)instantiateNibWithOwner:(id)o topLevelObjects:(NSArray **)t { return [self instantiateWithOwner:o topLevelObjects:t]; }
@end
@implementation NSBundle (NSNibLoading)
- (BOOL)loadNibNamed:(NSString *)n owner:(id)o topLevelObjects:(NSArray **)t { NSNib *x = [[[NSNib alloc] initWithNibNamed:n bundle:self] autorelease]; return [x instantiateWithOwner:o topLevelObjects:t]; }
+ (BOOL)loadNibNamed:(NSString *)n owner:(id)o { NSBundle *b = [NSBundle bundleForClass:[o class]]; NSNib *x = [[[NSNib alloc] initWithNibNamed:n bundle:b] autorelease]; if (!x) x = [[[NSNib alloc] initWithNibNamed:n bundle:nil] autorelease]; return [x instantiateWithOwner:o topLevelObjects:NULL]; }
@end

static char controller_key;
@implementation NSWindow (NSWindowController)
// The window does not keep its controller.
- (NSWindowController *)windowController { return objc_getAssociatedObject(self, &controller_key); }
- (void)setWindowController:(NSWindowController *)c { objc_setAssociatedObject(self, &controller_key, c, OBJC_ASSOCIATION_ASSIGN); }
@end
@implementation NSWindowController { NSWindow *_window; NSViewController *_content; NSString *_nib; __weak id _owner; id _document; BOOL _loaded; }
- (id)initWithWindow:(NSWindow *)w { if ((self = [super init])) { _loaded = w != nil; _owner = self; if (w) [self setWindow:w]; } return self; } - (id)init { return [self initWithWindow:nil]; }
- (id)initWithCoder:(NSCoder *)c {
  if (!(self = [super initWithCoder:c])) return nil;
  _owner = self;
  NSWindow *w = [c decodeObjectForKey:@"IBWindowTemplate"];
  if (!w) return self;
  [self setWindow:w];
  _content = [[c decodeObjectForKey:@"IBWindowTemplateContentViewController"] retain];
  return self;
}
// The view of the content is loaded only now, as its controller has all outlets.
// Many programs build the rest of the window once it is loaded, and expect the content by then.
- (void)_settle {
  if (_window) [self windowWillLoad];
  if (_content && ![_window contentViewController]) [_window setContentViewController:_content];
  [_content release]; _content = nil;
  if (_window) [self windowDidLoad];
}
- (id)initWithWindowNibName:(NSString *)n owner:(id)o { if ((self = [self initWithWindow:nil])) { _nib = [n copy]; _owner = o; } return self; } - (id)initWithWindowNibName:(NSString *)n { return [self initWithWindowNibName:n owner:self]; }
- (void)dealloc { if ([_window nextResponder] == self) [_window setNextResponder:nil]; if ([_window windowController] == self) [_window setWindowController:nil]; [_window release]; [_nib release]; [_content release]; [super dealloc]; }
- (NSString *)windowNibName { return _nib; } - (id)document { return _document; } - (void)setDocument:(id)d { _document = d; if (_window) [self synchronizeWindowTitleWithDocumentName]; } - (BOOL)isWindowLoaded { return _loaded; }
- (void)windowWillLoad { } - (void)windowDidLoad { } - (void)loadWindow {
  _loaded = YES;
  // A retained controller can outlive the document that owns its nib.
  id owner = _owner;
  if (!owner) return;
  NSNib *n = [[[NSNib alloc] initWithNibNamed:_nib bundle:[NSBundle bundleForClass:[owner class]]] autorelease];
  if (!n) n = [[[NSNib alloc] initWithNibNamed:_nib bundle:nil] autorelease];
  [n instantiateWithOwner:owner topLevelObjects:NULL];
}
- (NSWindow *)window { if (!_loaded && [self windowNibName]) { [self windowWillLoad]; [self loadWindow]; if (_document) [self synchronizeWindowTitleWithDocumentName]; [self windowDidLoad]; } return _window; } - (void)setWindow:(NSWindow *)w { [w retain]; if (_window != w && [_window windowController] == self) [_window setWindowController:nil]; [_window release]; _window = w; if (w) _loaded = YES; [w setWindowController:self]; [w setNextResponder:self]; [w setReleasedWhenClosed:NO]; }
- (void)showWindow:(id)s { [[self window] makeKeyAndOrderFront:s]; } - (void)close { [_window close]; }
@end
