// Text views that a program draws itself. The text area of the desktop cannot
// show them, so keys, mouse, caret, selection and size are handled here.
// Everything starts from the lines of NSLayoutManager.
#import "view.h"
#import "textedit.h"

@implementation MXETextState
- (void)dealloc { [typing release]; [super dealloc]; }
@end
// One change that undo takes back. Typing on makes it longer.
@interface MXETextEdit : NSObject { @public NSRange now; NSAttributedString *old; }
@end
@implementation MXETextEdit
- (void)dealloc { [old release]; [super dealloc]; }
@end

static char state_key;
static MXETextState *state_of(NSTextView *v) {
  MXETextState *s = objc_getAssociatedObject(v, &state_key);
  if (!s) {
    s = [[[MXETextState alloc] init] autorelease];
    s->goal = -1;
    objc_setAssociatedObject(v, &state_key, s, OBJC_ASSOCIATION_RETAIN);
  }
  return s;
}
// The end of the selection that moves. The other one is where it began.
static NSUInteger head_of(NSTextView *v) {
  MXETextState *s = state_of(v);
  const NSRange r = [v selectedRange];
  if (MIN(s->anchor, s->head) != r.location || MAX(s->anchor, s->head) != NSMaxRange(r)) { s->anchor = r.location; s->head = NSMaxRange(r); s->goal = -1; }
  return s->head;
}
static NSUInteger beside(NSString *s, NSUInteger i, BOOL on) {
  if (on ? i >= [s length] : !i) return i;
  const NSRange r = [s rangeOfComposedCharacterSequenceAtIndex:on ? i : i - 1];
  return on ? NSMaxRange(r) : r.location;
}
static BOOL ends_line(unichar c) { return c == '\n' || c == '\r' || c == 0x2028 || c == 0x2029; }

@implementation NSTextView (MXECanvas)
- (BOOL)_draws { return own(self, @selector(drawRect:), [NSTextView class]); }

// ---- Places
- (NSRect)_caretAt:(NSUInteger)i {
  NSLayoutManager *m = [self layoutManager];
  const NSPoint o = [self textContainerOrigin];
  const NSRect last = [m extraLineFragmentRect];
  NSRect r = NSZeroRect;
  NSUInteger n = 0;
  if (i >= [[self string] length] && last.size.height > 0) r = NSMakeRect([[self textContainer] lineFragmentPadding], last.origin.y, 0, last.size.height);
  else {
    const NSRect *all = [m rectArrayForCharacterRange:NSMakeRange(i, 0) withinSelectedCharacterRange:NSMakeRange(i, 0) inTextContainer:[self textContainer] rectCount:&n];
    if (n) r = all[0];
  }
  r.size.width = 1;
  return NSOffsetRect(r, o.x, o.y);
}
- (NSRange)_lineAt:(NSUInteger)i {
  NSString *s = [self string];
  const NSUInteger n = [s length];
  NSRange r = NSMakeRange(n, 0);
  if (!n || (i >= n && ends_line([s characterAtIndex:n - 1]))) return r;
  [[self layoutManager] lineFragmentRectForGlyphAtIndex:MIN(i, n - 1) effectiveRange:&r];
  while (r.length && ends_line([s characterAtIndex:NSMaxRange(r) - 1])) r.length--;
  return r;
}
- (NSRange)_paragraphAt:(NSUInteger)i {
  NSUInteger from, end;
  [[self string] getParagraphStart:&from end:NULL contentsEnd:&end forRange:NSMakeRange(MIN(i, [[self string] length]), 0)];
  return NSMakeRange(from, end - from);
}
// What a double or triple click takes together.
- (NSRange)selectionRangeForProposedRange:(NSRange)r granularity:(NSUInteger)unit {
  NSString *s = [self string];
  const NSUInteger n = [s length];
  r.location = MIN(r.location, n); r.length = MIN(r.length, n - r.location);
  if (!unit || !n) return r;
  if (unit == 2) return [s paragraphRangeForRange:r];
  NSCharacterSet *letters = [NSCharacterSet alphanumericCharacterSet];
#define IN(i) ([letters characterIsMember:[s characterAtIndex:i]] || [s characterAtIndex:i] == '_')
  NSUInteger a = MIN(r.location, n - 1), b = MAX(NSMaxRange(r), a + 1);
  if (r.location == n && ends_line([s characterAtIndex:n - 1])) return r;
  if (IN(a)) while (a && IN(a - 1)) a--; else a = [s rangeOfComposedCharacterSequenceAtIndex:a].location;
  if (IN(b - 1)) while (b < n && IN(b)) b++; else b = NSMaxRange([s rangeOfComposedCharacterSequenceAtIndex:b - 1]);
#undef IN
  return NSMakeRange(a, b - a);
}

