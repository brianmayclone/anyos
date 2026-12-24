// Pasteboards: the clipboard, what is dragged, and those that programs name.
#import "view.h"
#import "pasteboard.h"
NAMED(NSPasteboardTypeString, "public.utf8-plain-text") NAMED(NSStringPboardType, "NSStringPboardType") NAMED(NSPasteboardTypeURL, "public.url") NAMED(NSPasteboardTypeFileURL, "public.file-url") NAMED(NSPasteboardURLReadingFileURLsOnlyKey, "NSPasteboardURLReadingFileURLsOnlyKey") NAMED(NSPasteboardURLReadingContentsConformToTypesKey, "NSPasteboardURLReadingContentsConformToTypesKey")
// The names that types had before they were type identifiers.
NAMED(NSFilenamesPboardType, "NSFilenamesPboardType") NAMED(NSTIFFPboardType, "NeXT TIFF v4.0 pasteboard type") NAMED(NSRTFPboardType, "NeXT Rich Text Format v1.0 pasteboard type") NAMED(NSRTFDPboardType, "NeXT RTFD pasteboard type") NAMED(NSHTMLPboardType, "Apple HTML pasteboard type") NAMED(NSPDFPboardType, "Apple PDF pasteboard type") NAMED(NSPostScriptPboardType, "NeXT Encapsulated PostScript v1.2 pasteboard type") NAMED(NSColorPboardType, "NSColor pasteboard type") NAMED(NSFontPboardType, "NeXT font pasteboard type") NAMED(NSRulerPboardType, "NeXT ruler pasteboard type") NAMED(NSTabularTextPboardType, "NeXT tabular text pasteboard type") NAMED(NSMultipleTextSelectionPboardType, "NSMultipleTextSelectionPboardType") NAMED(NSVCardPboardType, "NeXT VCard pasteboard type") NAMED(NSInkTextPboardType, "NeXT Ink Text pasteboard type") NAMED(NSURLPboardType, "Apple URL pasteboard type") NAMED(NSFilesPromisePboardType, "Apple files promise pasteboard type")
NSString *pasteboard_type(NSString *t) {
  static NSDictionary *now; if (!now) now = [[NSDictionary alloc] initWithObjectsAndKeys:NSPasteboardTypeString, NSStringPboardType, @"public.tiff", NSTIFFPboardType, @"public.rtf", NSRTFPboardType, @"com.apple.flat-rtfd", NSRTFDPboardType, @"public.html", NSHTMLPboardType, @"com.adobe.pdf", NSPDFPboardType, @"com.apple.cocoa.pasteboard.color", NSColorPboardType, NSPasteboardTypeURL, NSURLPboardType, nil];
  NSString *n = [now objectForKey:t]; return n ? n : t;
}
#define type pasteboard_type
static NSData *utf8(NSString *s) { return [s dataUsingEncoding:NSUTF8StringEncoding]; }
static NSString *text(NSData *d) { return d ? [[[NSString alloc] initWithData:d encoding:NSUTF8StringEncoding] autorelease] : nil; }
static NSData *plist(id o) { return [o isKindOfClass:[NSData class]] ? o : [o isKindOfClass:[NSString class]] ? utf8(o) : o ? [NSPropertyListSerialization dataWithPropertyList:o format:NSPropertyListBinaryFormat_v1_0 options:0 error:NULL] : nil; }
static id unplist(NSData *d) { if (!d) return nil; id o = [NSPropertyListSerialization propertyListWithData:d options:0 format:NULL error:NULL]; return o ? o : text(d); }

