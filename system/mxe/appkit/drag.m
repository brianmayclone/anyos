// Dragging. The desktop moves what is dragged and tells windows of it; here the
// view below the pointer is asked what it would do, and the answer goes back.
#import "drag.h"
#import "pasteboard.h"
enum { ENTER = 1, OVER, LEAVE, DROP, ENDED }; enum { FORMAT_TEXT = 1, FORMAT_ADDRESSES, FORMAT_FILES, FORMAT_OWN = 0x1000 }; enum { COPY = 1, MOVE = 2, LINK = 4 };
static NSDragOperation allowed(int e) { return (e & COPY ? NSDragOperationCopy | NSDragOperationGeneric : 0) | (e & MOVE ? NSDragOperationMove | NSDragOperationGeneric : 0) | (e & LINK ? NSDragOperationLink : 0); }
static uint32_t effects(NSDragOperation o) { return (o & (NSDragOperationCopy | NSDragOperationGeneric | NSDragOperationPrivate) ? COPY : 0u) | (o & (NSDragOperationMove | NSDragOperationDelete | NSDragOperationGeneric) ? MOVE : 0u) | (o & NSDragOperationLink ? LINK : 0u); }
// One effect out of those that the source allows.
static uint32_t effect(NSDragOperation o, int may) { uint32_t e = o & NSDragOperationMove ? MOVE : o & NSDragOperationLink ? LINK : o ? COPY : 0; if (e && !(e & (uint32_t)may)) e = o & ~(NSDragOperation)(NSDragOperationMove | NSDragOperationLink) ? (uint32_t)(may & -may) : 0; return e; }

