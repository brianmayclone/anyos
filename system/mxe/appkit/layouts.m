// The lines of a text in a container, for programs that draw text through
// NSLayoutManager. Every UTF-16 unit counts as one glyph, so glyphs and
// characters have the same numbers. Only the first container is filled.
#import "textlines.h"
#import "textsystem.h"

typedef struct { NSRange range; NSRect fragment, used; CGFloat start, base; CTLineRef line; } Line;
static const CGFloat ENDLESS = 1e7;

@interface MXELayout : NSObject { @public CTFrameRef frame; Line *lines; NSUInteger count; NSRect last; CGFloat width, padding; BOOL dark; NSFont *font; }
@end
@implementation MXELayout
- (void)dealloc { if (frame) CFRelease(frame); free(lines); [font release]; [super dealloc]; }
@end

// A range that lies within a text of this length.
static NSRange inside(NSRange r, NSUInteger length) {
  r.location = MIN(r.location, length);
  r.length = MIN(r.length, length - r.location);
  return r;
}
static const Line *line_of(const MXELayout *m, NSUInteger i) {
  for (NSUInteger k = 0; k < m->count; k++) if (i < NSMaxRange(m->lines[k].range)) return &m->lines[k];
  return m->count ? &m->lines[m->count - 1] : NULL;
}
static CGFloat offset(const Line *l, NSUInteger i) { return CTLineGetOffsetForStringIndex(l->line, (CFIndex)i, NULL); }

@implementation NSLayoutManager (NSGlyphs)
- (void)_forget {
  [_made release]; _made = nil;
  if ([_shown length] != [_storage length]) { [_shown release]; _shown = nil; }
}
- (NSAttributedString *)_text:(NSFont *)f {
  NSMutableAttributedString *s = [[[NSMutableAttributedString alloc] initWithAttributedString:_storage] autorelease];
  for (NSUInteger i = 0; i < [s length];) {
    NSRange r, q;
    if (![s attribute:NSFontAttributeName atIndex:i effectiveRange:&r]) [s addAttribute:NSFontAttributeName value:f range:r];
    NSDictionary *a = _shown ? [_shown attributesAtIndex:i effectiveRange:&q] : nil;
    if (_shown) r = NSIntersectionRange(r, q);
    if ([a count]) [s addAttributes:a range:r];
    i = NSMaxRange(r);
  }
  // The background is painted on its own, below what is selected.
  NSMutableAttributedString *m = [[for_core_text(s) mutableCopy] autorelease];
  [m removeAttribute:(id)kCTBackgroundColorAttributeName range:NSMakeRange(0, [m length])];
  return m;
}
- (MXELayout *)_layoutCreatingIfNeeded:(BOOL)create {
  if (!create && !_made) return nil;
  NSTextContainer *c = [_containers firstObject];
  NSFont *f = c && c->_view ? [c->_view font] : nil;
  if (!f) f = [NSFont fontWithName:@"Helvetica" size:12];
  const CGFloat padding = c ? c->_padding : 0, width = c && c->_size.width > 0 && c->_size.width < 1e6 ? fmax(1, c->_size.width - 2 * padding) : ENDLESS;
  // The lines hold the colors as they were, and many of them follow the look of the desktop.
  if (_made && _made->width == width && _made->padding == padding && _made->dark == display.dark && [_made->font isEqual:f]) return _made;
  if (!create) return nil;
  [_made release];
  MXELayout *m = _made = [[MXELayout alloc] init];
  m->width = width; m->padding = padding; m->dark = display.dark; m->font = [f retain];
  CGFloat bottom = 0;
  if ([_storage length]) {
    CTFramesetterRef setter = CTFramesetterCreateWithAttributedString((CFAttributedStringRef)[self _text:f]);
    CGPathRef path = CGPathCreateWithRect(CGRectMake(0, 0, width, ENDLESS), NULL);
    m->frame = CTFramesetterCreateFrame(setter, CFRangeMake(0, 0), path, NULL);
    CGPathRelease(path); CFRelease(setter);
    NSArray *all = (NSArray *)CTFrameGetLines(m->frame);
    const NSUInteger n = m->count = [all count];
    CGPoint *at = malloc((n + 1) * sizeof *at);
    m->lines = calloc(n + 1, sizeof *m->lines);
    CTFrameGetLineOrigins(m->frame, CFRangeMake(0, 0), at);
    CGFloat widest = 0;
    for (NSUInteger i = 0; i < n; i++) {
      Line *l = &m->lines[i];
      l->line = (CTLineRef)[all objectAtIndex:i];
      const CFRange r = CTLineGetStringRange(l->line);
      CGFloat up, down;
      const CGFloat w = CTLineGetTypographicBounds(l->line, &up, &down, NULL);
      l->range = NSMakeRange((NSUInteger)r.location, (NSUInteger)r.length);
      l->start = padding + at[i].x; l->base = ENDLESS - at[i].y;
      const CGFloat top = i ? l->base - up : 0;
      // What lies between two lines belongs to the upper one.
      if (i) m->lines[i - 1].fragment.size.height = top - m->lines[i - 1].fragment.origin.y;
      bottom = l->base + down;
      l->fragment = NSMakeRect(0, top, 0, bottom - top);
      l->used = NSMakeRect(at[i].x, top, w + 2 * padding, bottom - top);
      widest = fmax(widest, NSMaxX(l->used));
    }
    for (NSUInteger i = 0; i < n; i++) m->lines[i].fragment.size.width = width < ENDLESS ? width + 2 * padding : widest;
    free(at);
  }
  // After a line end, and without any text, there is an empty line for the caret.
  NSString *s = [_storage string];
  const unichar end = [s length] ? [s characterAtIndex:[s length] - 1] : '\n';
  if (end == '\n' || end == '\r' || end == 0x2028 || end == 0x2029) {
    if ([s length]) f = [_storage attribute:NSFontAttributeName atIndex:[s length] - 1 effectiveRange:NULL] ?: f;
    m->last = NSMakeRect(0, bottom, width < ENDLESS ? width + 2 * padding : 2 * padding, [self defaultLineHeightForFont:f]);
  }
  return m;
}