// ---- Size. A document grows with its text and is never smaller than its scroll view.
- (void)_grow {
  NSView *clip = [self superview];
  if (![self _draws] || ![clip isKindOfClass:[NSClipView class]]) return;
  NSTextContainer *c = [self textContainer];
  NSLayoutManager *m = [self layoutManager];
  const NSSize room = [clip bounds].size, inset = [self textContainerInset], least = [self minSize], most = [self maxSize];
  NSSize size = [self frame].size;
  if ([c widthTracksTextView]) size.width = room.width;
  else if ([self isHorizontallyResizable]) size.width = fmin(most.width, fmax(fmax(least.width, room.width), [m usedRectForTextContainer:c].size.width + 2 * inset.width));
  if (size.width != [self frame].size.width) [self setFrameSize:size];
  if (![self isVerticallyResizable]) return;
  const NSUInteger n = [[self string] length];
  const NSRect last = [m extraLineFragmentRect];
  const CGFloat bottom = last.size.height > 0 ? NSMaxY(last) : n ? NSMaxY([m lineFragmentRectForGlyphAtIndex:n - 1 effectiveRange:NULL]) : 0;
  size.height = fmin(most.height, fmax(fmax(least.height, room.height), ceil(bottom + 2 * inset.height)));
  if (size.height != [self frame].size.height) [self setFrameSize:size];
}
- (void)_scrolled {
  [super _scrolled];
  if (![self _draws]) return;
  const NSSize room = [[self superview] bounds].size, now = [self frame].size;
  if (now.height < room.height || now.width < room.width || ([[self textContainer] widthTracksTextView] && now.width != room.width)) { [self _later]; }
}
- (void)_show:(NSUInteger)i {
  if (![self _draws]) return;
  [self _grow];
  NSRect r = [self _caretAt:i];
  r.size.width += 4;
  [self scrollRectToVisible:NSIntersectionRect(r, [self bounds])];
}