// ---- Out of a window
@implementation NSDraggingItem - (id)initWithPasteboardWriter:(id)w { if ((self = [super init])) self.item = w; return self; } - (void)setDraggingFrame:(NSRect)r contents:(id)c { self.draggingFrame = r; self.contents = c; } - (void)dealloc { [_item release]; [_contents release]; [_imageComponentsProvider release]; [super dealloc]; } @end
@implementation NSDraggingSession { @public id _source; NSDragOperation _mask; BOOL _done; NSInteger _number; NSPoint _at; }
- (NSPasteboard *)draggingPasteboard { return [NSPasteboard pasteboardWithName:NSPasteboardNameDrag]; } - (NSInteger)draggingSequenceNumber { return _number; } - (NSPoint)draggingLocation { return [NSEvent mouseLocation]; }
- (void)enumerateDraggingItemsWithOptions:(NSUInteger)o forView:(NSView *)v classes:(NSArray *)c searchOptions:(NSDictionary *)d usingBlock:(void (^)(NSDraggingItem *, NSInteger, BOOL *))b { }
- (void)dealloc { [_source release]; [super dealloc]; }
@end
static NSDraggingSession *session; static NSInteger numbers;
static NSDragOperation mask_of(id s, NSDraggingSession *n, BOOL inside) {
  if ([s respondsToSelector:@selector(draggingSession:sourceOperationMaskForDraggingContext:)]) return [s draggingSession:n sourceOperationMaskForDraggingContext:inside ? NSDraggingContextWithinApplication : NSDraggingContextOutsideApplication];
  return [s respondsToSelector:@selector(draggingSourceOperationMaskForLocal:)] ? [s draggingSourceOperationMaskForLocal:inside] : NSDragOperationCopy | NSDragOperationLink | NSDragOperationGeneric | NSDragOperationPrivate;
}
// The pasteboard for dragging is filled. False if no button is down.
static NSDraggingSession *start(id source, NSImage *image, NSPoint hot) {
  uint32_t canvas = drag_canvas(); if (!canvas || session) return nil; NSPasteboard *p = [NSPasteboard pasteboardWithName:NSPasteboardNameDrag];
  session = [[NSDraggingSession alloc] init]; session->_source = [source retain]; session->_number = ++numbers; session->_mask = mask_of(source, session, NO); NSDragOperation inside = mask_of(source, session, YES);
  if ([source respondsToSelector:@selector(draggingSession:willBeginAtPoint:)]) [source draggingSession:session willBeginAtPoint:[NSEvent mouseLocation]]; else if ([source respondsToSelector:@selector(draggedImage:beganAt:)]) [source draggedImage:image beganAt:[NSEvent mouseLocation]];
  // The desktop checks one mask for all windows. What others may not do is not among the forms they get.
  NSArray *f = [p _files]; NSMutableArray *good = [NSMutableArray array]; for (NSString *n in f) if ([n rangeOfString:@"\n"].location == NSNotFound) [good addObject:n]; NSString *t = [good count] ? [good componentsJoinedByString:@"\n"] : [p stringForType:NSPasteboardTypeString]; if (!t) t = [p stringForType:NSPasteboardTypeURL];
  NSData *d = session->_mask ? [t dataUsingEncoding:NSUTF8StringEncoding] : nil; if ([d length] > 65536) d = nil;
  NSData *look = image ? picture_data(image, NSMakeSize(128, 128), nil) : nil; int32_t none[2] = {0, 0}, head[4] = {!d ? FORMAT_OWN : [good count] ? FORMAT_FILES : FORMAT_TEXT, (int32_t)effects(session->_mask | inside), 0, 0};
  if (look) { const int32_t *s = [look bytes]; NSSize z = [image size]; head[2] = z.width > 0 ? MAX(0, MIN(s[0], (int32_t)(hot.x / z.width * s[0]))) : 0; head[3] = z.height > 0 ? MAX(0, MIN(s[1], (int32_t)(hot.y / z.height * s[1]))) : 0; }
  NSMutableData *m = [NSMutableData dataWithBytes:head length:sizeof head]; if (look) [m appendData:look]; else [m appendBytes:none length:sizeof none]; if (d) [m appendData:d]; display_send(MESSAGE_DRAG, canvas, [m bytes], [m length]); return session;
}
static void ended(int e) {
  NSDraggingSession *s = [session autorelease]; session = nil; drag_over(); if (!s) return; NSDragOperation o = e & MOVE ? NSDragOperationMove : e & COPY ? NSDragOperationCopy : e & LINK ? NSDragOperationLink : NSDragOperationNone; NSPoint p = [NSEvent mouseLocation]; s->_done = YES;
  if ([s->_source respondsToSelector:@selector(draggingSession:endedAtPoint:operation:)]) [s->_source draggingSession:s endedAtPoint:p operation:o]; else if ([s->_source respondsToSelector:@selector(draggedImage:endedAt:operation:)]) [s->_source draggedImage:nil endedAt:p operation:o];
}
static void put(NSArray *writers) {
  NSPasteboard *p = [NSPasteboard pasteboardWithName:NSPasteboardNameDrag]; for (id w in writers) if ([w isKindOfClass:[NSPasteboardItem class]] && ((NSPasteboardItem *)w)->_board == p) return;
  // They may take their data from what is there now.
  NSPasteboard *n = [[[NSPasteboard alloc] init] autorelease]; [n writeObjects:writers]; NSArray *a = [n pasteboardItems]; for (NSPasteboardItem *i in a) for (NSString *t in [i types]) [i dataForType:t]; [p clearContents]; [p writeObjects:a];
}
BOOL drag_begin(NSArray *writers, id source, NSImage *image, NSPoint hot) { if (!drag_canvas() || session) return NO; if (writers) put(writers); return start(source, image, hot) != nil; }
@implementation NSView (NSDraggingSource)
- (NSDraggingSession *)beginDraggingSessionWithItems:(NSArray *)a event:(NSEvent *)e source:(id)s {
  if (!drag_canvas() || session) return nil; NSMutableArray *w = [NSMutableArray array]; for (NSDraggingItem *i in a) if (i.item) [w addObject:i.item]; put(w);
  NSDraggingItem *f = [a firstObject]; id c = f.contents; if (!c && f.imageComponentsProvider) c = ((NSDraggingImageComponent *)[f.imageComponentsProvider() firstObject]).contents; if (![c isKindOfClass:[NSImage class]]) c = nil;
  NSPoint p = [self convertPoint:[e locationInWindow] fromView:nil]; NSRect r = f.draggingFrame; return start(s, c, NSMakePoint(p.x - r.origin.x, [self isFlipped] ? p.y - r.origin.y : NSMaxY(r) - p.y));
}
// Returns after the drag, as programs of that time expect.
- (void)dragImage:(NSImage *)i at:(NSPoint)at offset:(NSSize)o event:(NSEvent *)e pasteboard:(NSPasteboard *)b source:(id)s slideBack:(BOOL)y {
  if (!drag_canvas() || session) return; if (b && b != [NSPasteboard pasteboardWithName:NSPasteboardNameDrag]) put([b pasteboardItems]); NSPoint p = [self convertPoint:[e locationInWindow] fromView:nil]; CGFloat h = [i size].height; NSDraggingSession *n = [[start(s, i, NSMakePoint(p.x - at.x, [self isFlipped] ? p.y - (at.y - h) : at.y + h - p.y)) retain] autorelease];
  while (n && !n->_done) @autoreleasepool { NSEvent *x = [NSApp nextEventMatchingMask:NSEventMaskAny untilDate:[NSDate dateWithTimeIntervalSinceNow:.1] inMode:NSEventTrackingRunLoopMode dequeue:YES]; if (x) [NSApp sendEvent:x]; }
}
- (BOOL)dragFile:(NSString *)f fromRect:(NSRect)r slideBack:(BOOL)y event:(NSEvent *)e { return f && drag_begin([NSArray arrayWithObject:[NSURL fileURLWithPath:f]], self, [[NSWorkspace sharedWorkspace] iconForFile:f], NSZeroPoint); }
@end
@implementation NSWindow (NSDraggingSource)
- (NSDraggingSession *)beginDraggingSessionWithItems:(NSArray *)a event:(NSEvent *)e source:(id)s { return [_content beginDraggingSessionWithItems:a event:e source:s]; }
- (void)dragImage:(NSImage *)i at:(NSPoint)p offset:(NSSize)o event:(NSEvent *)e pasteboard:(NSPasteboard *)b source:(id)s slideBack:(BOOL)y { [_content dragImage:i at:[_content convertPoint:p fromView:nil] offset:o event:e pasteboard:b source:s slideBack:y]; }
@end
@implementation NSDraggingImageComponent - (id)initWithKey:(NSString *)k { if ((self = [super init])) self.key = k; return self; } + (id)draggingImageComponentWithKey:(NSString *)k { return [[[self alloc] initWithKey:k] autorelease]; } - (void)dealloc { [_key release]; [_contents release]; [super dealloc]; } @end