// ---- One thing on a pasteboard, in several forms
@implementation NSPasteboardItem
- (id)init { if ((self = [super init])) { _data = [[NSMutableDictionary alloc] init]; _promised = [[NSMutableDictionary alloc] init]; _order = [[NSMutableArray alloc] init]; } return self; }
- (void)dealloc { [_data release]; [_promised release]; [_order release]; [super dealloc]; }
- (NSArray *)types { return [[_order copy] autorelease]; }
- (void)_promise:(void (^)(NSString *))b for:(NSString *)t { t = type(t); [_data removeObjectForKey:t]; b = [b copy]; [_promised setObject:b forKey:t]; [b release]; if (![_order containsObject:t]) [_order addObject:t]; }
- (BOOL)_isPromised:(NSString *)t { return [_promised objectForKey:type(t)] != nil; } - (void)_breakPromises { [_order removeObjectsInArray:[_promised allKeys]]; [_promised removeAllObjects]; }
- (BOOL)setDataProvider:(id)p forTypes:(NSArray *)a { for (NSString *t in a) [self _promise:^(NSString *w) { [p pasteboard:_board item:self provideDataForType:w]; } for:t]; return YES; }
- (BOOL)setData:(NSData *)d forType:(NSString *)t { if (!d || !t) return NO; t = type(t); [_promised removeObjectForKey:t]; [_data setObject:[[d copy] autorelease] forKey:t]; if (![_order containsObject:t]) [_order addObject:t]; [_board _has:self type:t]; return YES; }
- (NSData *)dataForType:(NSString *)t { if (!t) return nil; t = type(t); void (^b)(NSString *) = [[[_promised objectForKey:t] retain] autorelease]; if (b) { [_promised removeObjectForKey:t]; b(t); } return [_data objectForKey:t]; }
- (BOOL)setString:(NSString *)s forType:(NSString *)t { return [self setData:utf8(s) forType:t]; } - (NSString *)stringForType:(NSString *)t { return text([self dataForType:t]); }
- (BOOL)setPropertyList:(id)o forType:(NSString *)t { return [self setData:plist(o) forType:t]; } - (id)propertyListForType:(NSString *)t { return unplist([self dataForType:t]); }
- (NSString *)availableTypeFromArray:(NSArray *)a { for (NSString *t in a) if ([_order containsObject:type(t)]) return t; return nil; }
- (NSArray *)writableTypesForPasteboard:(NSPasteboard *)p { return [self types]; } - (id)pasteboardPropertyListForType:(NSString *)t { return [self dataForType:t]; }
@end

