// Texts of several lines. The text area of libanyui shows and edits them; the
// objects here keep the text and tell the program about changes. The area has
// one font and one colour, so attributes of parts stay in the storage only.
#import "view.h"
#import "textsystem.h"
#import "textedit.h"
#define VALUE(type, get, set, field) - (type)get { return field; } - (void)set:(type)v { field = v; }
#define OBJECT(type, get, set, field, how) - (type)get { return field; } - (void)set:(type)v { if (v != field) { [field autorelease]; field = [v how]; } }
NAMED(NSTextDidBeginEditingNotification, "NSTextDidBeginEditingNotification") NAMED(NSTextDidChangeNotification, "NSTextDidChangeNotification") NAMED(NSTextDidEndEditingNotification, "NSTextDidEndEditingNotification") NAMED(NSTextViewDidChangeSelectionNotification, "NSTextViewDidChangeSelectionNotification")
// What the desktop takes in one message.
#define MOST_BYTES ((1 << 20) - 128)

// The part of a view in a file that views of the same text share.
@interface MXETextFlags : NSObject { @public uint32_t _flags; NSColor *_back; }
@end
@implementation MXETextFlags
- (id)initWithCoder:(NSCoder *)c { if ((self = [super init])) { _flags = (uint32_t)[c decodeIntForKey:@"NSFlags"]; id b = [c decodeObjectForKey:@"NSBackgroundColor"]; if ([b isKindOfClass:[NSColor class]]) _back = [b copy]; } return self; } - (void)dealloc { [_back release]; [super dealloc]; }
@end
@interface NSTextViewSharedData : MXETextFlags
@end
@implementation NSTextViewSharedData
@end
@interface NSTextView ()
- (void)_storageChanged:(NSRange)r by:(NSInteger)d;
- (void)_adoptStorage:(NSTextStorage *)storage;
@end
@implementation NSTextStorage { NSMutableAttributedString *_inner; NSMutableArray *_managers; __weak id _delegate; }
- (id)_start:(NSMutableAttributedString *)s { _inner = s; _managers = [[NSMutableArray alloc] init]; return self; }
- (id)init { return (self = [super init]) ? [self _start:[[NSMutableAttributedString alloc] init]] : nil; } - (id)initWithString:(NSString *)s { return (self = [super init]) ? [self _start:[[NSMutableAttributedString alloc] initWithString:s]] : nil; }
- (id)initWithString:(NSString *)s attributes:(NSDictionary *)a { return (self = [super init]) ? [self _start:[[NSMutableAttributedString alloc] initWithString:s attributes:a]] : nil; } - (id)initWithAttributedString:(NSAttributedString *)s { return (self = [super init]) ? [self _start:[[NSMutableAttributedString alloc] initWithAttributedString:s]] : nil; }
- (id)initWithCoder:(NSCoder *)c { id s = [c decodeObjectForKey:@"NSString"]; return [self initWithString:[s isKindOfClass:[NSString class]] ? s : @""]; }
- (void)dealloc { for (NSLayoutManager *m in _managers) m->_storage = nil; [_managers release]; [_inner release]; [super dealloc]; }
- (NSString *)string { return [_inner string]; } - (NSDictionary *)attributesAtIndex:(NSUInteger)i effectiveRange:(NSRangePointer)r { return [_inner attributesAtIndex:i effectiveRange:r]; }
// Subclasses may keep their own backing string. The range describes the
// old text, while the actual replacement has already happened.
- (void)edited:(NSTextStorageEditActions)mask range:(NSRange)r changeInLength:(NSInteger)d {
  if (!(mask & (NSTextStorageEditedCharacters | NSTextStorageEditedAttributes))) return;
  if (mask & NSTextStorageEditedCharacters) {
    NSUInteger length = [self length];
    if (r.location > length || r.length > NSUIntegerMax - r.location ||
        (d < 0 && 0 - (NSUInteger)d > r.length) ||
        (d > 0 && (NSUInteger)d > NSUIntegerMax - r.length) ||
        r.length + (NSUInteger)d > length - r.location) return;
  }
  for (NSLayoutManager *m in _managers) [m _forget];
  for (NSLayoutManager *m in _managers) for (NSTextContainer *c in m->_containers) {
    if (mask & NSTextStorageEditedCharacters) [c->_view _storageChanged:r by:d];
    else [c->_view setNeedsDisplay:YES];
  }
  [self _edited:mask range:r by:d];
}
- (void)replaceCharactersInRange:(NSRange)r withString:(NSString *)s {
  NSInteger delta = (NSInteger)[s length] - (NSInteger)r.length;
  [_inner replaceCharactersInRange:r withString:s];
  [self edited:NSTextStorageEditedCharacters range:r changeInLength:delta];
}
- (void)setAttributes:(NSDictionary *)a range:(NSRange)r {
  [_inner setAttributes:a range:r];
  [self edited:NSTextStorageEditedAttributes range:r changeInLength:0];
}
- (NSArray *)layoutManagers { return [NSArray arrayWithArray:_managers]; } VALUE(id, delegate, setDelegate, _delegate)
- (void)addLayoutManager:(NSLayoutManager *)m { if (!m || m->_storage == self) return; [[m retain] autorelease]; [m->_storage removeLayoutManager:m]; [_managers addObject:m]; m->_storage = self;
  // Attaching a manager does not edit the text of the other views.
  [m _forget];
  for (NSTextContainer *c in m->_containers) [c->_view _adoptStorage:self];
}
- (void)removeLayoutManager:(NSLayoutManager *)m { if (m->_storage != self) return; m->_storage = nil; [m->_shown release]; m->_shown = nil; [m _forget]; [_managers removeObjectIdenticalTo:m]; }
- (void)_all:(NSString *)k value:(id)v { NSRange r = NSMakeRange(0, [self length]); if (!r.length) return; v ? [self addAttribute:k value:v range:r] : [self removeAttribute:k range:r]; }
- (NSFont *)font { return [self length] ? [self attribute:NSFontAttributeName atIndex:0 effectiveRange:NULL] : nil; } - (void)setFont:(NSFont *)f { [self _all:NSFontAttributeName value:f]; } - (NSColor *)foregroundColor { return [self length] ? [self attribute:NSForegroundColorAttributeName atIndex:0 effectiveRange:NULL] : nil; } - (void)setForegroundColor:(NSColor *)c { [self _all:NSForegroundColorAttributeName value:c]; }
@end