// ---- Drawing. A subclass calls this one for the text and adds its own.
- (void)drawRect:(NSRect)dirty {
  const NSRect area = NSIntersectionRect([self bounds], dirty);
  if (NSIsEmptyRect(area)) return;
  [NSGraphicsContext saveGraphicsState];
  NSRectClip(area);
  [self drawViewBackgroundInRect:area];
  NSLayoutManager *m = [self layoutManager];
  const NSPoint o = [self textContainerOrigin];
  const NSRange seen = [m glyphRangeForBoundingRect:NSOffsetRect(area, -o.x, -o.y) inTextContainer:[self textContainer]];
  if (seen.length) [m drawBackgroundForGlyphRange:seen atPoint:o];
  const NSRange chosen = NSIntersectionRange([self selectedRange], seen);
  const BOOL first = [[self window] firstResponder] == self;
  if (chosen.length) {
    NSColor *c = [[self selectedTextAttributes] objectForKey:NSBackgroundColorAttributeName];
    NSUInteger n = 0;
    const NSRect *all = [m rectArrayForCharacterRange:chosen withinSelectedCharacterRange:chosen inTextContainer:[self textContainer] rectCount:&n];
    [first ? c ? c : [NSColor selectedTextBackgroundColor] : [NSColor unemphasizedSelectedTextBackgroundColor] setFill];
    for (NSUInteger i = 0; i < n; i++) NSRectFillUsingOperation(NSOffsetRect(all[i], o.x, o.y), NSCompositingOperationSourceOver);
  }
  if (seen.length) [m drawGlyphsForGlyphRange:seen atPoint:o];
  if ([self shouldDrawInsertionPoint]) {
    NSColor *c = [self insertionPointColor];
    [self drawInsertionPointInRect:[self _caretAt:[self selectedRange].location] color:c ? c : [self textColor] turnedOn:YES];
  }
  [NSGraphicsContext restoreGraphicsState];
}
- (void)drawInsertionPointInRect:(NSRect)r color:(NSColor *)c turnedOn:(BOOL)on {
  if (!on) { [self setNeedsDisplayInRect:r]; return; }
  [c setFill];
  NSRectFill(r);
}
- (void)updateInsertionPointStateAndRestartTimer:(BOOL)y { if ([self _draws]) [self setNeedsDisplay:YES]; }
- (BOOL)becomeFirstResponder { if (![super becomeFirstResponder]) return NO; if ([self _draws]) [self setNeedsDisplay:YES]; return YES; }
- (BOOL)resignFirstResponder {
  if (![super resignFirstResponder]) return NO;
  if ([self _draws]) { state_of(self)->pressed = NO; [self _finishEditing]; [self setNeedsDisplay:YES]; }
  return YES;
}

// ---- Moving. A new place selects nothing, or it extends the selection.
- (NSRange)_agreed:(NSRange)r {
  id d = [self delegate];
  SEL s = @selector(textView:willChangeSelectionFromCharacterRange:toCharacterRange:);
  SEL many = @selector(textView:willChangeSelectionFromCharacterRanges:toCharacterRanges:);
  if (NSEqualRanges(r, [self selectedRange])) return r;
  if ([d respondsToSelector:many]) {
    NSArray *a = ((id (*)(id, SEL, id, id, id))objc_msgSend)(d, many, self, @[[NSValue valueWithRange:[self selectedRange]]], @[[NSValue valueWithRange:r]]);
    return [a count] ? [[a objectAtIndex:0] rangeValue] : r;
  }
  if (![d respondsToSelector:s]) return r;
  return ((NSRange (*)(id, SEL, id, NSRange, NSRange))objc_msgSend)(d, s, self, [self selectedRange], r);
}
- (void)_go:(NSUInteger)to extend:(BOOL)extend {
  if (![self isSelectable]) return;
  head_of(self);
  MXETextState *s = state_of(self);
  s->head = MIN(to, [[self string] length]);
  if (!extend) s->anchor = s->head;
  [s->typing release]; s->typing = nil;
  [self setSelectedRange:[self _agreed:NSMakeRange(MIN(s->anchor, s->head), MAX(s->anchor, s->head) - MIN(s->anchor, s->head))]];
  [self _show:s->head];
}
// Up and down keep the distance from the left edge that they started with.
- (void)_line:(CGFloat)by extend:(BOOL)extend {
  const NSUInteger i = head_of(self), n = [[self string] length];
  const NSRect r = [self _caretAt:!extend && [self selectedRange].length ? by < 0 ? [self selectedRange].location : NSMaxRange([self selectedRange]) : i];
  MXETextState *s = state_of(self);
  const CGFloat goal = s->goal < 0 ? r.origin.x : s->goal, y = by < 0 ? NSMinY(r) + by : NSMaxY(r) + by;
  const NSUInteger to = y < [self _caretAt:0].origin.y ? 0 : y >= NSMaxY([self _caretAt:n]) ? n : [self characterIndexForInsertionAtPoint:NSMakePoint(goal, y)];
  [self _go:to extend:extend];
  s->goal = goal;
}
- (void)_side:(BOOL)on extend:(BOOL)extend {
  const NSUInteger i = head_of(self);
  const NSRange r = [self selectedRange];
  state_of(self)->goal = -1;
  [self _go:r.length && !extend ? on ? NSMaxRange(r) : r.location : beside([self string], i, on) extend:extend];
}
- (NSUInteger)_word:(NSUInteger)i forward:(BOOL)on {
  NSString *s = [self string];
  NSCharacterSet *in = [NSCharacterSet alphanumericCharacterSet];
  const NSUInteger n = [s length];
  if (on) {
    while (i < n && ![in characterIsMember:[s characterAtIndex:i]]) i++;
    while (i < n && [in characterIsMember:[s characterAtIndex:i]]) i++;
    return i;
  }
  while (i && ![in characterIsMember:[s characterAtIndex:i - 1]]) i--;
  while (i && [in characterIsMember:[s characterAtIndex:i - 1]]) i--;
  return i;
}
- (void)_top:(CGFloat)y {
  NSScrollView *s = [self enclosingScrollView];
  NSClipView *c = [s contentView];
  if (!s) return;
  [c scrollToPoint:NSMakePoint([c bounds].origin.x, y)];
  [s reflectScrolledClipView:c];
}
// The text area of the desktop has its own caret, there only the place moves.
- (void)_page:(int)by extend:(BOOL)extend {
  const NSRect r = [self visibleRect];
  if ([self _draws]) [self _line:by * fmax(1, r.size.height - 20) extend:extend];
  else [self _top:r.origin.y + by * r.size.height];
}
#define MOVE(name, place) \
  - (void)name:(id)s { const NSUInteger i = head_of(self); state_of(self)->goal = -1; [self _go:(place) extend:NO]; } \
  - (void)name##AndModifySelection:(id)s { const NSUInteger i = head_of(self); state_of(self)->goal = -1; [self _go:(place) extend:YES]; }