@implementation NSPasteboard { NSMutableArray *_items; NSString *_name; BOOL _general, _quiet; NSInteger _changes; }
+ (NSPasteboard *)generalPasteboard { static NSPasteboard *p; if (!p) { p = [[NSPasteboard alloc] init]; p->_general = YES; p->_name = [NSPasteboardNameGeneral copy]; } return p; }
+ (NSPasteboard *)pasteboardWithName:(NSString *)n { if ([n isEqual:NSPasteboardNameGeneral]) return [self generalPasteboard]; static NSMutableDictionary *all; if (!all) all = [[NSMutableDictionary alloc] init]; NSPasteboard *p = [all objectForKey:n]; if (!p) { p = [[[NSPasteboard alloc] init] autorelease]; p->_name = [n copy]; [all setObject:p forKey:n]; } return p; }
+ (NSPasteboard *)pasteboardWithUniqueName { return [self pasteboardWithName:[[NSUUID UUID] UUIDString]]; } - (void)releaseGlobally { }
- (id)init { if ((self = [super init])) _items = [[NSMutableArray alloc] init]; return self; } - (void)dealloc { [self _empty]; [_items release]; [_name release]; [super dealloc]; } - (NSString *)name { return _name; }
- (void)_empty { for (NSPasteboardItem *i in _items) i->_board = nil; [_items removeAllObjects]; }
// Text that another program has copied replaces everything.
- (void)_refresh { NSString *s = _general ? clipboard_arrived() : nil; if (!s) return; [self _empty]; _quiet = YES; [[self _item:0] setString:s forType:NSPasteboardTypeString]; _quiet = NO; }
- (void)_has:(NSPasteboardItem *)i type:(NSString *)t { if (_general && !_quiet && [t isEqual:NSPasteboardTypeString] && [_items firstObject] == i) { NSData *d = [i dataForType:t]; display_send(MESSAGE_CLIPBOARD, 0, [d bytes], [d length]); } }
- (void)_add:(NSPasteboardItem *)i { i->_board = self; [_items addObject:i]; for (NSString *t in [i types]) if (_general && [t isEqual:NSPasteboardTypeString]) { if ([i->_promised objectForKey:t]) [i dataForType:t]; else [self _has:i type:t]; } }
- (NSPasteboardItem *)_item:(NSUInteger)n { while ([_items count] <= n && n < 100000) [self _add:[[[NSPasteboardItem alloc] init] autorelease]]; return [_items objectAtIndex:n]; }
- (NSArray *)pasteboardItems { [self _refresh]; return [[_items copy] autorelease]; }
- (NSInteger)changeCount { return _changes + (_general ? clipboard_changes : 0); }
- (NSArray *)_files { NSMutableArray *a = [NSMutableArray array]; for (NSPasteboardItem *i in _items) { NSString *s = [i stringForType:NSPasteboardTypeFileURL]; NSString *p = s ? [[NSURL URLWithString:s] path] : nil; if (p) [a addObject:p]; } return a; }
- (NSArray *)types { [self _refresh]; NSMutableArray *a = [NSMutableArray array]; for (NSPasteboardItem *i in _items) for (NSString *t in i->_order) if (![a containsObject:t]) [a addObject:t]; if ([a containsObject:NSPasteboardTypeFileURL]) [a addObject:NSFilenamesPboardType]; return a; }
- (NSInteger)clearContents { [self _refresh]; [self _empty]; _changes++; return [self changeCount]; }
// The owner gives the data when somebody asks. The desktop cannot ask, so text is fetched soon.
- (NSInteger)declareTypes:(NSArray *)a owner:(id)o { [self clearContents]; return [self addTypes:a owner:o]; }
- (NSInteger)addTypes:(NSArray *)a owner:(id)o { if (![o respondsToSelector:@selector(pasteboard:provideDataForType:)]) return [self changeCount]; NSPasteboardItem *i = [self _item:0]; for (NSString *t in a) { [i _promise:^(NSString *w) { [o pasteboard:self provideDataForType:t]; } for:t]; if (_general && [type(t) isEqual:NSPasteboardTypeString]) dispatch_async(dispatch_get_main_queue(), ^{ [i dataForType:t]; }); } return [self changeCount]; }
- (BOOL)setData:(NSData *)d forType:(NSPasteboardType)t { [self _refresh]; if (!d || !t) return NO; if ([t isEqual:NSFilenamesPboardType]) { NSUInteger n = 0; id a = unplist(d); if (![a isKindOfClass:[NSArray class]]) return NO; for (id p in a) if ([p isKindOfClass:[NSString class]]) [[self _item:n++] setString:[[NSURL fileURLWithPath:p] absoluteString] forType:NSPasteboardTypeFileURL]; return YES; } return [[self _item:0] setData:d forType:t]; }
- (NSData *)dataForType:(NSPasteboardType)t { [self _refresh]; if ([t isEqual:NSFilenamesPboardType]) { NSArray *a = [self _files]; return [a count] ? plist(a) : nil; } for (NSPasteboardItem *i in [[_items copy] autorelease]) { NSData *d = [i dataForType:t]; if (d) return d; } return nil; }
- (BOOL)setString:(NSString *)s forType:(NSPasteboardType)t { return [self setData:utf8(s) forType:t]; } - (NSString *)stringForType:(NSPasteboardType)t { return text([self dataForType:t]); }
- (id)propertyListForType:(NSString *)t { return unplist([self dataForType:t]); } - (BOOL)setPropertyList:(id)o forType:(NSString *)t { return [self setData:plist(o) forType:t]; }
- (NSPasteboardType)availableTypeFromArray:(NSArray *)a { NSArray *have = [self types]; for (NSString *t in a) if ([have containsObject:type(t)]) return t; return nil; }