@implementation NSLayoutManager
- (id)init { if ((self = [super init])) _containers = [[NSMutableArray alloc] init]; return self; } - (void)dealloc { [self _forget]; [_rects release]; for (NSTextContainer *c in _containers) c->_manager = nil; [_containers release]; [super dealloc]; }
- (id)initWithCoder:(NSCoder *)c { if ((self = [self init])) { id s = [c decodeObjectForKey:@"NSTextStorage"]; if ([s isKindOfClass:[NSTextStorage class]]) [s addLayoutManager:self]; } return self; } - (void)encodeWithCoder:(NSCoder *)c { }
- (NSTextStorage *)textStorage { return _storage; } - (void)setTextStorage:(NSTextStorage *)s { s ? [s addLayoutManager:self] : [_storage removeLayoutManager:self]; } - (NSArray *)textContainers { return [NSArray arrayWithArray:_containers]; } VALUE(id, delegate, setDelegate, _delegate)
- (void)replaceTextStorage:(NSTextStorage *)storage {
  if (!storage || storage == _storage) return;
  // The old storage owns the managers. Snapshot the whole group before
  // removing any of them, including the receiver.
  NSArray *group = _storage ? _storage.layoutManagers : @[self];
  for (NSLayoutManager *m in group) [storage addLayoutManager:m];
}
- (void)addTextContainer:(NSTextContainer *)c { if (!c || c->_manager == self) return;
  if (!_containers.count) [self _forget];
  [_containers addObject:c];
  [c setLayoutManager:nil];
  c->_manager = self;
}
// Allowing gaps does not require making them. CoreText builds one frame.
- (BOOL)hasNonContiguousLayout { return NO; }
- (void)ensureLayoutForTextContainer:(NSTextContainer *)c {
  if (c && c == _containers.firstObject) [self ensureLayoutForCharacterRange:NSMakeRange(0, _storage.length)];
}
- (NSRect)usedRectForTextContainer:(NSTextContainer *)c {
  if (![_storage length]) return NSMakeRect(0, 0, 2 * c->_padding, 0); NSMutableAttributedString *s = [[[NSMutableAttributedString alloc] initWithAttributedString:_storage] autorelease]; NSFont *f = c->_view ? [c->_view font] : nil; if (!f) f = [NSFont userFontOfSize:0];
  for (NSUInteger i = 0; i < [s length];) { NSRange r; if (![s attribute:NSFontAttributeName atIndex:i effectiveRange:&r]) [s addAttribute:NSFontAttributeName value:f range:r]; i = NSMaxRange(r); }
  CTFramesetterRef m = CTFramesetterCreateWithAttributedString((CFAttributedStringRef)s); if (!m) return NSZeroRect; CGFloat w = c->_size.width > 0 && c->_size.width < 1e6 ? c->_size.width - 2 * c->_padding : CGFLOAT_MAX; CGSize z = CTFramesetterSuggestFrameSizeWithConstraints(m, CFRangeMake(0, 0), NULL, CGSizeMake(w, CGFLOAT_MAX), NULL); CFRelease(m); return NSMakeRect(0, 0, ceil(z.width) + 2 * c->_padding, ceil(z.height));
}
- (CGFloat)defaultLineHeightForFont:(NSFont *)f { return ceil([f ascender] - [f descender] + [f leading]); }
// There is one way to set text. The choices of old versions are kept, nothing more.
VALUE(NSInteger, typesetterBehavior, setTypesetterBehavior, _behavior) VALUE(BOOL, usesScreenFonts, setUsesScreenFonts, _screenFonts)
@end

