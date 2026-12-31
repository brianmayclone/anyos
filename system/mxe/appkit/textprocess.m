// What a text tells about its changes, for programs that colour it while the
// user types. Changes between beginEditing and endEditing are told together.
#import "textsystem.h"
#import "textedit.h"
NAMED(NSTextStorageWillProcessEditingNotification, "NSTextStorageWillProcessEditingNotification") NAMED(NSTextStorageDidProcessEditingNotification, "NSTextStorageDidProcessEditingNotification")

PRIVATE @interface MXEEdits : NSObject { @public NSInteger depth, delta; NSUInteger mask; NSRange range; BOOL telling; }
@end
@implementation MXEEdits
@end
static MXEEdits *edits_of(NSTextStorage *s) {
  static char key;
  MXEEdits *e = objc_getAssociatedObject(s, &key);
  if (!e) {
    e = [[[MXEEdits alloc] init] autorelease];
    e->range = NSMakeRange(NSNotFound, 0);
    objc_setAssociatedObject(s, &key, e, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
  }
  return e;
}

@implementation NSTextStorage (NSEditing)
- (NSUInteger)editedMask { return edits_of(self)->mask; }
- (NSRange)editedRange { return edits_of(self)->range; }
- (NSInteger)changeInLength { return edits_of(self)->delta; }
- (void)beginEditing { edits_of(self)->depth++; }
- (void)endEditing {
  MXEEdits *e = edits_of(self);
  if (e->depth > 0 && --e->depth == 0 && e->mask) [self processEditing];
}
// The range is in the text before this change, which already has the others.
- (void)_edited:(NSUInteger)mask range:(NSRange)r by:(NSInteger)d {
  MXEEdits *e = edits_of(self);
  if (e->mask) r = NSUnionRange(e->range, r);
  r.length += (NSUInteger)d;
  e->range = r;
  e->delta += d;
  e->mask |= mask;
  // Who colours the text when told about a change is not told about the colours.
  if (!e->depth && !e->telling) [self processEditing];
}
- (void)_tell:(NSString *)name old:(SEL)old now:(SEL)now {
  MXEEdits *e = edits_of(self);
  NSNotification *n = [NSNotification notificationWithName:name object:self];
  id d = [self delegate];
  if ([d respondsToSelector:now]) ((void (*)(id, SEL, id, NSUInteger, NSRange, NSInteger))objc_msgSend)(d, now, self, e->mask, e->range, e->delta);
  if ([d respondsToSelector:old]) [d performSelector:old withObject:n];
  [[NSNotificationCenter defaultCenter] postNotification:n];
}
- (void)processEditing {
  MXEEdits *e = [[edits_of(self) retain] autorelease];
  if (e->telling) return;
  e->telling = YES;
  @try {
    [self _tell:NSTextStorageWillProcessEditingNotification old:@selector(textStorageWillProcessEditing:) now:@selector(textStorage:willProcessEditing:range:changeInLength:)];
    [self fixAttributesInRange:e->range];
    [self _tell:NSTextStorageDidProcessEditingNotification old:@selector(textStorageDidProcessEditing:) now:@selector(textStorage:didProcessEditing:range:changeInLength:)];
  } @finally {
    e->telling = NO;
    e->mask = 0; e->delta = 0; e->range = NSMakeRange(NSNotFound, 0);
  }
}
// CoreText finds a font for each letter when it draws, so nothing needs repair.
- (BOOL)fixesAttributesLazily { return NO; }
- (void)fixAttributesInRange:(NSRange)r { }
- (void)invalidateAttributesInRange:(NSRange)r { }
- (void)ensureAttributesAreFixedInRange:(NSRange)r { }
@end

// Programs derive from it for text views of their own. Lines are laid out by CoreText.
@implementation NSTypesetter
+ (id)sharedSystemTypesetter { return [NSATSTypesetter sharedTypesetter]; }
// Glyph locations count from the top of the line. The typesetter reports
// the distance from the bottom of its used area, excluding interline space.
- (CGFloat)baselineOffsetInLayoutManager:(NSLayoutManager *)manager glyphIndex:(NSUInteger)i {
  if (i >= manager.numberOfGlyphs) return 0;
  NSRect used = [manager lineFragmentUsedRectForGlyphAtIndex:i effectiveRange:NULL];
  return MAX(0, used.size.height - [manager locationForGlyphAtIndex:i].y);
}
// What a control character does to the line.
- (NSUInteger)actionForControlCharacterAtIndex:(NSUInteger)i {
  enum { LEFT_OUT = 1 << 0, SPACE = 1 << 1, TAB = 1 << 2, LINE = 1 << 3, PARAGRAPH = 1 << 4, PAGE = 1 << 5 };
  NSString *s = [_text string];
  const unichar c = i < [s length] ? [s characterAtIndex:i] : 0;
  return c == '\t' ? TAB : c == 0x2028 ? LINE : c == '\n' || c == '\r' || c == 0x2029 ? PARAGRAPH : c == '\f' ? PAGE : LEFT_OUT;
}
- (NSAttributedString *)attributedString { return _text; }
- (void)setAttributedString:(NSAttributedString *)s { [s retain]; [_text release]; _text = s; }
- (void)dealloc { [_text release]; [super dealloc]; }
@end
@implementation NSATSTypesetter
+ (NSATSTypesetter *)sharedTypesetter { static NSATSTypesetter *t; if (!t) t = [[NSATSTypesetter alloc] init]; return t; }
@end
@implementation NSLayoutManager (NSTypesetters)
static char typesetter_key;
- (NSTypesetter *)typesetter { return objc_getAssociatedObject(self, &typesetter_key) ?: [NSTypesetter sharedSystemTypesetter]; }
- (void)setTypesetter:(NSTypesetter *)t { objc_setAssociatedObject(self, &typesetter_key, t, OBJC_ASSOCIATION_RETAIN_NONATOMIC); [self _forget]; }
@end

// ---- Parts of a text view
static NSRange within(NSRange r, NSUInteger n) { r.location = MIN(r.location, n); r.length = MIN(r.length, n - r.location); return r; }
@implementation NSTextView (NSParts)
- (NSAttributedString *)attributedSubstringFromRange:(NSRange)r {
  r = within(r, [[self textStorage] length]);
  return r.length ? [[self textStorage] attributedSubstringFromRange:r] : nil;
}
- (void)_part:(NSRange)r name:(NSString *)k value:(id)v {
  r = within(r, [[self textStorage] length]);
  if (!r.length) return;
  if (v) [[self textStorage] addAttribute:k value:v range:r]; else [[self textStorage] removeAttribute:k range:r];
}
- (void)setTextColor:(NSColor *)c range:(NSRange)r { [self _part:r name:NSForegroundColorAttributeName value:c]; }
- (void)setFont:(NSFont *)f range:(NSRange)r { [self _part:r name:NSFontAttributeName value:f]; }
- (BOOL)allowsDocumentBackgroundColorChange { return NO; }
- (void)setAllowsDocumentBackgroundColorChange:(BOOL)y { }
- (void)showFindIndicatorForRange:(NSRange)r { [self scrollRangeToVisible:r]; }

// ---- Completion: the words come from the delegate.
enum { RETURN_ENDS = 0x10 }; // NSReturnTextMovement
- (NSRange)rangeForUserCompletion {
  const NSRange r = [self selectedRange];
  NSCharacterSet *in_words = [NSCharacterSet alphanumericCharacterSet];
  NSUInteger i = r.location;
  while (i && [in_words characterIsMember:[[self string] characterAtIndex:i - 1]]) i--;
  return i < r.location ? NSMakeRange(i, r.location - i) : NSMakeRange(NSNotFound, 0);
}
- (NSArray *)completionsForPartialWordRange:(NSRange)r indexOfSelectedItem:(NSInteger *)i {
  id d = [self delegate];
  SEL s = @selector(textView:completions:forPartialWordRange:indexOfSelectedItem:);
  return [d respondsToSelector:s] ? ((id (*)(id, SEL, id, id, NSRange, NSInteger *))objc_msgSend)(d, s, self, [NSArray array], r, i) : nil;
}
- (void)insertCompletion:(NSString *)word forPartialWordRange:(NSRange)r movement:(NSInteger)m isFinal:(BOOL)y {
  if (y) [self insertText:word replacementRange:r];
}
- (void)_complete:(NSMenuItem *)i {
  [self insertCompletion:[i title] forPartialWordRange:[[i representedObject] rangeValue] movement:RETURN_ENDS isFinal:YES];
}
- (void)complete:(id)sender {
  const NSRange r = [self rangeForUserCompletion];
  if (r.location == NSNotFound || ![self isEditable]) return;
  NSInteger chosen = 0;
  NSArray *words = [self completionsForPartialWordRange:r indexOfSelectedItem:&chosen];
  if (![words count]) { NSBeep(); return; }
  if ([words count] == 1) { [self insertCompletion:[words objectAtIndex:0] forPartialWordRange:r movement:RETURN_ENDS isFinal:YES]; return; }
  NSMenu *m = [[[NSMenu alloc] initWithTitle:@""] autorelease];
  for (NSString *w in words) {
    NSMenuItem *i = [m addItemWithTitle:w action:@selector(_complete:) keyEquivalent:@""];
    [i setTarget:self];
    [i setRepresentedObject:[NSValue valueWithRange:r]];
  }
  const NSRect at = [self _caretAt:r.location];
  [m popUpMenuPositioningItem:nil atLocation:NSMakePoint(at.origin.x, NSMaxY(at)) inView:self];
}
@end