#define STEP(name, call) - (void)name:(id)s { const BOOL more = NO; call; } - (void)name##AndModifySelection:(id)s { const BOOL more = YES; call; }
STEP(moveLeft, [self _side:NO extend:more]) STEP(moveRight, [self _side:YES extend:more])
STEP(moveBackward, [self _side:NO extend:more]) STEP(moveForward, [self _side:YES extend:more])
STEP(moveUp, [self _line:-1 extend:more]) STEP(moveDown, [self _line:1 extend:more])
STEP(pageUp, [self _page:-1 extend:more]) STEP(pageDown, [self _page:1 extend:more])
MOVE(moveWordLeft, [self _word:i forward:NO]) MOVE(moveWordRight, [self _word:i forward:YES])
MOVE(moveWordBackward, [self _word:i forward:NO]) MOVE(moveWordForward, [self _word:i forward:YES])
MOVE(moveToBeginningOfLine, [self _lineAt:i].location) MOVE(moveToEndOfLine, NSMaxRange([self _lineAt:i]))
MOVE(moveToLeftEndOfLine, [self _lineAt:i].location) MOVE(moveToRightEndOfLine, NSMaxRange([self _lineAt:i]))
MOVE(moveToBeginningOfParagraph, [self _paragraphAt:i].location) MOVE(moveToEndOfParagraph, NSMaxRange([self _paragraphAt:i]))
MOVE(moveToBeginningOfDocument, i * 0) MOVE(moveToEndOfDocument, i * 0 + [[self string] length])
- (void)scrollToBeginningOfDocument:(id)s { [self _top:0]; }
- (void)scrollToEndOfDocument:(id)s { [self _top:[self frame].size.height]; }
- (void)scrollPageUp:(id)s { [self _top:[self visibleRect].origin.y - [self visibleRect].size.height + 20]; }
- (void)scrollPageDown:(id)s { [self _top:[self visibleRect].origin.y + [self visibleRect].size.height - 20]; }
- (void)centerSelectionInVisibleArea:(id)s { [self _top:NSMidY([self _caretAt:head_of(self)]) - [self visibleRect].size.height / 2]; }
- (void)selectWord:(id)s { [self setSelectedRange:[self selectionRangeForProposedRange:[self selectedRange] granularity:1]]; }
- (void)selectLine:(id)s { [self setSelectedRange:[self _lineAt:[self selectedRange].location]]; }
- (void)selectParagraph:(id)s { [self setSelectedRange:[[self string] paragraphRangeForRange:[self selectedRange]]]; }