@implementation NSTextContainer
- (id)initWithSize:(NSSize)s { if ((self = [super init])) { _size = s; _padding = 5; } return self; } - (id)initWithContainerSize:(NSSize)s { return [self initWithSize:s]; } - (id)init { return [self initWithSize:NSZeroSize]; }
- (id)initWithCoder:(NSCoder *)c { if ((self = [self initWithSize:NSMakeSize([c decodeDoubleForKey:@"NSWidth"], 1e7)])) { id m = [c decodeObjectForKey:@"NSLayoutManager"]; if ([m isKindOfClass:[NSLayoutManager class]]) [m addTextContainer:self]; _wide = [c decodeIntegerForKey:@"NSTCFlags"] & 1; } return self; } - (void)encodeWithCoder:(NSCoder *)c { }
VALUE(NSSize, size, setSize, _size) VALUE(NSSize, containerSize, setContainerSize, _size) VALUE(CGFloat, lineFragmentPadding, setLineFragmentPadding, _padding) VALUE(BOOL, widthTracksTextView, setWidthTracksTextView, _wide) VALUE(BOOL, heightTracksTextView, setHeightTracksTextView, _high) VALUE(NSTextView *, textView, setTextView, _view)
- (void)replaceLayoutManager:(NSLayoutManager *)manager {
  if (!manager || manager == _manager) return;
  NSLayoutManager *old = _manager;
  if (!old) {
    [manager addTextContainer:self];
    [_view _adoptStorage:manager.textStorage];
    return;
  }
  NSTextStorage *storage = old.textStorage;
  if (storage && manager.textStorage != storage) [storage addLayoutManager:manager];
  for (NSTextContainer *c in old.textContainers) {
    [manager addTextContainer:c];
    [c->_view _adoptStorage:manager.textStorage];
  }
  [storage removeLayoutManager:old];
}
- (NSLayoutManager *)layoutManager { return _manager; } - (void)setLayoutManager:(NSLayoutManager *)m { if (m) [m addTextContainer:self]; else if (_manager) { NSLayoutManager *o = _manager; _manager = nil; if (o->_containers.firstObject == self) [o _forget]; [o->_containers removeObjectIdenticalTo:self]; } }
@end

// Places in the text area are counted in bytes of UTF-8.
static NSUInteger bytes_to(NSString *s, NSUInteger i) { return [[s substringToIndex:MIN(i, [s length])] lengthOfBytesUsingEncoding:NSUTF8StringEncoding]; }
static NSUInteger index_of(NSString *s, NSUInteger bytes) { const uint8_t *p = (const uint8_t *)[s UTF8String]; NSUInteger n = 0; for (NSUInteger i = 0; i < bytes && p && p[i]; i++) if ((p[i] & 0xc0) != 0x80) n += p[i] >= 0xf0 ? 2 : 1; return MIN(n, [s length]); }