// ---- Into a window
static char drag_key; static BOOL registered;
static NSArray *wanted(id o) { return objc_getAssociatedObject(o, &drag_key); }
static void want(id o, NSArray *a) { objc_setAssociatedObject(o, &drag_key, a, OBJC_ASSOCIATION_COPY_NONATOMIC); if (![a count] || registered) return; registered = YES; for (NSWindow *w in open_windows()) if (w->_exists) drag_window((uint32_t)w->_number); }
// From the first view that takes something on, the desktop asks at every window.
void drag_window(uint32_t w) { if (registered) display_words(MESSAGE_DROPS, w, 1, 1); }
@interface MXEDraggingInfo : NSObject <NSDraggingInfo> { @public NSWindow *_window; NSPasteboard *_board; NSPoint _at; NSDragOperation _mask, _answer; id _target; NSInteger _number; }
@property NSInteger draggingFormation, numberOfValidItemsForDrop; @property BOOL animatesToDestination;
@end
@implementation MXEDraggingInfo
- (void)dealloc { [_window release]; [_board release]; [_target release]; [super dealloc]; }
- (NSWindow *)draggingDestinationWindow { return _window; } - (NSDragOperation)draggingSourceOperationMask { return _mask; } - (NSPoint)draggingLocation { return _at; } - (NSPoint)draggedImageLocation { return _at; } - (NSImage *)draggedImage { return nil; } - (NSPasteboard *)draggingPasteboard { return _board; } - (id)draggingSource { return session ? session->_source : nil; } - (NSInteger)draggingSequenceNumber { return _number; }
- (void)slideDraggedImageTo:(NSPoint)p { } - (NSArray *)namesOfPromisedFilesDroppedAtDestination:(NSURL *)u { return nil; } - (NSInteger)springLoadingHighlight { return 0; } - (void)resetSpringLoading { }
- (void)enumerateDraggingItemsWithOptions:(NSUInteger)o forView:(NSView *)v classes:(NSArray *)c searchOptions:(NSDictionary *)d usingBlock:(void (^)(NSDraggingItem *, NSInteger, BOOL *))b { BOOL stop = NO; NSInteger n = 0; for (id x in [_board readObjectsForClasses:c options:d]) { NSDraggingItem *i = [[[NSDraggingItem alloc] initWithPasteboardWriter:x] autorelease]; b(i, n++, &stop); if (stop) break; } }
@end
static MXEDraggingInfo *over;
static BOOL takes(id o) {
  static NSDictionary *kinds; if (!kinds) kinds = [[NSDictionary alloc] initWithObjectsAndKeys:NSPasteboardTypeURL, NSPasteboardTypeFileURL, @"public.text", NSPasteboardTypeString, @"public.plain-text", @"public.utf8-plain-text", nil];
  NSArray *w = wanted(o), *have = [over->_board types]; if (![w count]) return NO; for (NSString *t in w) { NSString *n = pasteboard_type(t); if ([have containsObject:n]) return YES; for (NSString *h in have) if ([[kinds objectForKey:h] isEqual:n] || ([n isEqual:@"public.data"] || [n isEqual:@"public.item"])) return YES; } return NO;
}
// A window without own methods has a delegate for them.
static id target(NSWindow *w, NSPoint p) { NSView *v = [w->_content hitTest:p]; for (v = v ? v : w->_content; v; v = [v superview]) if (takes(v)) return v; return takes(w) ? [w respondsToSelector:@selector(draggingEntered:)] || !w->_delegate ? (id)w : w->_delegate : nil; }
#define ASK(o, m, otherwise) ([(o) respondsToSelector:@selector(m)] ? [(o) m over] : (otherwise))
static void leave(void) { id t = [over->_target autorelease]; over->_target = nil; over->_answer = 0; if ([t respondsToSelector:@selector(draggingExited:)]) [t draggingExited:over]; }
static void move(NSWindow *w, NSPoint p) {
  over->_at = p; id t = target(w, p); if (t != over->_target) { if (over->_target) leave(); over->_target = [t retain]; over->_answer = t ? ASK(t, draggingEntered:, NSDragOperationNone) : 0; }
  else if (t && [t respondsToSelector:@selector(draggingUpdated:)]) over->_answer = [t draggingUpdated:over]; over->_answer &= over->_mask;
}
static void fill(NSPasteboard *b, int format, NSString *s) {
  [b clearContents]; if (![s length]) return; if (format == FORMAT_FILES) { NSMutableArray *a = [NSMutableArray array]; for (NSString *f in [s componentsSeparatedByString:@"\n"]) if ([f length]) [a addObject:[NSURL fileURLWithPath:f]]; [b writeObjects:a]; }
  else if (format == FORMAT_ADDRESSES) { NSMutableArray *a = [NSMutableArray array]; for (NSString *l in [s componentsSeparatedByCharactersInSet:[NSCharacterSet newlineCharacterSet]]) { NSURL *u = [l length] && ![l hasPrefix:@"#"] ? [NSURL URLWithString:l] : nil; if (u) [a addObject:u]; } [b writeObjects:a]; } else if (format == FORMAT_TEXT) [b setString:s forType:NSPasteboardTypeString];
}
void drag_event(const Event *e, NSString *text) {
  int phase = e->v[0] & 255; if (phase == ENDED) { ended(e->v[3]); return; }
  NSWindow *w = [NSApp windowWithWindowNumber:(NSInteger)e->window]; if (phase == LEAVE || !w || !w->_exists) { if (over && (!w || over->_window == w)) { if (over->_target) leave(); [over autorelease]; over = nil; } return; }
  // Something of this program is on the pasteboard already, with all its types.
  if (phase == ENTER || !over || over->_window != w) { if (over) { if (over->_target) leave(); [over autorelease]; } over = [[MXEDraggingInfo alloc] init]; over->_window = [w retain]; over->_board = [[NSPasteboard pasteboardWithName:NSPasteboardNameDrag] retain]; over->_number = session ? session->_number : ++numbers; if (!session) fill(over->_board, e->v[4], text); }
  MXEDraggingInfo *now = [[over retain] autorelease]; int may = phase == DROP ? COPY | MOVE | LINK : e->v[3]; if (phase != DROP) now->_mask = session ? mask_of(session->_source, session, YES) : allowed(may); NSWindow *modal = [NSApp modalWindow];
  NSPoint p = NSMakePoint(e->v[1], [w->_content frame].size.height + w->_top - e->v[2]); drag_pointer([w convertRectToScreen:NSMakeRect(p.x, p.y, 0, 0)].origin); if (modal && modal != w) { if (phase != DROP) display_words(MESSAGE_ACCEPT, e->window, 1, 0); return; }
  move(w, p); if (over != now) return; if (phase != DROP) { display_words(MESSAGE_ACCEPT, e->window, 1, (int)effect(now->_answer, may)); return; }
  id t = [[now->_target retain] autorelease]; if (t && now->_answer) { if (ASK(t, prepareForDragOperation:, YES) && ASK(t, performDragOperation:, NO) && [t respondsToSelector:@selector(concludeDragOperation:)]) [t concludeDragOperation:now]; if ([t respondsToSelector:@selector(draggingEnded:)]) [t draggingEnded:now]; if (over == now) { [now->_target release]; now->_target = nil; } } else if (t) leave();
  if (over == now) { [over autorelease]; over = nil; }
}
@implementation NSView (NSDragging)
- (NSArray *)registeredDraggedTypes { NSArray *a = wanted(self); return a ? a : [NSArray array]; } - (void)registerForDraggedTypes:(NSArray *)a { want(self, a); } - (void)unregisterDraggedTypes { want(self, nil); }
- (NSScrollView *)enclosingScrollView { NSView *v = self; while (v && ![v isKindOfClass:[NSScrollView class]]) v = v->_superview; return (NSScrollView *)v; }
- (NSDragOperation)draggingEntered:(id)i { return NSDragOperationNone; } - (NSDragOperation)draggingUpdated:(id)i { return over ? over->_answer : NSDragOperationNone; } - (void)draggingExited:(id)i { } - (BOOL)prepareForDragOperation:(id)i { return YES; } - (BOOL)performDragOperation:(id)i { return NO; } - (void)concludeDragOperation:(id)i { } - (void)draggingEnded:(id)i { } - (BOOL)wantsPeriodicDraggingUpdates { return YES; }
@end
@implementation NSWindow (NSDragging)
- (void)registerForDraggedTypes:(NSArray *)a { want(self, a); } - (void)unregisterDraggedTypes { want(self, nil); }
@end