- (MXELayout *)_layout { return [self _layoutCreatingIfNeeded:YES]; }

// A single range spans the first and last intersecting glyph, including
// the intervening text when a narrow rectangle crosses several lines.
- (NSRange)_glyphsInRect:(NSRect)box container:(NSTextContainer *)c create:(BOOL)create {
  if (!c || c != _containers.firstObject || NSIsEmptyRect(box) || !_storage.length) return NSMakeRange(0, 0);
  MXELayout *m = [self _layoutCreatingIfNeeded:create];
  if (!m) return NSMakeRange(0, 0);
  __block NSUInteger first = NSNotFound, end = 0;
  for (NSUInteger k = 0; k < m->count; k++) {
    const Line *l = &m->lines[k];
    if (NSMinY(l->fragment) >= NSMaxY(box)) break;
    if (NSMaxY(l->fragment) <= NSMinY(box)) continue;
    // The following character may share a cluster or run in the opposite
    // direction. Use both edges of this unit from the shaped line.
    __block CGFloat left = 0;
    CTLineEnumerateCaretOffsets(l->line, ^(double x, CFIndex i, bool leading, bool *stop) {
      if (leading) { left = x + l->start; return; }
      CGFloat right = x + l->start;
      if (fmax(left, right) > NSMinX(box) && fmin(left, right) < NSMaxX(box)) {
        if (first == NSNotFound) first = i;
        end = i + 1;
      }
    });
  }
  return first == NSNotFound ? NSMakeRange(0, 0) : NSMakeRange(first, end - first);
}
- (NSRange)glyphRangeForBoundingRect:(NSRect)box inTextContainer:(NSTextContainer *)c {
  return [self _glyphsInRect:box container:c create:YES];
}
- (NSRange)glyphRangeForBoundingRectWithoutAdditionalLayout:(NSRect)box inTextContainer:(NSTextContainer *)c {
  return [self _glyphsInRect:box container:c create:NO];
}

// ---- Numbers of glyphs and characters