@implementation NSText
@dynamic string, delegate, editable, selectable, richText, fieldEditor, importsGraphics, usesFontPanel, drawsBackground, verticallyResizable, horizontallyResizable, backgroundColor, textColor, font, alignment, minSize, maxSize, selectedRange;
- (id)initWithFrame:(NSRect)r { if ([self class] == [NSText class]) { [self release]; return (id)[[NSTextView alloc] initWithFrame:r]; } return [super initWithFrame:r]; }
- (void)replaceCharactersInRange:(NSRange)r withString:(NSString *)s { } - (void)scrollRangeToVisible:(NSRange)r { } - (void)sizeToFit { }
- (void)selectAll:(id)s { } - (void)copy:(id)s { } - (void)cut:(id)s { } - (void)paste:(id)s { } - (void)delete:(id)s { }
@end

@implementation NSTextView {
  NSTextStorage *_text; NSTextContainer *_container; __weak id _delegate; NSColor *_back, *_colour, *_caret; NSFont *_font; NSTextAlignment _alignment; NSSize _least, _most, _inset; NSRange _selected; NSDictionary *_typing, *_links, *_marks;
  BOOL _fixed, _unselectable, _rich, _field, _pictures, _panel, _clear, _tall, _broad, _stale, _mine, _editing, _undo, _bar, _finds, _searches, _tips, _quotes, _dashes, _replaces, _corrects, _detects, _data, _spells, _grammar;
}
- (void)setNeedsDisplayInRect:(NSRect)rect avoidAdditionalLayout:(BOOL)avoid {
  // NSView queues a redraw without measuring text. Use super because a
  // subclass can forward its one-argument override to this method.
  [super setNeedsDisplayInRect:rect];
}
+ (NSScrollView *)scrollableTextView { NSScrollView *s = [[[NSScrollView alloc] initWithFrame:NSMakeRect(0, 0, 200, 100)] autorelease]; [s setHasVerticalScroller:YES]; NSTextView *v = [[[self alloc] initWithFrame:NSMakeRect(0, 0, 200, 100)] autorelease]; [s setDocumentView:v]; return s; }
- (id)initWithFrame:(NSRect)r textContainer:(NSTextContainer *)c { if ((self = [super initWithFrame:r])) { _most = NSMakeSize(1e7, 1e7); _tall = YES; _rich = YES; [self setTextContainer:c]; } return self; }
static NSTextContainer *chain(NSTextStorage *s, NSRect r) { NSLayoutManager *m = [[[NSLayoutManager alloc] init] autorelease]; NSTextContainer *c = [[[NSTextContainer alloc] initWithSize:NSMakeSize(r.size.width, 1e7)] autorelease]; [c setWidthTracksTextView:YES]; [m addTextContainer:c]; [s addLayoutManager:m]; return c; }
- (id)initWithFrame:(NSRect)r { return [self initWithFrame:r textContainer:chain([[[NSTextStorage alloc] init] autorelease], r)]; }
- (id)initWithCoder:(NSCoder *)c {
  if (!(self = [super initWithCoder:c])) return nil; _most = NSMakeSize(1e7, 1e7); _tall = YES; id k = [c decodeObjectForKey:@"NSTextContainer"], old = [k isKindOfClass:[NSTextContainer class]] ? [[k layoutManager] textStorage] : nil; NSTextStorage *s = [[[NSTextStorage alloc] init] autorelease]; if (old) [s setAttributedString:old]; [self setTextContainer:chain(s, _frame)];
  // Flags: 1 can be selected, 2 can be edited, 4 several fonts, 0x400 undo. A view without background lacks 0x100 or, in older files, 0x800. They are in an object that several views could share.
  id d = [c decodeObjectForKey:@"NSSharedData"]; if ([d isKindOfClass:[MXETextFlags class]]) { MXETextFlags *t = d; _unselectable = !(t->_flags & 1); _fixed = !(t->_flags & 2); _rich = t->_flags >> 2 & 1; _undo = t->_flags >> 10 & 1; _clear = (t->_flags & 0x900) != 0x900; if (!_clear) _back = [t->_back copy]; } id x = [c decodeObjectForKey:@"NSTextViewTextColor"]; if ([x isKindOfClass:[NSColor class]]) _colour = [x copy]; _delegate = [c decodeObjectForKey:@"NSDelegate"]; return self;
}
- (void)dealloc { if (_container) _container->_view = nil; [_container release]; [_text release]; [_back release]; [_colour release]; [_caret release]; [_font release]; [_typing release]; [_links release]; [_marks release]; [super dealloc]; }
- (NSTextStorage *)textStorage { return _text; } - (NSLayoutManager *)layoutManager { return _container ? _container->_manager : nil; } - (NSTextContainer *)textContainer { return _container; }
- (void)_adoptStorage:(NSTextStorage *)storage {
  if (_text != storage) {
    [_text autorelease];
    _text = [storage retain];
    _selected.location = MIN(_selected.location, storage.length);
    _selected.length = MIN(_selected.length, storage.length - _selected.location);
  }
  [self _later];
}
- (void)setTextContainer:(NSTextContainer *)c { if (c != _container) { if (_container) _container->_view = nil; [_container autorelease]; _container = [c retain]; } if (c) c->_view = self; NSTextStorage *s = c && c->_manager ? c->_manager->_storage : nil; if (s != _text) { [_text autorelease]; _text = [s retain]; } _selected = NSMakeRange(0, 0); [self _later]; }