// ---- Tables and trees
static char drop_key, inside_key, outside_key, upright_key; typedef struct { NSInteger row, how; } Place;
static NSPasteboard *board(void) { return [NSPasteboard pasteboardWithName:NSPasteboardNameDrag]; }
@implementation NSTableView (NSDragging)
// Kept only: a drag of rows starts in every direction.
- (BOOL)verticalMotionCanBeginDrag { NSNumber *n = objc_getAssociatedObject(self, &upright_key); return !n || [n boolValue]; } - (void)setVerticalMotionCanBeginDrag:(BOOL)y { objc_setAssociatedObject(self, &upright_key, [NSNumber numberWithBool:y], OBJC_ASSOCIATION_RETAIN); }
- (void)setDropRow:(NSInteger)r dropOperation:(NSUInteger)o { NSInteger n = [self numberOfRows]; Place p = {r < 0 || r > n ? -1 : r, r < 0 ? 0 : (NSInteger)o}; objc_setAssociatedObject(self, &drop_key, [NSValue valueWithBytes:&p objCType:@encode(Place)], OBJC_ASSOCIATION_RETAIN); }
- (Place)_dropPlace { Place p = {-1, 0}; [objc_getAssociatedObject(self, &drop_key) getValue:&p]; return p; }
- (void)setDraggingSourceOperationMask:(NSDragOperation)m forLocal:(BOOL)y { objc_setAssociatedObject(self, y ? &inside_key : &outside_key, [NSNumber numberWithUnsignedInteger:m], OBJC_ASSOCIATION_RETAIN); }
- (NSDragOperation)draggingSession:(NSDraggingSession *)s sourceOperationMaskForDraggingContext:(NSDraggingContext)c { NSNumber *n = objc_getAssociatedObject(self, c == NSDraggingContextWithinApplication ? &inside_key : &outside_key); return n ? [n unsignedIntegerValue] : c == NSDraggingContextWithinApplication ? NSDragOperationEvery : NSDragOperationNone; }
// Where a drop would go: on a row, or between two of them near an edge.
- (void)_propose:(id<NSDraggingInfo>)i { NSPoint p = [self convertPoint:[i draggingLocation] fromView:nil]; NSInteger r = [self rowAtPoint:p], n = [self numberOfRows]; if (r < 0) { [self setDropRow:n dropOperation:NSTableViewDropAbove]; return; } NSRect a = [self rectOfRow:r]; CGFloat k = (p.y - a.origin.y) / fmax(1, a.size.height); if (k < .25) [self setDropRow:r dropOperation:NSTableViewDropAbove]; else if (k > .75) [self setDropRow:r + 1 dropOperation:NSTableViewDropAbove]; else [self setDropRow:r dropOperation:NSTableViewDropOn]; }
- (NSDragOperation)_validate:(id)i { if (![_source respondsToSelector:@selector(tableView:validateDrop:proposedRow:proposedDropOperation:)]) return NSDragOperationNone; Place p = [self _dropPlace]; return [_source tableView:self validateDrop:i proposedRow:p.row proposedDropOperation:(NSUInteger)p.how]; }
- (BOOL)_accept:(id)i { if (![_source respondsToSelector:@selector(tableView:acceptDrop:row:dropOperation:)]) return NO; Place p = [self _dropPlace]; return [_source tableView:self acceptDrop:i row:p.row dropOperation:(NSUInteger)p.how]; }
- (void)_mark:(BOOL)y { Place p = [self _dropPlace]; for (NSNumber *k in _rowViews) { NSInteger r = [k integerValue]; NSTableRowView *v = [_rowViews objectForKey:k]; row_mark(v, !y ? 0 : p.how == NSTableViewDropOn ? (r == p.row ? 1 : 0) : r == p.row ? 2 : r == p.row - 1 && p.row == _count ? 3 : 0); } }
- (NSDragOperation)draggingEntered:(id)i { return [self draggingUpdated:i]; } - (NSDragOperation)draggingUpdated:(id)i { [self _propose:i]; NSDragOperation o = [self _validate:i]; [self _mark:o != 0]; return o; } - (void)draggingExited:(id)i { [self _mark:NO]; } - (BOOL)performDragOperation:(id)i { [self _mark:NO]; return [self _accept:i]; }