// ---- Objects: texts, addresses, files, pictures and what a program defines
static id object(NSPasteboardItem *i, Class c, NSDictionary *o) {
  if (c == [NSPasteboardItem class]) return i; NSString *f = [i stringForType:NSPasteboardTypeFileURL];
  if (c == [NSURL class]) { if (f) return [NSURL URLWithString:f]; if ([[o objectForKey:NSPasteboardURLReadingFileURLsOnlyKey] boolValue]) return nil; NSString *u = [i stringForType:NSPasteboardTypeURL]; if (u) return [NSURL URLWithString:u]; u = [i stringForType:NSPasteboardTypeString]; return [u rangeOfString:@"://"].location != NSNotFound || [u hasPrefix:@"magnet:"] ? [NSURL URLWithString:u] : nil; }
  if (c == [NSString class]) return [i stringForType:NSPasteboardTypeString];
  if (c == [NSAttributedString class]) { NSString *s = [i stringForType:NSPasteboardTypeString]; return s ? [[[NSAttributedString alloc] initWithString:s] autorelease] : nil; }
  if (c == [NSImage class]) { for (NSString *t in [NSArray arrayWithObjects:@"public.png", @"public.tiff", @"public.jpeg", nil]) { NSData *d = [i dataForType:t]; NSImage *p = d ? [[[NSImage alloc] initWithData:d] autorelease] : nil; if (p) return p; } return f ? [[[NSImage alloc] initWithContentsOfFile:[[NSURL URLWithString:f] path]] autorelease] : nil; }
  if ([c respondsToSelector:@selector(readableTypesForPasteboard:)] && [c instancesRespondToSelector:@selector(initWithPasteboardPropertyList:ofType:)]) for (NSString *t in [(id)c readableTypesForPasteboard:i->_board]) { NSData *d = [i dataForType:t]; NSUInteger how = [c respondsToSelector:@selector(readingOptionsForType:pasteboard:)] ? [(id)c readingOptionsForType:t pasteboard:i->_board] : 0; if (d) return [[(id)[c alloc] initWithPasteboardPropertyList:how & 1 ? text(d) : how & 2 ? unplist(d) : (id)d ofType:t] autorelease]; }
  return nil;
}
- (NSArray *)readObjectsForClasses:(NSArray *)c options:(NSDictionary *)o { [self _refresh]; NSMutableArray *a = [NSMutableArray array]; for (NSPasteboardItem *i in [[_items copy] autorelease]) for (Class k in c) { id x = object(i, k, o); if (x) { [a addObject:x]; break; } } return a; }
- (BOOL)canReadObjectForClasses:(NSArray *)c options:(NSDictionary *)o { return [[self readObjectsForClasses:c options:o] count] != 0; }
- (BOOL)canReadItemWithDataConformingToTypes:(NSArray *)a { return [self availableTypeFromArray:a] != nil; }
- (BOOL)writeObjects:(NSArray *)a {
  BOOL any = NO; [self _refresh]; for (id o in a) {
    NSPasteboardItem *i = [o isKindOfClass:[NSPasteboardItem class]] ? o : [[[NSPasteboardItem alloc] init] autorelease]; if (i->_board) { if (i->_board == self) { any = YES; continue; } NSPasteboardItem *n = [[[NSPasteboardItem alloc] init] autorelease]; for (NSString *t in [i types]) [n setData:[i dataForType:t] forType:t]; i = n; }
    else if (i == o) { }
    else if ([o isKindOfClass:[NSURL class]]) { [i setString:[o absoluteString] forType:[o isFileURL] ? NSPasteboardTypeFileURL : NSPasteboardTypeURL]; if (![o isFileURL]) [i setString:[o absoluteString] forType:NSPasteboardTypeString]; }
    else if ([o isKindOfClass:[NSString class]]) [i setString:o forType:NSPasteboardTypeString]; else if ([o isKindOfClass:[NSAttributedString class]]) [i setString:[o string] forType:NSPasteboardTypeString];
    else if ([o respondsToSelector:@selector(writableTypesForPasteboard:)]) { for (NSString *t in [o writableTypesForPasteboard:self]) [i setPropertyList:[o pasteboardPropertyListForType:t] forType:t]; }
    else if ([o respondsToSelector:@selector(TIFFRepresentation)]) [i setData:[o TIFFRepresentation] forType:@"public.tiff"];
    if ([i->_order count]) { [self _add:i]; any = YES; }
  } return any;
}
@end
@implementation NSURL (NSPasteboardSupport)
+ (NSURL *)URLFromPasteboard:(NSPasteboard *)p { return [[p readObjectsForClasses:[NSArray arrayWithObject:[NSURL class]] options:nil] firstObject]; } - (void)writeToPasteboard:(NSPasteboard *)p { [p writeObjects:[NSArray arrayWithObject:self]]; }
@end