// ---- To the desktop
- (BOOL)isFlipped { return YES; } - (int)_kind { return [self _draws] ? KIND_VIEW : KIND_TEXTAREA; } - (BOOL)_scrollsItself { return ![self _draws]; } - (BOOL)acceptsFirstResponder { return !_unselectable; }
- (void)_later { if (_number) { _stale = YES; [self setNeedsLayout:YES]; } } - (void)layout { [super layout]; if (_number && _stale) [self _send]; }
- (void)_select { if ([self _draws]) { [self setNeedsDisplay:YES]; return; } NSString *s = [self string]; control_text(self, TEXT_SELECTED, [NSString stringWithFormat:@"%lu %lu", (unsigned long)bytes_to(s, _selected.location), (unsigned long)bytes_to(s, NSMaxRange(_selected))]); }
- (void)_send {
  _stale = NO; if ([self _draws]) { [self _grow]; [self setNeedsDisplay:YES]; return; } NSString *s = [self string]; BOOL whole = [s lengthOfBytesUsingEncoding:NSUTF8StringEncoding] <= MOST_BYTES;
  // Editing a part would lose the rest.
  if (!whole) NSLog(@"A text is too long to be edited; its beginning is shown."); control_set(self, SET_READ_ONLY, _fixed || !whole); control_text(self, TEXT_TEXT, s); [self _select];
}
- (void)_look {
  if ([self _draws]) { [self setNeedsDisplay:YES]; return; } if (!_number) return; NSFont *f = [self font]; CTFontSymbolicTraits t = CTFontGetSymbolicTraits((CTFontRef)f); control_set(self, SET_FONT, t & kCTFontTraitMonoSpace ? 4 : t & kCTFontTraitBold ? 1 : t & kCTFontTraitItalic ? 3 : 0); control_set(self, SET_FONT_SIZE, lround([f pointSize]));
  if (_colour) control_set(self, SET_TEXT_COLOR, argb(_colour)); if (_clear || _back) control_set(self, SET_COLOR, _clear ? 0 : argb(_back)); control_set(self, SET_READ_ONLY, _fixed); control_set(self, SET_STATE, _fixed && _alignment == NSTextAlignmentCenter ? 1 : _fixed && _alignment == NSTextAlignmentRight ? 2 : 3); // 3: long lines go on in the next one
}
- (void)_describe { [super _describe]; [self _look]; [self _send]; }
- (void)_storageChanged:(NSRange)r by:(NSInteger)d {
  if (_mine) return; NSUInteger a = _selected.location, b = NSMaxRange(_selected), end = NSMaxRange(r); a = a >= end ? a + (NSUInteger)d : MIN(a, r.location); b = b >= end ? b + (NSUInteger)d : MIN(b, r.location); if (b < a) b = a; _selected = NSMakeRange(a, b - a); [self _later];
}