// What rows give away. Nil if the program does not let them go.
- (NSArray *)_writers:(NSIndexSet *)rows { if ([_source respondsToSelector:@selector(tableView:pasteboardWriterForRow:)]) { NSMutableArray *a = [NSMutableArray array]; [rows enumerateIndexesUsingBlock:^(NSUInteger r, BOOL *stop) { id w = [_source tableView:self pasteboardWriterForRow:(NSInteger)r]; if (w) [a addObject:w]; }]; return [a count] ? a : nil; } if (![_source respondsToSelector:@selector(tableView:writeRowsWithIndexes:toPasteboard:)]) return nil; [board() clearContents]; return [_source tableView:self writeRowsWithIndexes:rows toPasteboard:board()] ? [board() pasteboardItems] : nil; }
- (BOOL)_gives { return [_source respondsToSelector:@selector(tableView:pasteboardWriterForRow:)] || [_source respondsToSelector:@selector(tableView:writeRowsWithIndexes:toPasteboard:)]; }
- (BOOL)_drag:(NSInteger)r { NSIndexSet *rows = [_chosen containsIndex:(NSUInteger)r] ? [[_chosen copy] autorelease] : [NSIndexSet indexSetWithIndex:(NSUInteger)r]; NSArray *w = [self _writers:rows]; return w && drag_begin(w, self, nil, NSZeroPoint); }
@end
@implementation NSOutlineView (NSDragging)
static char item_key;
- (void)setDropItem:(id)i dropChildIndex:(NSInteger)n { objc_setAssociatedObject(self, &item_key, [NSArray arrayWithObjects:[NSNumber numberWithInteger:n], i, nil], OBJC_ASSOCIATION_RETAIN); NSInteger r = i ? [self rowForItem:i] : -1; if (n == NSOutlineViewDropOnItemIndex) { [self setDropRow:r dropOperation:NSTableViewDropOn]; return; } if (n < [self numberOfChildrenOfItem:i] && (!i || [self isItemExpanded:i])) r = [self rowForItem:[self child:n ofItem:i]]; else r = r < 0 ? [self numberOfRows] : r + 1; [self setDropRow:r dropOperation:NSTableViewDropAbove]; }
- (void)_propose:(id)i { [super _propose:i]; Place p = [self _dropPlace]; if (p.how == NSTableViewDropOn) { [self setDropItem:[self itemAtRow:p.row] dropChildIndex:NSOutlineViewDropOnItemIndex]; return; } id n = [self itemAtRow:p.row]; if (n) [self setDropItem:[self parentForItem:n] dropChildIndex:[self childIndexForItem:n]]; else [self setDropItem:nil dropChildIndex:p.row < 0 ? NSOutlineViewDropOnItemIndex : [self numberOfChildrenOfItem:nil]]; }
- (id)_dropItem:(NSInteger *)n { NSArray *a = objc_getAssociatedObject(self, &item_key); *n = [a count] ? [[a objectAtIndex:0] integerValue] : NSOutlineViewDropOnItemIndex; return [a count] > 1 ? [a objectAtIndex:1] : nil; }
- (NSDragOperation)_validate:(id)i { NSInteger n; id t = [self _dropItem:&n]; return [_source respondsToSelector:@selector(outlineView:validateDrop:proposedItem:proposedChildIndex:)] ? [_source outlineView:self validateDrop:i proposedItem:t proposedChildIndex:n] : NSDragOperationNone; }
- (BOOL)_accept:(id)i { NSInteger n; id t = [self _dropItem:&n]; return [_source respondsToSelector:@selector(outlineView:acceptDrop:item:childIndex:)] && [_source outlineView:self acceptDrop:i item:t childIndex:n]; }
- (BOOL)_gives { return [_source respondsToSelector:@selector(outlineView:pasteboardWriterForItem:)] || [_source respondsToSelector:@selector(outlineView:writeItems:toPasteboard:)]; }
- (NSArray *)_writers:(NSIndexSet *)rows { NSMutableArray *items = [NSMutableArray array], *a = [NSMutableArray array]; [rows enumerateIndexesUsingBlock:^(NSUInteger r, BOOL *stop) { id x = [self itemAtRow:(NSInteger)r]; if (x) [items addObject:x]; }]; if ([_source respondsToSelector:@selector(outlineView:pasteboardWriterForItem:)]) { for (id x in items) { id w = [_source outlineView:self pasteboardWriterForItem:x]; if (w) [a addObject:w]; } return [a count] ? a : nil; } if (![self _gives]) return nil; [board() clearContents]; return [_source outlineView:self writeItems:items toPasteboard:board()] ? [board() pasteboardItems] : nil; }
@end