// ---- Changing
- (void)_deleteTo:(NSUInteger)i keep:(BOOL)keep {
  NSRange r = [self selectedRange];
  if (![self isEditable]) return;
  if (!r.length) r = NSMakeRange(MIN(i, r.location), i < r.location ? r.location - i : i - r.location);
  if (!r.length) return;
  if (keep) [self _cutAway:[[self string] substringWithRange:r]];
  [self insertText:@"" replacementRange:r];
}
#define DELETE(name, kept, place) - (void)name:(id)s { const NSUInteger i = [self selectedRange].location; [self _deleteTo:(place) keep:kept]; }
DELETE(deleteBackward, NO, beside([self string], i, NO)) DELETE(deleteForward, NO, beside([self string], i, YES))
DELETE(deleteBackwardByDecomposingPreviousCharacter, NO, beside([self string], i, NO))
DELETE(deleteWordBackward, NO, [self _word:i forward:NO]) DELETE(deleteWordForward, NO, [self _word:i forward:YES])
DELETE(deleteToBeginningOfLine, NO, [self _lineAt:i].location) DELETE(deleteToEndOfLine, YES, NSMaxRange([self _lineAt:i]))
DELETE(deleteToBeginningOfParagraph, YES, [self _paragraphAt:i].location)
// At the end of a paragraph its end goes away.
DELETE(deleteToEndOfParagraph, YES, NSMaxRange([self _paragraphAt:i]) > i ? NSMaxRange([self _paragraphAt:i]) : beside([self string], i, YES))
extern void _NSNewKillRingSequence(void); extern void _NSAppendToKillRing(NSString *s); extern NSString *_NSYankFromKillRing(void);
- (void)_cutAway:(NSString *)s { _NSNewKillRingSequence(); _NSAppendToKillRing(s); }
- (void)yank:(id)s { [self insertText:_NSYankFromKillRing()]; }
- (void)insertNewline:(id)s { [self insertText:@"\n"]; }
- (void)insertNewlineIgnoringFieldEditor:(id)s { [self insertText:@"\n"]; }
- (void)insertParagraphSeparator:(id)s { [self insertText:@"\n"]; }
- (void)insertLineBreak:(id)s { [self insertText:@"\u2028"]; }
- (void)insertTab:(id)s { [self insertText:@"\t"]; }
- (void)insertTabIgnoringFieldEditor:(id)s { [self insertText:@"\t"]; }
- (void)insertBacktab:(id)s { [[self window] selectPreviousKeyView:self]; }
// The program may give a command another meaning.
- (void)doCommandBySelector:(SEL)s {
  id d = [self delegate];
  if ([d respondsToSelector:@selector(textView:doCommandBySelector:)] && ((BOOL (*)(id, SEL, id, SEL))objc_msgSend)(d, @selector(textView:doCommandBySelector:), self, s)) return;
  [super doCommandBySelector:s];
}
- (void)keyDown:(NSEvent *)e { if ([self _draws]) [self interpretKeyEvents:[NSArray arrayWithObject:e]]; else [super keyDown:e]; }