// ---- From the desktop
static void tell(NSTextView *v, NSString *n, SEL s) { NSNotification *o = [NSNotification notificationWithName:n object:v]; if ([v->_delegate respondsToSelector:s]) [v->_delegate performSelector:s withObject:o]; [[NSNotificationCenter defaultCenter] postNotification:o]; }
- (BOOL)shouldChangeTextInRange:(NSRange)r replacementString:(NSString *)s {
  if (_fixed) return NO; if (!_editing) { _editing = YES; tell(self, NSTextDidBeginEditingNotification, @selector(textDidBeginEditing:)); } return ![_delegate respondsToSelector:@selector(textView:shouldChangeTextInRange:replacementString:)] || [_delegate textView:self shouldChangeTextInRange:r replacementString:s];
}
- (void)didChangeText { tell(self, NSTextDidChangeNotification, @selector(textDidChange:)); }
- (void)_choose:(NSRange)r { if (NSEqualRanges(r, _selected)) return; _selected = r; tell(self, NSTextViewDidChangeSelectionNotification, @selector(textViewDidChangeSelection:)); }
- (void)_used:(const Event *)e text:(NSString *)t {
  int what = e->v[0]; if (what == ACTION_FOCUS && _window && [_window firstResponder] != self) _window->_first = self; if (_stale) return; // the program has already changed it again
  NSString *old = [self string]; NSRange chosen; NSUInteger from = index_of(t, (NSUInteger)MAX(0, e->v[3])), to = index_of(t, (NSUInteger)MAX(0, e->v[4])); chosen = NSMakeRange(MIN(from, to), MAX(from, to) - MIN(from, to));
  if (what == ACTION_CHANGE && ![t isEqualToString:old]) {
    NSUInteger n = [old length], m = [t length], a = 0, z = 0, least = MIN(n, m); while (a < least && [old characterAtIndex:a] == [t characterAtIndex:a]) a++; while (z < least - a && [old characterAtIndex:n - 1 - z] == [t characterAtIndex:m - 1 - z]) z++;
    // Not through the middle of a character.
    if (a && CFStringIsSurrogateHighCharacter([old characterAtIndex:a - 1])) a--; if (z && CFStringIsSurrogateLowCharacter([old characterAtIndex:n - z])) z--;
    NSRange r = NSMakeRange(a, n - z - a); NSString *s = [t substringWithRange:NSMakeRange(a, m - z - a)]; if (![self shouldChangeTextInRange:r replacementString:s]) { [self _later]; return; }
    _mine = YES; [_text replaceCharactersInRange:r withString:s]; _mine = NO; [self _choose:chosen]; [self didChangeText];
    // The area undoes by itself. The document has to know that there is something to save.
    NSDocument *d = _undo ? [[_window windowController] document] : nil; if ([d isKindOfClass:[NSDocument class]] && ![d isDocumentEdited]) [d updateChangeCount:NSChangeDone]; return;
  }
  if ([t isEqualToString:old]) [self _choose:chosen]; if (what == ACTION_BLUR) [self _finishEditing];
}
- (void)_finishEditing { if (_editing) { _editing = NO; tell(self, NSTextDidEndEditingNotification, @selector(textDidEndEditing:)); } }