- (NSUInteger)numberOfGlyphs { return [_storage length]; }
- (BOOL)isValidGlyphIndex:(NSUInteger)i { return i < [_storage length]; }
- (NSUInteger)characterIndexForGlyphAtIndex:(NSUInteger)i { return i; }
- (NSUInteger)glyphIndexForCharacterAtIndex:(NSUInteger)i { return i; }
- (NSRange)glyphRangeForCharacterRange:(NSRange)r actualCharacterRange:(NSRange *)a { r = inside(r, [_storage length]); if (a) *a = r; return r; }
- (NSRange)characterRangeForGlyphRange:(NSRange)r actualGlyphRange:(NSRange *)a { return [self glyphRangeForCharacterRange:r actualCharacterRange:a]; }
- (NSRange)glyphRangeForTextContainer:(NSTextContainer *)c { return c == [_containers firstObject] ? NSMakeRange(0, [_storage length]) : NSMakeRange(0, 0); }
- (NSTextContainer *)textContainerForGlyphAtIndex:(NSUInteger)i effectiveRange:(NSRange *)r { if (r) *r = NSMakeRange(0, [_storage length]); return [_containers firstObject]; }
- (NSUInteger)firstUnlaidCharacterIndex { return [_storage length]; }
- (NSUInteger)firstUnlaidGlyphIndex { return [_storage length]; }

- (uint32_t)glyphAtIndex:(NSUInteger)i { uint32_t g = 0; [self getGlyphs:&g range:NSMakeRange(i, 1)]; return g; }
- (NSUInteger)getGlyphsInRange:(NSRange)r glyphs:(uint32_t *)g characterIndexes:(NSUInteger *)c glyphInscriptions:(NSUInteger *)how elasticBits:(BOOL *)e bidiLevels:(unsigned char *)levels {
  r = inside(r, [_storage length]);
  if (g) [self getGlyphs:g range:r];
  if (c) for (NSUInteger i = 0; i < r.length; i++) c[i] = r.location + i;
  if (how) memset(how, 0, r.length * sizeof *how);
  if (e) memset(e, 0, r.length * sizeof *e);
  if (!levels) return r.length;
  memset(levels, 0, r.length);
  MXELayout *m = [self _layout];
  for (NSUInteger k = 0; k < m->count; k++) for (id run in (NSArray *)CTLineGetGlyphRuns(m->lines[k].line)) {
    const CFRange q = CTRunGetStringRange((CTRunRef)run);
    if (!(CTRunGetStatus((CTRunRef)run) & kCTRunStatusRightToLeft)) continue;
    const NSRange both = NSIntersectionRange(r, NSMakeRange((NSUInteger)q.location, (NSUInteger)q.length));
    memset(levels + (both.location - r.location) * (both.length != 0), 1, both.length);
  }
  return r.length;
}

// ---- Places

- (NSRect)lineFragmentRectForGlyphAtIndex:(NSUInteger)i effectiveRange:(NSRange *)r { const Line *l = line_of([self _layout], i); if (r) *r = l ? l->range : NSMakeRange(0, 0); return l ? l->fragment : NSZeroRect; }
- (NSRect)lineFragmentUsedRectForGlyphAtIndex:(NSUInteger)i effectiveRange:(NSRange *)r { const Line *l = line_of([self _layout], i); if (r) *r = l ? l->range : NSMakeRange(0, 0); return l ? l->used : NSZeroRect; }
- (NSRect)lineFragmentRectForGlyphAtIndex:(NSUInteger)i effectiveRange:(NSRange *)r withoutAdditionalLayout:(BOOL)y { return [self lineFragmentRectForGlyphAtIndex:i effectiveRange:r]; }
- (NSRect)lineFragmentUsedRectForGlyphAtIndex:(NSUInteger)i effectiveRange:(NSRange *)r withoutAdditionalLayout:(BOOL)y { return [self lineFragmentUsedRectForGlyphAtIndex:i effectiveRange:r]; }
- (NSRect)extraLineFragmentRect { return [self _layout]->last; }
- (NSRect)extraLineFragmentUsedRect { NSRect r = [self _layout]->last; r.size.width = fmin(r.size.width, 2 * [self _layout]->padding); return r; }
- (NSTextContainer *)extraLineFragmentTextContainer { return NSIsEmptyRect([self _layout]->last) ? nil : [_containers firstObject]; }
// Counts from the corner of the line.
- (NSPoint)locationForGlyphAtIndex:(NSUInteger)i { const Line *l = line_of([self _layout], i); return l ? NSMakePoint(l->start + offset(l, i), l->base - l->fragment.origin.y) : NSZeroPoint; }