// ---- Undo
- (NSUndoManager *)undoManager {
  id d = [self delegate];
  NSUndoManager *u = [d respondsToSelector:@selector(undoManagerForTextView:)] ? [d performSelector:@selector(undoManagerForTextView:) withObject:self] : nil;
  return u ? u : [super undoManager];
}
- (void)breakUndoCoalescing { MXETextState *s = state_of(self); [s->typing release]; s->typing = nil; }
// Called before the text changes, with the length of what comes.
- (void)_remember:(NSRange)r length:(NSUInteger)n {
  if (![self _draws] || ![self allowsUndo]) return;
  NSUndoManager *u = [self undoManager];
  MXETextState *s = state_of(self);
  MXETextEdit *e = s->typing;
  const BOOL back = [u isUndoing] || [u isRedoing];
  // After saving, typing on is a new change of the document.
  id d = [[[self window] windowController] document];
  const BOOL saved = [d isKindOfClass:[NSDocument class]] && ![d isDocumentEdited];
  if (e && !back && !saved && n == 1 && !r.length && r.location == NSMaxRange(e->now) && [u _endsWith:e]) { e->now.length++; return; }
  e = [[[MXETextEdit alloc] init] autorelease];
  e->now = NSMakeRange(r.location, n);
  e->old = [[[self textStorage] attributedSubstringFromRange:r] retain];
  [u registerUndoWithTarget:self selector:@selector(_takeBack:) object:e];
  [s->typing release];
  s->typing = n == 1 && !r.length && !back ? [e retain] : nil;
}
- (void)_takeBack:(MXETextEdit *)e {
  [self breakUndoCoalescing];
  if (NSMaxRange(e->now) > [[self string] length]) return;
  [self insertText:e->old replacementRange:e->now];
  [self breakUndoCoalescing];
  if ([e->old length]) [self setSelectedRange:NSMakeRange(e->now.location, [e->old length])];
}
- (BOOL)validateMenuItem:(NSMenuItem *)i {
  const SEL a = [i action];
  if (a == @selector(cut:) || a == @selector(delete:)) return [self isEditable] && [self selectedRange].length;
  if (a == @selector(copy:)) return [self selectedRange].length != 0;
  if (a == @selector(paste:)) return [self isEditable] && [[NSPasteboard generalPasteboard] stringForType:NSPasteboardTypeString] != nil;
  return YES;
}

// ---- The mouse
- (void)_reach:(NSPoint)p {
  MXETextState *s = state_of(self);
  const NSUInteger i = [self characterIndexForInsertionAtPoint:p];
  NSRange r = NSUnionRange(s->start, NSMakeRange(i, 0));
  if (s->unit) r = NSUnionRange(s->start, [self selectionRangeForProposedRange:NSMakeRange(i, 0) granularity:s->unit]);
  const BOOL back = r.location < s->start.location;
  s->anchor = back ? NSMaxRange(r) : r.location;
  s->head = back ? r.location : NSMaxRange(r);
  s->goal = -1;
  [self setSelectedRange:[self _agreed:r]];
}
- (void)mouseDown:(NSEvent *)e {
  if (![self _draws]) { [super mouseDown:e]; return; }
  if (![self isSelectable]) return;
  MXETextState *s = state_of(self);
  const NSPoint p = [self convertPoint:[e locationInWindow] fromView:nil];
  const NSUInteger i = [self characterIndexForInsertionAtPoint:p];
  [self breakUndoCoalescing];
  head_of(self);
  s->pressed = YES;
  s->unit = [e clickCount] > 2 ? 2 : [e clickCount] == 2 ? 1 : 0;
  if ([e modifierFlags] & NSEventModifierFlagShift) s->start = NSMakeRange(s->anchor, 0);
  else s->start = [self selectionRangeForProposedRange:NSMakeRange(i, 0) granularity:s->unit];
  [self _reach:p];
}
- (void)mouseDragged:(NSEvent *)e {
  if (![self _draws]) { [super mouseDragged:e]; return; }
  if (!state_of(self)->pressed) return;
  [self _reach:[self convertPoint:[e locationInWindow] fromView:nil]];
  [self _show:state_of(self)->head];
}
- (void)mouseUp:(NSEvent *)e { if ([self _draws]) state_of(self)->pressed = NO; else [super mouseUp:e]; }
@end