// ---- For the program
- (NSString *)string { return _text ? [_text string] : @""; } - (void)setString:(NSString *)s { _selected = NSMakeRange(0, 0); [_text replaceCharactersInRange:NSMakeRange(0, [_text length]) withString:s ? s : @""]; [self _dress]; _selected = NSMakeRange(0, 0); }
// Text in a view that draws itself has no look of its own at first. New characters otherwise take that of the text before.
- (void)_dress {
  NSRange all = NSMakeRange(0, [_text length]); if (!all.length || ![self _draws]) return; NSDictionary *has = [_text attributesAtIndex:0 effectiveRange:NULL], *look = [self typingAttributes];
  for (NSString *k in [NSArray arrayWithObjects:NSFontAttributeName, NSForegroundColorAttributeName, nil]) if (![has objectForKey:k] && [look objectForKey:k]) [_text addAttribute:k value:[look objectForKey:k] range:all];
}
- (void)replaceCharactersInRange:(NSRange)r withString:(NSString *)s { [_text replaceCharactersInRange:r withString:s]; }
- (NSRange)selectedRange { return _selected; } - (void)setSelectedRange:(NSRange)r { NSUInteger n = [_text length]; r.location = MIN(r.location, n); r.length = MIN(r.length, n - r.location); [self _choose:r]; if (_number && !_stale) [self _select]; }
- (void)insertText:(id)s replacementRange:(NSRange)r {
  if (r.location == NSNotFound) r = _selected; NSString *t = [s isKindOfClass:[NSAttributedString class]] ? [s string] : s; if (NSMaxRange(r) > [_text length] || ![self shouldChangeTextInRange:r replacementString:t]) return;
  [self _remember:r length:[t length]];
  // The first character has no neighbour to take its look from.
  const BOOL looks = t == s && [t length] && [self _draws] && (_typing || r.length == [_text length]);
  NSDictionary *look = looks ? [[[self typingAttributes] retain] autorelease] : nil;
  if (t == s) [_text replaceCharactersInRange:r withString:t]; else [_text replaceCharactersInRange:r withAttributedString:s];
  if (looks) [_text setAttributes:look range:NSMakeRange(r.location, [t length])];
  [self setSelectedRange:NSMakeRange(r.location + [t length], 0)]; [self didChangeText]; if (_number) [self _show:_selected.location];
}
- (void)insertText:(id)s { [self insertText:s replacementRange:NSMakeRange(NSNotFound, 0)]; }
// The area shows the place where its selection ends.
- (void)scrollRangeToVisible:(NSRange)r { if ([self _draws]) { [self _show:NSMaxRange(r)]; return; } if (!_number || !_fixed) return; if (_stale) [self _send]; NSUInteger b = bytes_to([self string], NSMaxRange(r)); control_text(self, TEXT_SELECTED, [NSString stringWithFormat:@"%lu %lu", (unsigned long)b, (unsigned long)b]); }
- (void)selectAll:(id)s { [self setSelectedRange:NSMakeRange(0, [_text length])]; } - (void)copy:(id)s { if (!_selected.length) return; NSPasteboard *p = [NSPasteboard generalPasteboard]; [p clearContents]; [p setString:[[self string] substringWithRange:_selected] forType:NSPasteboardTypeString]; }
- (void)delete:(id)s { if (_selected.length) [self insertText:@""]; } - (void)cut:(id)s { if (_fixed) return; [self copy:s]; [self delete:s]; } - (void)paste:(id)s { NSString *t = [[NSPasteboard generalPasteboard] stringForType:NSPasteboardTypeString]; if (t) [self insertText:t]; }
- (void)sizeToFit { if ([[self superview] isKindOfClass:[NSClipView class]]) return; NSSize s = [[self layoutManager] usedRectForTextContainer:_container].size; [self setFrameSize:NSMakeSize(_broad ? fmin(_most.width, fmax(_least.width, s.width)) : _frame.size.width, _tall ? fmin(_most.height, fmax(_least.height, s.height + 2 * _inset.height)) : _frame.size.height)]; }
- (void)setFrameSize:(NSSize)s { [super setFrameSize:s]; if (_container && _container->_wide) _container->_size.width = s.width - 2 * _inset.width; }