// One rectangle for each line that the range touches.
- (NSRect *)_rects:(NSRange)r count:(NSUInteger *)n {
  MXELayout *m = [self _layout];
  if (!_rects) _rects = [[NSMutableData alloc] init];
  [_rects setLength:0];
  r = inside(r, [_storage length]);
  for (NSUInteger k = 0; k < m->count; k++) {
    const Line *l = &m->lines[k];
    const NSRange both = NSIntersectionRange(r, l->range);
    const BOOL caret = !r.length && (NSLocationInRange(r.location, l->range) || (k + 1 == m->count && r.location == NSMaxRange(l->range)));
    if (!both.length && !caret) continue;
    const CGFloat a = offset(l, caret ? r.location : both.location), b = caret ? a : offset(l, NSMaxRange(both));
    const NSRect q = NSMakeRect(l->start + fmin(a, b), l->fragment.origin.y, fabs(b - a), l->fragment.size.height);
    [_rects appendBytes:&q length:sizeof q];
  }
  *n = [_rects length] / sizeof(NSRect);
  return *n ? [_rects mutableBytes] : NULL;
}
- (NSRect *)rectArrayForGlyphRange:(NSRange)r withinSelectedGlyphRange:(NSRange)s inTextContainer:(NSTextContainer *)c rectCount:(NSUInteger *)n { return [self _rects:r count:n]; }
- (NSRect *)rectArrayForCharacterRange:(NSRange)r withinSelectedCharacterRange:(NSRange)s inTextContainer:(NSTextContainer *)c rectCount:(NSUInteger *)n { return [self _rects:r count:n]; }
- (NSRect)boundingRectForGlyphRange:(NSRange)r inTextContainer:(NSTextContainer *)c {
  NSUInteger n;
  const NSRect *q = [self _rects:r count:&n];
  NSRect all = n ? q[0] : NSZeroRect;
  for (NSUInteger i = 1; i < n; i++) all = NSUnionRect(all, q[i]);
  return all;
}

// The glyph under a point, or the nearest one of its line. The part is how far the point is through it.
- (NSUInteger)glyphIndexForPoint:(NSPoint)p inTextContainer:(NSTextContainer *)c fractionOfDistanceThroughGlyph:(CGFloat *)part {
  const MXELayout *m = [self _layout];
  if (part) *part = 0;
  if (!m->count) return 0;
  const Line *l = m->lines;
  while (l + 1 < m->lines + m->count && p.y >= NSMaxY(l->fragment)) l++;
  const CGFloat x = p.x - l->start;
  NSUInteger best = l->range.location;
  CGFloat distance = CGFLOAT_MAX;
  for (NSUInteger i = l->range.location; i < NSMaxRange(l->range); i++) {
    const CGFloat a = offset(l, i), b = offset(l, i + 1), low = fmin(a, b), high = fmax(a, b);
    if (high <= low) continue;
    const CGFloat d = x < low ? low - x : x >= high ? x - high : -1;
    if (d >= distance) continue;
    distance = d; best = i;
    if (part) *part = fmax(0, fmin(1, (x - a) / (b - a)));
    if (d < 0) break;
  }
  return best;
}
- (NSUInteger)glyphIndexForPoint:(NSPoint)p inTextContainer:(NSTextContainer *)c { return [self glyphIndexForPoint:p inTextContainer:c fractionOfDistanceThroughGlyph:NULL]; }
- (NSUInteger)characterIndexForPoint:(NSPoint)p inTextContainer:(NSTextContainer *)c fractionOfDistanceBetweenInsertionPoints:(CGFloat *)part { return [self glyphIndexForPoint:p inTextContainer:c fractionOfDistanceThroughGlyph:part]; }

// ---- Drawing. The point is where the corner of the container goes, y runs downwards.

