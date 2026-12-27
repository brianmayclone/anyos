// What an input method asks a text view, and pieces of its drawing and dragging.
// The keyboard of the desktop sends finished characters, so no text stays marked.
#import "view.h"

static char marked_look, usual_paragraph;
@implementation NSTextView (NSTextInputClient)
- (NSDictionary *)markedTextAttributes {
  NSDictionary *d = objc_getAssociatedObject(self, &marked_look);
  return d ? d : [NSDictionary dictionaryWithObject:[NSNumber numberWithInt:NSUnderlineStyleSingle] forKey:NSUnderlineStyleAttributeName];
}
- (void)setMarkedTextAttributes:(NSDictionary *)d { objc_setAssociatedObject(self, &marked_look, d, OBJC_ASSOCIATION_COPY); }
- (NSArray *)validAttributesForMarkedText { return [NSArray array]; }
- (BOOL)hasMarkedText { return NO; }
- (NSRange)markedRange { return NSMakeRange(NSNotFound, 0); }
- (void)unmarkText { }
- (void)setMarkedText:(id)t selectedRange:(NSRange)s { [self setMarkedText:t selectedRange:s replacementRange:NSMakeRange(NSNotFound, 0)]; }
- (void)setMarkedText:(id)t selectedRange:(NSRange)s replacementRange:(NSRange)r { [self insertText:t replacementRange:r]; }
- (NSPoint)textContainerOrigin { const NSSize s = [self textContainerInset]; return NSMakePoint(s.width, s.height); }
// ---- Places. Points of these two are on the screen.
- (NSUInteger)characterIndexForPoint:(NSPoint)p { return [self characterIndexForInsertionAtPoint:[self convertPoint:[[self window] convertPointFromScreen:p] fromView:nil]]; }
- (NSRect)firstRectForCharacterRange:(NSRange)r actualRange:(NSRange *)found {
  NSLayoutManager *m = [self layoutManager];
  const NSRange glyphs = [m glyphRangeForCharacterRange:r actualCharacterRange:NULL];
  NSRect at = [m boundingRectForGlyphRange:glyphs inTextContainer:[self textContainer]];
  const NSPoint o = [self textContainerOrigin];
  if (found) *found = r;
  return [[self window] convertRectToScreen:[self convertRect:NSOffsetRect(at, o.x, o.y) toView:nil]];
}
- (NSRect)firstRectForCharacterRange:(NSRange)r { return [self firstRectForCharacterRange:r actualRange:NULL]; }
- (NSUInteger)characterIndexForInsertionAtPoint:(NSPoint)p {
  const NSPoint o = [self textContainerOrigin];
  CGFloat part = 0;
  const NSUInteger n = [[self string] length];
  if (!n) return 0;
  const NSUInteger i = [[self layoutManager] characterIndexForPoint:NSMakePoint(p.x - o.x, p.y - o.y) inTextContainer:[self textContainer] fractionOfDistanceBetweenInsertionPoints:&part];
  return MIN(n, i + (part > .5));
}
- (BOOL)shouldDrawInsertionPoint { return [self isEditable] && [[self window] firstResponder] == self && ![self selectedRange].length; }
- (void)drawViewBackgroundInRect:(NSRect)r { if ([self drawsBackground]) { [[self backgroundColor] setFill]; NSRectFill(r); } }
- (NSParagraphStyle *)defaultParagraphStyle { return objc_getAssociatedObject(self, &usual_paragraph); }
- (void)setDefaultParagraphStyle:(NSParagraphStyle *)s { objc_setAssociatedObject(self, &usual_paragraph, s, OBJC_ASSOCIATION_COPY); }
// ---- Moving by pages, where a scroll view shows the text.
- (void)_page:(int)by {
  NSScrollView *s = [self enclosingScrollView];
  NSRect v = [[s contentView] bounds];
  if (!s) return;
  v.origin.y = fmax(0, fmin([self frame].size.height - v.size.height, v.origin.y + by * v.size.height));
  [[s contentView] scrollToPoint:v.origin]; [s reflectScrolledClipView:[s contentView]];
}
- (void)pageDown:(id)s { [self _page:1]; }
- (void)pageUp:(id)s { [self _page:-1]; }
- (void)changeFont:(id)s {
  if ([self isEditable] && [s respondsToSelector:@selector(convertFont:)] && [self font]) [self setFont:[s convertFont:[self font]]];
}
// ---- The clipboard and services
- (id)validRequestorForSendType:(NSString *)out returnType:(NSString *)in {
  const BOOL gives = !out || ([out isEqual:NSPasteboardTypeString] && [self selectedRange].length), takes = !in || ([in isEqual:NSPasteboardTypeString] && [self isEditable]);
  return gives && takes ? self : [super validRequestorForSendType:out returnType:in];
}
- (BOOL)writeSelectionToPasteboard:(NSPasteboard *)p types:(NSArray *)t {
  if (![t containsObject:NSPasteboardTypeString] || ![self selectedRange].length) return NO;
  [p clearContents];
  return [p setString:[[self string] substringWithRange:[self selectedRange]] forType:NSPasteboardTypeString];
}
- (BOOL)readSelectionFromPasteboard:(NSPasteboard *)p {
  NSString *s = [p stringForType:NSPasteboardTypeString];
  if (!s || ![self isEditable]) return NO;
  [self insertText:s];
  return YES;
}
- (BOOL)dragSelectionWithEvent:(NSEvent *)e offset:(NSSize)o slideBack:(BOOL)y { return NO; }
@end

// The next responder may know what to do with a kind of data.
@implementation NSResponder (NSServiceRequests)
- (id)validRequestorForSendType:(NSString *)out returnType:(NSString *)in { return [[self nextResponder] validRequestorForSendType:out returnType:in]; }
@end

@implementation NSAttributedString (NSWords)
// Where a word starts, as for a jump with the option key.
- (NSUInteger)nextWordFromIndex:(NSUInteger)i forward:(BOOL)on {
  NSString *s = [self string];
  NSCharacterSet *in = [NSCharacterSet alphanumericCharacterSet];
  const NSUInteger n = [s length];
  if (i > n) [NSException raise:NSRangeException format:@"character %lu of %lu", (unsigned long)i, (unsigned long)n];
  if (on) {
    while (i < n && [in characterIsMember:[s characterAtIndex:i]]) i++;
    while (i < n && ![in characterIsMember:[s characterAtIndex:i]]) i++;
  } else {
    while (i && ![in characterIsMember:[s characterAtIndex:i - 1]]) i--;
    while (i && [in characterIsMember:[s characterAtIndex:i - 1]]) i--;
  }
  return i;
}
@end