VALUE(id, delegate, setDelegate, _delegate) - (BOOL)isEditable { return !_fixed; } - (void)setEditable:(BOOL)y { _fixed = !y; if (y) _unselectable = NO; [self _look]; } - (BOOL)isSelectable { return !_unselectable; } - (void)setSelectable:(BOOL)y { _unselectable = !y; if (!y) { _fixed = YES; [self _look]; } }
VALUE(BOOL, isRichText, setRichText, _rich) VALUE(BOOL, isFieldEditor, setFieldEditor, _field) VALUE(BOOL, importsGraphics, setImportsGraphics, _pictures) VALUE(BOOL, usesFontPanel, setUsesFontPanel, _panel) VALUE(BOOL, isVerticallyResizable, setVerticallyResizable, _tall) VALUE(BOOL, isHorizontallyResizable, setHorizontallyResizable, _broad) VALUE(NSSize, minSize, setMinSize, _least) VALUE(NSSize, maxSize, setMaxSize, _most) VALUE(NSSize, textContainerInset, setTextContainerInset, _inset)
- (BOOL)drawsBackground { return !_clear; } - (void)setDrawsBackground:(BOOL)y { _clear = !y; [self _look]; } - (NSColor *)backgroundColor { return _back ? _back : [NSColor textBackgroundColor]; } - (void)setBackgroundColor:(NSColor *)c { [_back autorelease]; _back = [c copy]; [self _look]; } - (NSColor *)textColor { return _colour ? _colour : [NSColor textColor]; } - (void)setTextColor:(NSColor *)c { [_colour autorelease]; _colour = [c copy];
  if (_typing) { NSMutableDictionary *t = [[_typing mutableCopy] autorelease]; [t setObject:[self textColor] forKey:NSForegroundColorAttributeName]; [self setTypingAttributes:t]; }
  if ([self _draws]) [_text setForegroundColor:[self textColor]]; [self _look];
}
- (NSFont *)font { NSFont *f = _font ? _font : [_text font]; return f ? f : [NSFont userFontOfSize:0]; } - (void)setFont:(NSFont *)f { [_font autorelease]; _font = [f retain]; [_text setFont:f]; [self _look]; } - (NSTextAlignment)alignment { return _alignment; } - (void)setAlignment:(NSTextAlignment)a { _alignment = a; [self _look]; }
- (NSDictionary *)typingAttributes { return _typing ? _typing : [NSDictionary dictionaryWithObjectsAndKeys:[self font], NSFontAttributeName, [self textColor], NSForegroundColorAttributeName, nil]; } - (void)setTypingAttributes:(NSDictionary *)d { [_typing autorelease]; _typing = [d copy]; }
- (NSDictionary *)linkTextAttributes { return _links ? _links : [NSDictionary dictionaryWithObjectsAndKeys:[NSColor linkColor], NSForegroundColorAttributeName, [NSNumber numberWithInt:NSUnderlineStyleSingle], NSUnderlineStyleAttributeName, [NSCursor pointingHandCursor], NSCursorAttributeName, nil]; } - (void)setLinkTextAttributes:(NSDictionary *)d { [_links autorelease]; _links = [d copy]; } - (NSDictionary *)selectedTextAttributes { return _marks ? _marks : [NSDictionary dictionary]; } - (void)setSelectedTextAttributes:(NSDictionary *)d { [_marks autorelease]; _marks = [d copy]; } OBJECT(NSColor *, insertionPointColor, setInsertionPointColor, _caret, copy)
VALUE(BOOL, allowsUndo, setAllowsUndo, _undo) VALUE(BOOL, usesFindBar, setUsesFindBar, _bar) VALUE(BOOL, usesFindPanel, setUsesFindPanel, _finds) VALUE(BOOL, incrementalSearchingEnabled, setIncrementalSearchingEnabled, _searches) VALUE(BOOL, displaysLinkToolTips, setDisplaysLinkToolTips, _tips) VALUE(BOOL, isAutomaticQuoteSubstitutionEnabled, setAutomaticQuoteSubstitutionEnabled, _quotes) VALUE(BOOL, isAutomaticDashSubstitutionEnabled, setAutomaticDashSubstitutionEnabled, _dashes)
VALUE(BOOL, isAutomaticTextReplacementEnabled, setAutomaticTextReplacementEnabled, _replaces) VALUE(BOOL, isAutomaticSpellingCorrectionEnabled, setAutomaticSpellingCorrectionEnabled, _corrects) VALUE(BOOL, isAutomaticLinkDetectionEnabled, setAutomaticLinkDetectionEnabled, _detects) VALUE(BOOL, isAutomaticDataDetectionEnabled, setAutomaticDataDetectionEnabled, _data) VALUE(BOOL, isContinuousSpellCheckingEnabled, setContinuousSpellCheckingEnabled, _spells) VALUE(BOOL, isGrammarCheckingEnabled, setGrammarCheckingEnabled, _grammar)
@end