- (void)drawBackgroundForGlyphRange:(NSRange)r atPoint:(NSPoint)p {
  r = inside(r, [_storage length]);
  for (NSUInteger i = r.location; i < NSMaxRange(r);) {
    NSRange q, t;
    id k = [_storage attribute:NSBackgroundColorAttributeName atIndex:i effectiveRange:&q];
    id over = _shown ? [_shown attribute:NSBackgroundColorAttributeName atIndex:i effectiveRange:&t] : nil;
    if (_shown) q = NSIntersectionRange(q, t);
    q = NSIntersectionRange(q, r);
    if (over) k = over;
    NSUInteger n = 0;
    const NSRect *all = [k isKindOfClass:[NSColor class]] ? [self _rects:q count:&n] : NULL;
    if (n) [(NSColor *)k setFill];
    for (NSUInteger j = 0; j < n; j++) NSRectFillUsingOperation(NSOffsetRect(all[j], p.x, p.y), NSCompositingOperationSourceOver);
    i = NSMaxRange(q);
  }
}
- (void)drawGlyphsForGlyphRange:(NSRange)r atPoint:(NSPoint)p {
  NSGraphicsContext *g = [NSGraphicsContext currentContext];
  MXELayout *m = [self _layout];
  CGContextRef c = [g CGContext];
  r = inside(r, [_storage length]);
  if (!c || !r.length) return;
  CGContextSaveGState(c);
  CGContextTranslateCTM(c, p.x, p.y);
  if ([g isFlipped]) CGContextScaleCTM(c, 1, -1);
  CGContextSetTextMatrix(c, CGAffineTransformIdentity);
  for (NSUInteger k = 0; k < m->count; k++) {
    const Line *l = &m->lines[k];
    const NSRange both = NSIntersectionRange(r, l->range);
    if (!both.length) continue;
    CGContextSaveGState(c);
    if (both.length < l->range.length) {
      const CGFloat a = offset(l, both.location), b = offset(l, NSMaxRange(both));
      CGContextClipToRect(c, CGRectMake(l->start + fmin(a, b), -NSMaxY(l->fragment), fabs(b - a), l->fragment.size.height));
    }
    draw_line(l->line, CGPointMake(l->start, -l->base), c);
    CGContextRestoreGState(c);
  }
  CGContextRestoreGState(c);
}

// ---- Looks that do not belong to the text, such as the colour of what is selected

- (void)addTemporaryAttributes:(NSDictionary *)a forCharacterRange:(NSRange)r {
  if (!_shown) _shown = [[NSMutableAttributedString alloc] initWithString:[_storage string] ? [_storage string] : @""];
  r = inside(r, [_shown length]);
  if (r.length) [_shown addAttributes:a range:r];
  [self _forget];
}
- (void)addTemporaryAttribute:(NSString *)k value:(id)v forCharacterRange:(NSRange)r { if (k && v) [self addTemporaryAttributes:[NSDictionary dictionaryWithObject:v forKey:k] forCharacterRange:r]; }
- (void)removeTemporaryAttribute:(NSString *)k forCharacterRange:(NSRange)r { r = inside(r, [_shown length]); if (k && r.length) [_shown removeAttribute:k range:r]; [self _forget]; }
- (void)setTemporaryAttributes:(NSDictionary *)a forCharacterRange:(NSRange)r { NSRange q = inside(r, [_shown length]); if (q.length) [_shown setAttributes:[NSDictionary dictionary] range:q]; [self addTemporaryAttributes:a ? a : [NSDictionary dictionary] forCharacterRange:r]; }
- (NSDictionary *)temporaryAttributesAtCharacterIndex:(NSUInteger)i effectiveRange:(NSRange *)r { if (i < [_shown length]) return [_shown attributesAtIndex:i effectiveRange:r]; if (r) *r = NSMakeRange(0, [_storage length]); return [NSDictionary dictionary]; }

// ---- Everything is laid out when it is needed

- (CGFloat)defaultBaselineOffsetForFont:(NSFont *)f { return ceil([f ascender]); }
- (void)ensureLayoutForGlyphRange:(NSRange)r { if (r.location < _storage.length) [self _layout]; }
- (void)ensureLayoutForCharacterRange:(NSRange)r { [self ensureLayoutForGlyphRange:r]; }
- (void)ensureGlyphsForGlyphRange:(NSRange)r {}
- (void)ensureGlyphsForCharacterRange:(NSRange)r {}
- (void)invalidateLayoutForCharacterRange:(NSRange)r actualCharacterRange:(NSRange *)a { if (a) *a = r; [self _forget]; }
- (void)invalidateGlyphsForCharacterRange:(NSRange)r changeInLength:(NSInteger)d actualCharacterRange:(NSRange *)a { if (a) *a = r; [self _forget]; }
- (void)invalidateDisplayForGlyphRange:(NSRange)r { for (NSTextContainer *c in _containers) [c->_view setNeedsDisplay:YES]; }
- (void)invalidateDisplayForCharacterRange:(NSRange)r { [self invalidateDisplayForGlyphRange:r]; }
- (BOOL)backgroundLayoutEnabled { return NO; }
- (void)setBackgroundLayoutEnabled:(BOOL)y {}
@end
