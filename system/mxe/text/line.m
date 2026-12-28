// Lines of text: pieces of one font and direction, their glyphs, where a line
// may end, and paragraphs in a frame.
#import "text.h"
#include <_foundation_unicode/ubidi.h>
#include <_foundation_unicode/ubrk.h>
#include <_foundation_unicode/uchar.h>
#include <_foundation_unicode/unorm2.h>
#include <_foundation_unicode/uscript.h>

#define NAME(k, v) const CFStringRef k = CFSTR(v);
NAME(kCTFontAttributeName, "NSFont") NAME(kCTForegroundColorFromContextAttributeName, "CTForegroundColorFromContext") NAME(kCTKernAttributeName, "NSKern") NAME(kCTTrackingAttributeName, "CTTracking") NAME(kCTLigatureAttributeName, "NSLigature") NAME(kCTForegroundColorAttributeName, "CTForegroundColor") NAME(kCTBackgroundColorAttributeName, "CTBackgroundColor")
NAME(kCTParagraphStyleAttributeName, "NSParagraphStyle") NAME(kCTStrokeWidthAttributeName, "NSStrokeWidth") NAME(kCTStrokeColorAttributeName, "CTStrokeColor") NAME(kCTUnderlineStyleAttributeName, "NSUnderline") NAME(kCTSuperscriptAttributeName, "NSSuperScript") NAME(kCTUnderlineColorAttributeName, "CTUnderlineColor") NAME(kCTVerticalFormsAttributeName, "CTVerticalForms")
NAME(kCTHorizontalInVerticalFormsAttributeName, "CTHorizontalInVerticalForms") NAME(kCTGlyphInfoAttributeName, "NSGlyphInfo") NAME(kCTCharacterShapeAttributeName, "NSCharacterShape") NAME(kCTLanguageAttributeName, "NSLanguage") NAME(kCTRunDelegateAttributeName, "CTRunDelegate") NAME(kCTBaselineOffsetAttributeName, "NSBaselineOffset")
NAME(kCTBaselineClassAttributeName, "CTBaselineClass") NAME(kCTBaselineInfoAttributeName, "CTBaselineInfo") NAME(kCTBaselineReferenceInfoAttributeName, "CTBaselineReferenceInfo") NAME(kCTWritingDirectionAttributeName, "NSWritingDirection") NAME(kCTRubyAnnotationAttributeName, "CTRubyAnnotation")
NAME(kCTTypesetterOptionDisableBidiProcessing, "CTTypesetterOptionDisableBidiProcessing") NAME(kCTTypesetterOptionForcedEmbeddingLevel, "CTTypesetterOptionForcedEmbeddingLevel") NAME(kCTTypesetterOptionAllowUnboundedLayout, "CTTypesetterOptionAllowUnboundedLayout")
NAME(kCTFrameProgressionAttributeName, "CTFrameProgression") NAME(kCTFramePathFillRuleAttributeName, "CTFramePathFillRule") NAME(kCTFramePathWidthAttributeName, "CTFramePathWidth") NAME(kCTFrameClippingPathsAttributeName, "CTFrameClippingPaths") NAME(kCTTabColumnTerminatorsAttributeName, "NSTabColumnTerminatorsAttributeName")
#define K(k) ((id)(k))
CF_TYPE(CTRun) CF_TYPE(CTLine) CF_TYPE(CTTypesetter) CF_TYPE(CTFramesetter) CF_TYPE(CTFrame) CF_TYPE(CTRunDelegate) CF_TYPE(CTParagraphStyle) CF_TYPE(CTTextTab)

// ---- Paragraph styles

@implementation NSTextTab
TYPE_ID(CTTextTab)
+ (BOOL)supportsSecureCoding { return YES; }
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
- (void)dealloc { [_options release]; [super dealloc]; }
- (NSUInteger)hash { return (NSUInteger)_location; }
// The older way: left, right, centered and decimal, which stands for right here.
- (id)initWithType:(NSUInteger)type location:(CGFloat)at {
  static const CTTextAlignment sides[] = {kCTTextAlignmentLeft, kCTTextAlignmentRight, kCTTextAlignmentCenter, kCTTextAlignmentRight};
  if ((self = [super init])) {
    _alignment = sides[type & 3];
    _location = at;
    _options = [[NSDictionary alloc] init];
  }
  return self;
}
// AppKit's numbers, see NSTextAlignment.
- (id)initWithTextAlignment:(NSInteger)a location:(CGFloat)at options:(NSDictionary *)o {
#if defined(__x86_64__)
  const NSInteger right = 1;
#else
  const NSInteger right = 2;
#endif
  if ((self = [self initWithType:a == 1 || a == 2 ? a == right ? 1 : 2 : 0 location:at]) && o) { [_options release]; _options = [o copy]; }
  return self;
}
- (CGFloat)location { return _location; }
- (NSDictionary *)options { return _options; }
- (NSUInteger)tabStopType { return _alignment == kCTTextAlignmentRight ? 1 : _alignment == kCTTextAlignmentCenter ? 2 : 0; }
- (BOOL)isEqual:(id)o { return o == self || ([o isKindOfClass:[NSTextTab class]] && ((NSTextTab *)o)->_location == _location && ((NSTextTab *)o)->_alignment == _alignment); }
- (void)encodeWithCoder:(NSCoder *)c { [c encodeDouble:_location forKey:@"NSLocation"]; [c encodeInt:_alignment forKey:@"NSAlignment"]; }
- (id)initWithCoder:(NSCoder *)c { if ((self = [super init])) { _location = [c decodeDoubleForKey:@"NSLocation"]; _alignment = (CTTextAlignment)[c decodeIntForKey:@"NSAlignment"]; } return self; }
@end
CTTextTabRef CTTextTabCreate(CTTextAlignment a, double at, CFDictionaryRef o) { NSTextTab *t = [[NSTextTab alloc] init]; t->_alignment = a; t->_location = at; t->_options = [(id)o copy]; return (CTTextTabRef)t; }
CTTextAlignment CTTextTabGetAlignment(CTTextTabRef t) { return ((NSTextTab *)t)->_alignment; }
double CTTextTabGetLocation(CTTextTabRef t) { return ((NSTextTab *)t)->_location; }
CFDictionaryRef CTTextTabGetOptions(CTTextTabRef t) { return (CFDictionaryRef)((NSTextTab *)t)->_options; }

@implementation NSParagraphStyle
TYPE_ID(CTParagraphStyle)
+ (BOOL)supportsSecureCoding { return YES; }
- (id)init { if ((self = [super init])) { _alignment = kCTTextAlignmentNatural; _direction = kCTWritingDirectionNatural; _most = 1e7; } return self; }
- (id)_copy:(Class)k { NSParagraphStyle *p = [[k alloc] init];
#define EACH(X) X(_first) X(_head) X(_tail) X(_interval) X(_multiple) X(_maximum) X(_minimum) X(_spacing) X(_after) X(_before) X(_least) X(_most) X(_alignment) X(_mode) X(_direction) X(_bounds)
#define X(f) p->f = f;
  EACH(X)
#undef X
  p->_tabs = [_tabs copy]; return p; }
- (id)copyWithZone:(NSZone *)z { return [self isKindOfClass:[NSMutableParagraphStyle class]] ? [self _copy:[NSParagraphStyle class]] : [self retain]; }
- (id)mutableCopyWithZone:(NSZone *)z { return [self _copy:[NSMutableParagraphStyle class]]; }
- (NSArray *)tabStops { return _tabs ? _tabs : [NSArray array]; }
- (void)dealloc { [_tabs release]; [super dealloc]; }
- (NSUInteger)hash { return (NSUInteger)(_alignment + _mode * 8 + _spacing * 64 + _head * 512); }
- (BOOL)isEqual:(id)o { if (o == self) return YES; if (![o isKindOfClass:[NSParagraphStyle class]]) return NO; NSParagraphStyle *p = o;
#define X(f) if (p->f != f) return NO;
  EACH(X)
#undef X
  return p->_tabs == _tabs || [p->_tabs isEqual:_tabs]; }
- (void)encodeWithCoder:(NSCoder *)c { [c encodeInt:_alignment forKey:@"NSAlignment"]; [c encodeInt:_mode forKey:@"NSLineBreakMode"]; [c encodeInt:_direction forKey:@"NSWritingDirection"]; if (_tabs) [c encodeObject:_tabs forKey:@"NSTabStops"];
#define DOUBLES(X) X(_first, @"NSFirstLineHeadIndent") X(_head, @"NSHeadIndent") X(_tail, @"NSTailIndent") X(_interval, @"NSDefaultTabInterval") X(_multiple, @"NSLineHeightMultiple") X(_maximum, @"NSMaxLineHeight") X(_minimum, @"NSMinLineHeight") X(_spacing, @"NSLineSpacing") X(_after, @"NSParagraphSpacing") X(_before, @"NSParagraphSpacingBefore")
#define X(f, k) if (f) [c encodeDouble:f forKey:k];
  DOUBLES(X)
#undef X
}
- (id)initWithCoder:(NSCoder *)c { if ((self = [self init])) { if ([c containsValueForKey:@"NSAlignment"]) _alignment = (CTTextAlignment)[c decodeIntForKey:@"NSAlignment"]; _mode = (CTLineBreakMode)[c decodeIntForKey:@"NSLineBreakMode"]; if ([c containsValueForKey:@"NSWritingDirection"]) _direction = (CTWritingDirection)[c decodeIntForKey:@"NSWritingDirection"]; id t = [c decodeObjectForKey:@"NSTabStops"]; if ([t isKindOfClass:[NSArray class]]) _tabs = [t copy];
#define X(f, k) f = [c decodeDoubleForKey:k];
  DOUBLES(X)
#undef X
  } return self; }
@end
@implementation NSMutableParagraphStyle
- (void)setTabStops:(NSArray *)a {
  [_tabs autorelease];
  _tabs = [[a sortedArrayUsingComparator:^NSComparisonResult(NSTextTab *x, NSTextTab *y) {
    return x->_location < y->_location ? NSOrderedAscending : x->_location > y->_location ? NSOrderedDescending : NSOrderedSame;
  }] copy];
}
- (void)addTabStop:(NSTextTab *)t { [self setTabStops:_tabs ? [_tabs arrayByAddingObject:t] : [NSArray arrayWithObject:t]]; }
- (void)removeTabStop:(NSTextTab *)t {
  NSMutableArray *a = [NSMutableArray arrayWithArray:_tabs];
  [a removeObject:t];
  [self setTabStops:a];
}
@end
static void *field(NSParagraphStyle *p, CTParagraphStyleSpecifier s, size_t *size) {
  *size = sizeof(CGFloat); switch (s) {
    case kCTParagraphStyleSpecifierAlignment: *size = 1; return &p->_alignment; case kCTParagraphStyleSpecifierLineBreakMode: *size = 1; return &p->_mode; case kCTParagraphStyleSpecifierBaseWritingDirection: *size = 1; return &p->_direction; case kCTParagraphStyleSpecifierTabStops: *size = sizeof(id); return &p->_tabs; case kCTParagraphStyleSpecifierLineBoundsOptions: *size = sizeof(CFOptionFlags); return &p->_bounds;
    case kCTParagraphStyleSpecifierFirstLineHeadIndent: return &p->_first; case kCTParagraphStyleSpecifierHeadIndent: return &p->_head; case kCTParagraphStyleSpecifierTailIndent: return &p->_tail; case kCTParagraphStyleSpecifierDefaultTabInterval: return &p->_interval; case kCTParagraphStyleSpecifierLineHeightMultiple: return &p->_multiple; case kCTParagraphStyleSpecifierMaximumLineHeight: return &p->_maximum; case kCTParagraphStyleSpecifierMinimumLineHeight: return &p->_minimum;
    case kCTParagraphStyleSpecifierLineSpacing: case kCTParagraphStyleSpecifierLineSpacingAdjustment: return &p->_spacing; case kCTParagraphStyleSpecifierParagraphSpacing: return &p->_after; case kCTParagraphStyleSpecifierParagraphSpacingBefore: return &p->_before; case kCTParagraphStyleSpecifierMaximumLineSpacing: return &p->_most; case kCTParagraphStyleSpecifierMinimumLineSpacing: return &p->_least; default: return NULL;
  }
}
CTParagraphStyleRef CTParagraphStyleCreate(const CTParagraphStyleSetting *s, size_t n) { NSParagraphStyle *p = [[NSParagraphStyle alloc] init]; for (size_t i = 0; i < n; i++) { size_t k; void *f = field(p, s[i].spec, &k); if (!f || s[i].valueSize != k || !s[i].value) continue; memcpy(f, s[i].value, k); if (s[i].spec == kCTParagraphStyleSpecifierTabStops) p->_tabs = [p->_tabs copy]; } return (CTParagraphStyleRef)p; }
CTParagraphStyleRef CTParagraphStyleCreateCopy(CTParagraphStyleRef p) { return (CTParagraphStyleRef)[(id)p copy]; }
bool CTParagraphStyleGetValueForSpecifier(CTParagraphStyleRef p, CTParagraphStyleSpecifier s, size_t size, void *out) { size_t k; void *f = p ? field((id)p, s, &k) : NULL; if (!f || size < k) return false; memcpy(out, f, k); return true; }

@interface MXERunDelegate : NSObject { @public CTRunDelegateCallbacks f; void *info; }
@end
@implementation MXERunDelegate
TYPE_ID(CTRunDelegate)
- (void)dealloc { if (f.dealloc) f.dealloc(info); [super dealloc]; }
@end
CTRunDelegateRef CTRunDelegateCreate(const CTRunDelegateCallbacks *f, void *info) { if (!f) return NULL; MXERunDelegate *d = [[MXERunDelegate alloc] init]; d->f = *f; d->info = info; return (CTRunDelegateRef)d; }
void *CTRunDelegateGetRefCon(CTRunDelegateRef d) { return ((MXERunDelegate *)d)->info; }

// ---- Runs

@interface MXERun : NSObject { @public NSFont *font; NSDictionary *attributes; CGGlyph *glyphs; CGPoint *at; CGSize *advances; CFIndex *indices; CFIndex n; CFRange range; int level; CGFloat x, width, ascent, descent, leading; }
@end
@implementation MXERun
TYPE_ID(CTRun)
- (void)dealloc { [font release]; [attributes release]; free(glyphs); free(at); free(advances); free(indices); [super dealloc]; }
@end
#define R(r) ((MXERun *)(r))
static CFRange part(MXERun *r, CFRange n) { if (n.location < 0 || n.location > r->n) return CFRangeMake(0, 0); if (!n.length || n.length > r->n - n.location) n.length = r->n - n.location; return n; }
CFIndex CTRunGetGlyphCount(CTRunRef r) { return r ? R(r)->n : 0; }
CFDictionaryRef CTRunGetAttributes(CTRunRef r) { return (CFDictionaryRef)R(r)->attributes; }
CTRunStatus CTRunGetStatus(CTRunRef r) { return R(r)->level & 1 ? kCTRunStatusRightToLeft : 0; }
const CGGlyph *CTRunGetGlyphsPtr(CTRunRef r) { return R(r)->glyphs; }
const CGPoint *CTRunGetPositionsPtr(CTRunRef r) { return R(r)->at; }
const CGSize *CTRunGetAdvancesPtr(CTRunRef r) { return R(r)->advances; }
const CFIndex *CTRunGetStringIndicesPtr(CTRunRef r) { return R(r)->indices; }
#define COPIED(Name, type, field) void Name(CTRunRef r, CFRange n, type *out) { n = part(R(r), n); memcpy(out, R(r)->field + n.location, (size_t)n.length * sizeof *out); }
COPIED(CTRunGetGlyphs, CGGlyph, glyphs) COPIED(CTRunGetPositions, CGPoint, at) COPIED(CTRunGetAdvances, CGSize, advances) COPIED(CTRunGetStringIndices, CFIndex, indices)
CFRange CTRunGetStringRange(CTRunRef r) { return R(r)->range; }
double CTRunGetTypographicBounds(CTRunRef r, CFRange n, CGFloat *a, CGFloat *d, CGFloat *l) { if (!r) return 0; if (a) *a = R(r)->ascent; if (d) *d = R(r)->descent; if (l) *l = R(r)->leading; n = part(R(r), n); double w = 0; for (CFIndex i = 0; i < n.length; i++) w += R(r)->advances[n.location + i].width; return w; }
CGAffineTransform CTRunGetTextMatrix(CTRunRef r) { return CTFontGetMatrix((CTFontRef)R(r)->font); }
CGRect CTRunGetImageBounds(CTRunRef cf, CGContextRef c, CFRange n) { MXERun *r = R(cf); if (!r) return CGRectNull; n = part(r, n); CGRect all = CGRectNull; CGPoint o = c ? CGContextGetTextPosition(c) : CGPointZero; for (CFIndex i = n.location; i < n.location + n.length; i++) { CGRect b; CTFontGetBoundingRectsForGlyphs((CTFontRef)r->font, 0, r->glyphs + i, &b, 1); if (!CGRectIsEmpty(b)) all = CGRectUnion(all, CGRectOffset(b, r->at[i].x + o.x, r->at[i].y + o.y)); } return all; }
static CGColorRef colour(NSDictionary *a, CFStringRef k) { id v = [a objectForKey:K(k)]; return v && CFGetTypeID((CFTypeRef)v) == CGColorGetTypeID() ? (CGColorRef)v : NULL; }
void CTRunDraw(CTRunRef cf, CGContextRef c, CFRange n) {
  MXERun *r = R(cf); if (!r || !c || !r->n) return; bool whole = !n.length && !n.location; n = part(r, n); NSDictionary *a = r->attributes; CGContextSaveGState(c); CGAffineTransform m = CGContextGetTextMatrix(c); double x = r->at[0].x; if (whole) x = r->x; else for (CFIndex i = n.location; i < n.location + n.length; i++) x = i == n.location ? r->at[i].x : fmin(x, r->at[i].x); double w = CTRunGetTypographicBounds(cf, n, NULL, NULL, NULL);
  CGColorRef back = colour(a, kCTBackgroundColorAttributeName), fore = colour(a, kCTForegroundColorAttributeName), line = colour(a, kCTUnderlineColorAttributeName), edge = colour(a, kCTStrokeColorAttributeName); double stroke = [[a objectForKey:K(kCTStrokeWidthAttributeName)] doubleValue];
  if (back) { CGContextSaveGState(c); CGContextConcatCTM(c, m); CGContextSetFillColorWithColor(c, back); CGContextFillRect(c, CGRectMake(x, -r->descent, w, r->ascent + r->descent)); CGContextRestoreGState(c); }
  if (fore) CGContextSetFillColorWithColor(c, fore); else if (![[a objectForKey:K(kCTForegroundColorFromContextAttributeName)] boolValue]) CGContextSetGrayFillColor(c, 0, 1);
  if (stroke) { if (edge) CGContextSetStrokeColorWithColor(c, edge); else if (fore) CGContextSetStrokeColorWithColor(c, fore); CGContextSetLineWidth(c, fabs(stroke) / 100 * r->font->_size); CGContextSetTextDrawingMode(c, stroke > 0 ? kCGTextStroke : kCGTextFillStroke); }
  CTFontDrawGlyphs((CTFontRef)r->font, r->glyphs + n.location, r->at + n.location, (size_t)n.length, c); int style = [[a objectForKey:K(kCTUnderlineStyleAttributeName)] intValue];
  if (style & 15) { double thick = CTFontGetUnderlineThickness((CTFontRef)r->font) * ((style & 15) == 2 ? 2 : 1), y = CTFontGetUnderlinePosition((CTFontRef)r->font); CGContextConcatCTM(c, m); if (line) CGContextSetFillColorWithColor(c, line); CGContextFillRect(c, CGRectMake(x, y - thick / 2, w, thick)); if ((style & 15) == 9) CGContextFillRect(c, CGRectMake(x, y - thick * 2.5, w, thick)); }
  CGContextRestoreGState(c); CGContextSetTextMatrix(c, m);
}

// ---- Shaping of one piece

static uint32_t script_tag(int s) {
  switch (s) { case USCRIPT_LATIN: return FTAG('l','a','t','n'); case USCRIPT_GREEK: return FTAG('g','r','e','k'); case USCRIPT_CYRILLIC: return FTAG('c','y','r','l'); case USCRIPT_ARABIC: return FTAG('a','r','a','b'); case USCRIPT_HEBREW: return FTAG('h','e','b','r'); case USCRIPT_SYRIAC: return FTAG('s','y','r','c'); case USCRIPT_THAI: return FTAG('t','h','a','i'); case USCRIPT_HAN: return FTAG('h','a','n','i');
    case USCRIPT_HIRAGANA: case USCRIPT_KATAKANA: return FTAG('k','a','n','a'); case USCRIPT_HANGUL: return FTAG('h','a','n','g'); case USCRIPT_ARMENIAN: return FTAG('a','r','m','n'); case USCRIPT_GEORGIAN: return FTAG('g','e','o','r'); case USCRIPT_DEVANAGARI: return FTAG('d','e','v','2'); default: return FTAG('D','F','L','T'); }
}
static bool ignorable(uint32_t c) { if (c >= 32 && c < 127) return false; return c < 32 || (c >= 127 && c < 160) || c == 0x2028 || c == 0x2029 || u_hasBinaryProperty((UChar32)c, UCHAR_DEFAULT_IGNORABLE_CODE_POINT); }
static bool blank(uint32_t c) { if (c > 32 && c < 127) return false; return u_isUWhiteSpace((UChar32)c) && c != 0xA0 && c != 0x202F; }
static bool mark(uint32_t c) { return c >= 0x300 && u_getCombiningClass((UChar32)c); }
static int script_of(uint32_t c) { if (c < 128) return (c | 32) >= 'a' && (c | 32) <= 'z' ? USCRIPT_LATIN : USCRIPT_COMMON; UErrorCode e = 0; return uscript_getScript((UChar32)c, &e); }
static uint32_t next_char(const UniChar *s, CFIndex *i, CFIndex end) { uint32_t c = s[(*i)++]; if (c >= 0xD800 && c < 0xDC00 && *i < end && s[*i] >= 0xDC00 && s[*i] < 0xE000) c = 0x10000 + ((c - 0xD800) << 10) + (s[(*i)++] - 0xDC00u); return c; }
static void join_letters(Glyphs *b) { // the forms of Arabic letters follow from their neighbours
  int before = -1, last = U_JT_NON_JOINING; for (size_t i = 0; i < b->n; i++) { int t = u_getIntPropertyValue((UChar32)b->v[i].c, UCHAR_JOINING_TYPE); if (t == U_JT_TRANSPARENT) continue; bool joins = (last == U_JT_DUAL_JOINING || last == U_JT_LEFT_JOINING || last == U_JT_JOIN_CAUSING) && (t == U_JT_DUAL_JOINING || t == U_JT_RIGHT_JOINING || t == U_JT_JOIN_CAUSING); if (joins && before >= 0) b->v[before].mask = b->v[before].mask == 4 ? 2 : 1; b->v[i].mask = joins ? 4 : 8; before = (int)i; last = t; }
}
typedef struct { CFIndex from, to; int level, script; NSFont *font; NSDictionary *attributes; } Piece;
// `s` begins at the character `base` of the whole text.
static MXERun *make_run(const Piece *p, const UniChar *s, CFIndex base, CGFloat x, CGFloat extra, CFIndex blanks) {
  MXERun *r = [[[MXERun alloc] init] autorelease]; NSFont *f = p->font; r->font = [f retain]; r->attributes = [p->attributes retain]; r->level = p->level; r->range = CFRangeMake(base + p->from, p->to - p->from); r->x = x; r->ascent = CTFontGetAscent((CTFontRef)f); r->descent = CTFontGetDescent((CTFontRef)f); r->leading = CTFontGetLeading((CTFontRef)f);
  CGFontRef g = f->_face->font; bool rtl = p->level & 1; MXERunDelegate *d = [p->attributes objectForKey:K(kCTRunDelegateAttributeName)]; Glyphs b = {NULL, 0, 0}; const UNormalizer2 *nfc; UErrorCode e = 0; nfc = unorm2_getNFCInstance(&e);
  if (d) { if (d->f.getAscent) r->ascent = d->f.getAscent(d->info); if (d->f.getDescent) r->descent = d->f.getDescent(d->info); r->leading = 0; }
  for (CFIndex i = p->from; i < p->to;) {
    CFIndex at = i; uint32_t c = next_char(s, &i, p->to); if (d) i = p->to; glyphs_insert(&b, b.n, 1); Glyph *v = b.v + b.n - 1; v->at = (uint32_t)at; v->c = c;
    // A letter and its accent become one character if the font has that one.
    while (!d && i < p->to && U_SUCCESS(e)) { CFIndex j = i; uint32_t m = next_char(s, &j, p->to); if (m < 0x300) break; int32_t k = unorm2_composePair(nfc, (UChar32)c, (UChar32)m); if (k <= 0 || !_MXEFontGlyph(g, (uint32_t)k)) break; v->c = c = (uint32_t)k; i = j; }
    if (rtl) c = (uint32_t)u_charMirror((UChar32)c); v->g = d || ignorable(c) ? kCGFontIndexInvalid : _MXEFontGlyph(g, c); if (!v->g && blank(c)) v->g = _MXEFontGlyph(g, ' ');
  }
  if (p->script == USCRIPT_ARABIC || p->script == USCRIPT_SYRIAC) join_letters(&b);
  Feature add[20]; size_t n = 0; id ligature = [p->attributes objectForKey:K(kCTLigatureAttributeName)], kern = [p->attributes objectForKey:K(kCTKernAttributeName)], tracking = [p->attributes objectForKey:K(kCTTrackingAttributeName)];
  if (ligature && ![ligature intValue]) { add[n++] = (Feature){FTAG('l','i','g','a'), 0}; add[n++] = (Feature){FTAG('c','l','i','g'), 0}; } if ([ligature intValue] > 1) add[n++] = (Feature){FTAG('d','l','i','g'), 1}; if (kern && [kern doubleValue] == 0) add[n++] = (Feature){FTAG('k','e','r','n'), 0}; for (size_t i = 0; i < f->_count && n < 20; i++) add[n++] = f->_features[i];
  if (!d) shape(g, &b, script_tag(p->script), add, n); r->n = (CFIndex)b.n; double k = f->_k * f->_matrix.a, ky = f->_k * f->_matrix.d, more = [tracking doubleValue] + [kern doubleValue], lift = [[p->attributes objectForKey:K(kCTBaselineOffsetAttributeName)] doubleValue] + 0.33 * f->_size * [[p->attributes objectForKey:K(kCTSuperscriptAttributeName)] intValue];
  size_t count = MAX(b.n, 1); r->glyphs = malloc(count * sizeof *r->glyphs); r->at = malloc(count * sizeof *r->at); r->advances = malloc(count * sizeof *r->advances); r->indices = malloc(count * sizeof *r->indices); CGPoint *o = malloc(count * sizeof *o); double *w = malloc(count * sizeof *w);
  for (size_t i = 0; i < b.n; i++) { w[i] = d ? (d->f.getWidth ? d->f.getWidth(d->info) : 0) : b.v[i].advance * k; if (!d && more && b.v[i].advance && (i + 1 == b.n || b.v[i + 1].at != b.v[i].at)) w[i] += more; if (extra && blank(b.v[i].c) && b.v[i].at < (uint32_t)blanks) w[i] += extra; r->width += w[i]; }
  // The pen moves from left to right, a mark follows its letter.
  double pen = rtl ? r->width : 0; for (size_t i = 0; i < b.n; i++) { Glyph *v = b.v + i; if (rtl) pen -= w[i]; o[i] = CGPointMake(x + pen + v->dx * k, v->dy * ky + lift); if (v->attach > 0 && (size_t)v->attach <= i) o[i] = CGPointMake(o[i - (size_t)v->attach].x + v->dx * k, o[i - (size_t)v->attach].y + v->dy * ky); if (!rtl) pen += w[i]; }
  for (size_t i = 0; i < b.n; i++) { size_t j = rtl ? b.n - 1 - i : i; r->glyphs[j] = b.v[i].g; r->at[j] = o[i]; r->advances[j] = CGSizeMake(w[i], 0); r->indices[j] = base + b.v[i].at; }
  free(o); free(w); free(b.v); return r;
}

// ---- Lines

@interface MXELine : NSObject { @public NSArray *runs; NSAttributedString *text; CFRange range; CGFloat width, ascent, descent, leading, trailing; CGFloat *lead, *trail; int base; } // edges of each character
@end
@implementation MXELine
TYPE_ID(CTLine)
- (void)dealloc { [runs release]; [text release]; free(lead); free(trail); [super dealloc]; }
@end
#define L(l) ((MXELine *)(l))
static void measure(MXELine *l) { l->width = l->ascent = l->descent = l->leading = 0; for (MXERun *r in l->runs) { l->width = fmax(l->width, r->x + r->width); l->ascent = fmax(l->ascent, r->ascent); l->descent = fmax(l->descent, r->descent); l->leading = fmax(l->leading, r->leading); } }
// Spreads the width of each group of glyphs over its characters.
static void edges(MXELine *l, const UniChar *s) {
  for (MXERun *r in l->runs) { if (r->range.location < l->range.location || r->range.location + r->range.length > l->range.location + l->range.length) continue; bool rtl = r->level & 1; double pen = rtl ? r->x + r->width : r->x; CFIndex end = r->range.location + r->range.length;
    for (CFIndex i = 0; i < r->n;) { CFIndex at = r->indices[rtl ? r->n - 1 - i : i], j = i; double w = 0; while (j < r->n && r->indices[rtl ? r->n - 1 - j : j] == at) w += r->advances[rtl ? r->n - 1 - j++ : j++].width; CFIndex to = j < r->n ? r->indices[rtl ? r->n - 1 - j : j] : end; if (to <= at) to = at + 1; if (rtl) w = -w;
      int parts = 0; for (CFIndex k = at; k < to; k++) { uint32_t c = s[k - l->range.location]; parts += k == at || !((c >= 0xDC00 && c < 0xE000) || c == 0x200D || (c >= 0xFE00 && c < 0xFE10) || mark(c)); }
      int q = -1; for (CFIndex k = at; k < to && k < end; k++) { uint32_t c = s[k - l->range.location]; q += k == at || !((c >= 0xDC00 && c < 0xE000) || c == 0x200D || (c >= 0xFE00 && c < 0xFE10) || mark(c)); l->lead[k - l->range.location] = pen + w * q / parts; l->trail[k - l->range.location] = pen + w * (q + 1) / parts; } pen += w; i = j; } }
}
static double next_tab(NSParagraphStyle *p, double x, CTTextAlignment *a) { *a = 0; for (NSTextTab *t in p ? p->_tabs : nil) if (t->_location > x + 0.01) { *a = t->_alignment; return t->_location; } double by = p && p->_interval > 0 ? p->_interval : 28; return (floor(x / by + 1e-6) + 1) * by; }
static MXELine *make_line(NSAttributedString *text, CFRange range, double offset, int level, double extra, NSString *all) {
  MXELine *l = [[[MXELine alloc] init] autorelease]; l->text = [text retain]; l->range = range; CFIndex n = range.length; l->lead = calloc((size_t)n + 1, sizeof(CGFloat)); l->trail = calloc((size_t)n + 1, sizeof(CGFloat)); l->base = level & 1; l->runs = [[NSArray alloc] init]; if (n <= 0) return l;
  UniChar *s = malloc((size_t)n * sizeof *s); [all getCharacters:s range:NSMakeRange((NSUInteger)range.location, (NSUInteger)n)]; NSParagraphStyle *style = [text attribute:K(kCTParagraphStyleAttributeName) atIndex:(NSUInteger)range.location effectiveRange:NULL];
  CFIndex end = n; while (end && blank(s[end - 1])) end--; // spaces at the end do not grow
  UBiDiLevel *levels = NULL; UErrorCode e = 0; UBiDi *bidi = NULL; bool simple = !(level & 1); for (CFIndex i = 0; i < n && simple; i++) simple = s[i] < 0x590; if (!simple && level >= 0) { bidi = ubidi_open(); ubidi_setPara(bidi, (const UChar *)s, (int32_t)n, (UBiDiLevel)level, NULL, &e); levels = (UBiDiLevel *)ubidi_getLevels(bidi, &e); if (U_FAILURE(e)) levels = NULL; }
  Piece *p = NULL; size_t count = 0, room = 0; NSFont *plain = nil;
  for (CFIndex i = 0; i < n;) {
    NSRange r; NSDictionary *a = [text attributesAtIndex:(NSUInteger)(range.location + i) effectiveRange:&r]; CFIndex to = MIN(n, (CFIndex)NSMaxRange(r) - range.location); NSFont *want = [a objectForKey:K(kCTFontAttributeName)]; if (![want isKindOfClass:[NSFont class]]) { if (!plain) plain = [(id)CTFontCreateWithName(CFSTR("Helvetica"), 12, NULL) autorelease]; want = plain; }
    bool fresh = true; NSFont *font = want; int script = USCRIPT_COMMON; while (i < to) {
      CFIndex at = i; uint32_t c = next_char(s, &i, to); int lv = levels ? levels[at] : MAX(level, 0) & 1, sc = script; int own = script_of(c); if (own > USCRIPT_INHERITED) sc = own == USCRIPT_KATAKANA ? USCRIPT_HIRAGANA : own;
      NSFont *f = want; bool added = mark(c) || c == 0x200D || (c >= 0xFE00 && c < 0xFE10) || (c >= 0x1F3FB && c <= 0x1F3FF); if (ignorable(c) || (added && !fresh && (_MXEFontGlyph(font->_face->font, c) || font != want))) f = font; else if (!_MXEFontGlyph(want->_face->font, c) && !blank(c)) f = _MXEFontGlyph(font->_face->font, c) ? font : font_for(want, c);
      bool tab = c == '\t', delegate = [a objectForKey:K(kCTRunDelegateAttributeName)] != nil; Piece *q = count ? p + count - 1 : NULL; bool split = fresh || !q || q->level != lv || (f != font && ![f isEqual:font]) || (script > USCRIPT_INHERITED && sc != script) || tab || (q->to == at && s[q->from] == '\t') || (delegate && c == 0xFFFC);
      if (split) { if (own <= USCRIPT_INHERITED && !(q && !fresh && q->level == lv && f == font)) sc = USCRIPT_COMMON; if (count == room) p = realloc(p, (room = room * 2 + 16) * sizeof *p); p[count++] = (Piece){at, i, lv, sc, f, a}; } else { q->to = i; if (q->script <= USCRIPT_INHERITED) q->script = sc; } fresh = false; font = f; script = sc;
    }
  }
  int32_t *order = malloc(count * sizeof *order); UBiDiLevel *lv = malloc(count); for (size_t i = 0; i < count; i++) lv[i] = (UBiDiLevel)p[i].level; ubidi_reorderVisual(lv, (int32_t)count, order); NSMutableArray *runs = [NSMutableArray array]; double x = 0;
  for (size_t i = 0; i < count; i++) {
    const Piece *q = p + order[i]; MXERun *r = make_run(q, s, range.location, x, extra, end);
    if (s[q->from] == '\t' && r->n) { CTTextAlignment how; double to = next_tab(style, offset + x, &how), after = 0; if (how == kCTTextAlignmentRight || how == kCTTextAlignmentCenter) for (size_t j = i + 1; j < count && s[p[order[j]].from] != '\t'; j++) after += make_run(p + order[j], s, range.location, 0, extra, end)->width; if (how == kCTTextAlignmentCenter) after /= 2; r->width = r->advances[0].width = fmax(0, to - offset - x - after); }
    [runs addObject:r]; x += r->width;
  }
  [l->runs release]; l->runs = [runs copy]; measure(l); edges(l, s); for (CFIndex i = n; i > end; i--) l->trailing += fabs(l->trail[i - 1] - l->lead[i - 1]); free(order); free(lv); free(p); free(s); if (bidi) ubidi_close(bidi); return l;
}
// The direction of the paragraph that `at` belongs to: a set one, or that of its first letter.
static int direction(NSAttributedString *t, NSString *s, CFIndex at) { if (at >= (CFIndex)[s length]) return 0; NSParagraphStyle *p = [t attribute:K(kCTParagraphStyleAttributeName) atIndex:(NSUInteger)at effectiveRange:NULL]; if (p && p->_direction >= 0) return p->_direction; NSRange r = [s paragraphRangeForRange:NSMakeRange((NSUInteger)at, 0)]; for (NSUInteger i = r.location; i < NSMaxRange(r) && i < r.location + 4096; i++) { uint32_t c = [s characterAtIndex:i]; if (c >= 0xD800 && c < 0xDC00 && i + 1 < NSMaxRange(r)) c = 0x10000 + ((c - 0xD800) << 10) + ([s characterAtIndex:++i] - 0xDC00u); int d = u_charDirection((UChar32)c); if (d == U_LEFT_TO_RIGHT) return 0; if (d == U_RIGHT_TO_LEFT || d == U_RIGHT_TO_LEFT_ARABIC) return 1; } return 0; }
CTLineRef CTLineCreateWithAttributedString(CFAttributedStringRef s) { if (!s) return NULL; @autoreleasepool { NSAttributedString *t = [[(id)s copy] autorelease]; NSString *a = [t string]; return (CTLineRef)[make_line(t, CFRangeMake(0, (CFIndex)[a length]), 0, direction(t, a, 0), 0, a) retain]; } }
CFIndex CTLineGetGlyphCount(CTLineRef l) { CFIndex n = 0; if (l) for (MXERun *r in L(l)->runs) n += r->n; return n; }
CFArrayRef CTLineGetGlyphRuns(CTLineRef l) { return l ? (CFArrayRef)L(l)->runs : NULL; }
CFRange CTLineGetStringRange(CTLineRef l) { return l ? L(l)->range : CFRangeMake(0, 0); }
double CTLineGetTrailingWhitespaceWidth(CTLineRef l) { return l ? L(l)->trailing : 0; }
double CTLineGetTypographicBounds(CTLineRef l, CGFloat *a, CGFloat *d, CGFloat *g) { if (a) *a = l ? L(l)->ascent : 0; if (d) *d = l ? L(l)->descent : 0; if (g) *g = l ? L(l)->leading : 0; return l ? L(l)->width : 0; }
double CTLineGetPenOffsetForFlush(CTLineRef l, CGFloat f, double w) { return l ? fmax(0, (w - (L(l)->width - L(l)->trailing)) * fmin(1, fmax(0, f))) : 0; }
void CTLineDraw(CTLineRef l, CGContextRef c) { if (l) for (MXERun *r in L(l)->runs) CTRunDraw((CTRunRef)r, c, CFRangeMake(0, 0)); }
CGRect CTLineGetImageBounds(CTLineRef l, CGContextRef c) { CGRect all = CGRectNull; if (l) for (MXERun *r in L(l)->runs) all = CGRectUnion(all, CTRunGetImageBounds((CTRunRef)r, c, CFRangeMake(0, 0))); return all; }
CGRect CTLineGetBoundsWithOptions(CTLineRef l, CTLineBoundsOptions o) { if (!l) return CGRectNull; if (o & kCTLineBoundsUseGlyphPathBounds) return CTLineGetImageBounds(l, NULL); double below = L(l)->descent + (o & kCTLineBoundsExcludeTypographicLeading ? 0 : L(l)->leading); return CGRectMake(0, -below, L(l)->width, L(l)->ascent + below); }
CGFloat CTLineGetOffsetForStringIndex(CTLineRef cf, CFIndex i, CGFloat *second) { if (second) *second = 0; if (!cf) return 0; MXELine *l = L(cf); i -= l->range.location; CFIndex n = l->range.length; CGFloat v = n <= 0 ? 0 : i >= n ? (l->base ? 0 : l->width) : l->lead[MAX(i, 0)]; if (second) *second = i > 0 && i < n && fabs(l->trail[i - 1] - v) > 0.01 && l->lead[i - 1] != l->lead[i] ? l->trail[i - 1] : v; return v; }
CFIndex CTLineGetStringIndexForPosition(CTLineRef cf, CGPoint p) {
  if (!cf) return kCFNotFound; MXELine *l = L(cf); CFIndex n = l->range.length, best = 0; double least = INFINITY; if (n <= 0) return l->range.location;
  for (CFIndex i = 0; i < n; i++) { double a = fabs(p.x - l->lead[i]), b = fabs(p.x - l->trail[i]); if (a < least && (!i || l->lead[i] != l->lead[i - 1])) { least = a; best = i; } if (b < least) { least = b; best = i + 1; while (best < n && l->lead[best] == l->lead[i] && l->trail[best] == l->trail[i]) best++; } } return l->range.location + best;
}
void CTLineEnumerateCaretOffsets(CTLineRef cf, void (^b)(double, CFIndex, bool, bool *)) { if (!cf) return; MXELine *l = L(cf); bool stop = false; for (CFIndex i = 0; i < l->range.length && !stop; i++) { b(l->lead[i], l->range.location + i, true, &stop); if (!stop) b(l->trail[i], l->range.location + i, false, &stop); } }
// Puts lines side by side. Characters that are left out lie at the edge of the token.
static MXELine *side_by_side(MXELine *whole, MXELine *a, MXELine *token, MXELine *b) {
  MXELine *l = [[[MXELine alloc] init] autorelease]; l->text = [whole->text retain]; l->range = whole->range; l->base = whole->base; l->lead = calloc((size_t)l->range.length + 1, sizeof(CGFloat)); l->trail = calloc((size_t)l->range.length + 1, sizeof(CGFloat)); NSMutableArray *runs = [NSMutableArray array]; double x = 0, gap = 0; MXELine *parts[3]; int order[3] = {0, 1, 2}; parts[0] = a; parts[1] = token; parts[2] = b; if (whole->base) { order[0] = 2; order[2] = 0; } double starts[3] = {0, 0, 0};
  for (int k = 0; k < 3; k++) { MXELine *p = parts[order[k]]; starts[order[k]] = x; if (order[k] == 1) gap = x; if (!p) continue; for (MXERun *r in p->runs) { MXERun *c = [[[MXERun alloc] init] autorelease]; size_t n = (size_t)MAX(r->n, 1); c->font = [r->font retain]; c->attributes = [r->attributes retain]; c->n = r->n; c->range = r->range; c->level = r->level; c->x = r->x + x; c->width = r->width; c->ascent = r->ascent; c->descent = r->descent; c->leading = r->leading;
#define TWIN(f) c->f = malloc(n * sizeof *c->f); memcpy(c->f, r->f, (size_t)r->n * sizeof *c->f);
      TWIN(glyphs) TWIN(at) TWIN(advances) TWIN(indices) for (CFIndex i = 0; i < c->n; i++) c->at[i].x += x; [runs addObject:c]; } x += p->width; }
  for (CFIndex i = 0; i < l->range.length; i++) l->lead[i] = l->trail[i] = gap; for (int k = 0; k < 3; k += 2) if (parts[k]) for (CFIndex i = 0; i < parts[k]->range.length; i++) { CFIndex j = parts[k]->range.location + i - l->range.location; l->lead[j] = parts[k]->lead[i] + starts[k]; l->trail[j] = parts[k]->trail[i] + starts[k]; }
  l->runs = [runs copy]; measure(l); return l;
}
CTLineRef CTLineCreateTruncatedLine(CTLineRef cf, double width, CTLineTruncationType t, CTLineRef token) {
  if (!cf) return NULL; MXELine *l = L(cf); if (l->width - l->trailing <= width) return CFRetain(cf); double left = width - (token ? L(token)->width : 0); if (left < 0) return NULL;
  @autoreleasepool { NSString *s = [l->text string]; CFIndex n = l->range.length, a = 0, b = n; double head = t == kCTLineTruncationStart ? 0 : t == kCTLineTruncationEnd ? left : left / 2, x = 0;
#define WIDE(i) fabs(l->trail[i] - l->lead[i])
#define WHOLE(i) (NSUInteger)[s rangeOfComposedCharacterSequenceAtIndex:(NSUInteger)(l->range.location + (i))].location
    while (a < n && x + WIDE(a) <= head) { x += WIDE(a); a++; } if (a < n) a = MAX(0, (CFIndex)WHOLE(a) - l->range.location); double tail = t == kCTLineTruncationEnd ? 0 : left - x, y = 0; if (t != kCTLineTruncationEnd) { while (b > a && y + WIDE(b - 1) <= tail) { b--; y += WIDE(b); } while (b < n && (CFIndex)WHOLE(b) - l->range.location != b) b++; }
    MXELine *first = make_line(l->text, CFRangeMake(l->range.location, a), 0, l->base, 0, s), *last = make_line(l->text, CFRangeMake(l->range.location + b, n - b), 0, l->base, 0, s); return (CTLineRef)[side_by_side(l, first, L(token), last) retain]; }
}
CTLineRef CTLineCreateJustifiedLine(CTLineRef cf, CGFloat factor, double width) {
  if (!cf) return NULL; MXELine *l = L(cf); double free = (width - (l->width - l->trailing)) * fmin(1, factor); if (factor <= 0) return CFRetain(cf); if (free < 0) return NULL; @autoreleasepool { NSString *s = [l->text string]; CFIndex end = l->range.location + l->range.length, spaces = 0; while (end > l->range.location && blank([s characterAtIndex:(NSUInteger)end - 1])) end--; for (CFIndex i = l->range.location; i < end; i++) spaces += blank([s characterAtIndex:(NSUInteger)i]); if (!spaces) return CFRetain(cf); return (CTLineRef)[make_line(l->text, l->range, 0, l->base, free / spaces, s) retain]; }
}

// ---- Where lines end

enum { WORD = 1, CLUSTER = 2, HARD = 4, BLANK = 8, TAB = 16 };
@interface MXETypesetter : NSObject { @public NSAttributedString *text; NSString *string; CFIndex n; float *widths; uint8_t *flags; int forced; }
@end
@implementation MXETypesetter
TYPE_ID(CTTypesetter)
- (void)dealloc { [text release]; [string release]; free(widths); free(flags); [super dealloc]; }
@end
#define TS(t) ((MXETypesetter *)(t))
static int level_at(MXETypesetter *t, CFIndex i) { return t->forced >= 0 ? t->forced : direction(t->text, t->string, i); }
CTTypesetterRef CTTypesetterCreateWithAttributedStringAndOptions(CFAttributedStringRef a, CFDictionaryRef o) {
  if (!a) return NULL; MXETypesetter *t = [[MXETypesetter alloc] init]; @autoreleasepool {
    t->text = [(id)a copy]; t->string = [[t->text string] copy]; CFIndex n = t->n = (CFIndex)[t->string length]; t->widths = calloc((size_t)n + 1, sizeof(float)); t->flags = calloc((size_t)n + 1, 1); id level = [(id)o objectForKey:K(kCTTypesetterOptionForcedEmbeddingLevel)]; t->forced = level ? [level intValue] & 1 : [[(id)o objectForKey:K(kCTTypesetterOptionDisableBidiProcessing)] boolValue] ? 0 : -1;
    UniChar *s = malloc((size_t)(n + 1) * sizeof *s); [t->string getCharacters:s range:NSMakeRange(0, (NSUInteger)n)]; for (int k = 0; k < 2 && n; k++) { UErrorCode e = 0; UBreakIterator *b = ubrk_open(k ? UBRK_CHARACTER : UBRK_LINE, "en", (const UChar *)s, (int32_t)n, &e); if (U_FAILURE(e)) { for (CFIndex i = 1; i <= n; i++) if (k || (i < n && blank(s[i - 1]) && !blank(s[i]))) t->flags[i] |= k ? CLUSTER : WORD; continue; } for (int32_t i = ubrk_first(b); i != UBRK_DONE; i = ubrk_next(b)) t->flags[i] |= k ? CLUSTER : WORD; ubrk_close(b); }
    for (CFIndex i = 0; i < n; i++) { UniChar c = s[i]; if (blank(c)) t->flags[i] |= BLANK; if (c == '\t') t->flags[i] |= TAB; if (c == '\n' || c == 0x2028 || c == 0x2029 || c == 0x85 || c == 0xB || c == 0xC || (c == '\r' && !(i + 1 < n && s[i + 1] == '\n'))) t->flags[i] |= HARD; }
    for (CFIndex i = 0; i < n;) @autoreleasepool { CFIndex j = i; while (j < n && !(t->flags[j++] & HARD)); MXELine *l = make_line(t->text, CFRangeMake(i, j - i), 0, level_at(t, i), 0, t->string); for (CFIndex k = i; k < j; k++) t->widths[k] = (float)fabs(l->trail[k - i] - l->lead[k - i]); i = j; } free(s); }
  return (CTTypesetterRef)t;
}
CTTypesetterRef CTTypesetterCreateWithAttributedString(CFAttributedStringRef s) { return CTTypesetterCreateWithAttributedStringAndOptions(s, NULL); }
CTLineRef CTTypesetterCreateLineWithOffset(CTTypesetterRef cf, CFRange r, double offset) { if (!cf) return NULL; MXETypesetter *t = TS(cf); if (r.location < 0 || r.location > t->n) return NULL; if (!r.length || r.length > t->n - r.location) r.length = t->n - r.location; @autoreleasepool { return (CTLineRef)[make_line(t->text, r, offset, level_at(t, r.location), 0, t->string) retain]; } }
CTLineRef CTTypesetterCreateLine(CTTypesetterRef t, CFRange r) { return CTTypesetterCreateLineWithOffset(t, r, 0); }
static CFIndex fitting(MXETypesetter *t, CFIndex from, double width, double offset, int kind) {
  double x = 0; CFIndex last = from, cluster = from; NSParagraphStyle *p = from < t->n ? [t->text attribute:K(kCTParagraphStyleAttributeName) atIndex:(NSUInteger)from effectiveRange:NULL] : nil;
  for (CFIndex i = from; i < t->n; i++) { if (t->flags[i] & HARD) return i + 1 - from; double w = t->widths[i]; CTTextAlignment a; if (t->flags[i] & TAB) w = next_tab(p, offset + x, &a) - offset - x; if (!(t->flags[i] & BLANK) && x + w > width + 0.001) { if (last > from) return last - from; if (cluster > from) return cluster - from; for (i++; i < t->n && !(t->flags[i] & CLUSTER); i++); return i - from; } x += w; if (t->flags[i + 1] & kind) last = i + 1; if (t->flags[i + 1] & CLUSTER) cluster = i + 1; } return MAX(0, t->n - from);
}
CFIndex CTTypesetterSuggestLineBreakWithOffset(CTTypesetterRef t, CFIndex from, double w, double o) { return t && from >= 0 ? fitting(TS(t), from, w, o, WORD) : 0; }
CFIndex CTTypesetterSuggestLineBreak(CTTypesetterRef t, CFIndex from, double w) { return CTTypesetterSuggestLineBreakWithOffset(t, from, w, 0); }
CFIndex CTTypesetterSuggestClusterBreakWithOffset(CTTypesetterRef t, CFIndex from, double w, double o) { return t && from >= 0 ? fitting(TS(t), from, w, o, CLUSTER) : 0; }
CFIndex CTTypesetterSuggestClusterBreak(CTTypesetterRef t, CFIndex from, double w) { return CTTypesetterSuggestClusterBreakWithOffset(t, from, w, 0); }

// ---- Frames

@interface MXEFramesetter : NSObject { @public MXETypesetter *typesetter; }
@end
@implementation MXEFramesetter
TYPE_ID(CTFramesetter)
- (void)dealloc { [typesetter release]; [super dealloc]; }
@end
@interface MXEFrame : NSObject { @public CGPathRef path; NSDictionary *attributes; NSArray *lines; CGPoint *origins; CFRange asked, shown; }
@end
@implementation MXEFrame
TYPE_ID(CTFrame)
- (void)dealloc { CGPathRelease(path); [attributes release]; [lines release]; free(origins); [super dealloc]; }
@end
// Fills an area from its upper edge. Origins count from the upper left corner, down is negative.
static CFIndex fill(MXETypesetter *t, CFRange r, double width, double height, NSMutableArray *lines, CGPoint **origins, CGSize *used) {
  double y = 0; CFIndex i = r.location, end = r.location + r.length; size_t room = 0; *used = CGSizeZero; bool start = i == 0 || t->flags[i - 1] & HARD, any = false; double gap = 0;
  while (i < end) @autoreleasepool {
    NSParagraphStyle *p = [t->text attribute:K(kCTParagraphStyleAttributeName) atIndex:(NSUInteger)i effectiveRange:NULL]; int rtl = level_at(t, i); double head = p ? (start ? p->_first : p->_head) : 0, tail = p ? p->_tail : 0, space = (tail > 0 ? fmin(tail, width) : width + tail) - head; if (space < 1) space = 1; int mode = p ? p->_mode : 0;
    CFIndex n; if (mode == kCTLineBreakByCharWrapping) n = fitting(t, i, space, head, CLUSTER); else if (mode >= kCTLineBreakByClipping) n = fitting(t, i, INFINITY, head, WORD); else n = fitting(t, i, space, head, WORD); if (n <= 0) break; if (n > end - i) n = end - i;
    MXELine *l = make_line(t->text, CFRangeMake(i, n), head, rtl, 0, t->string); bool last = t->flags[i + n - 1] & HARD || i + n == t->n; double shown = l->width - l->trailing; int a = p ? p->_alignment : kCTTextAlignmentNatural;
    if (mode >= kCTLineBreakByTruncatingHead && shown > space) { NSAttributedString *dots = [[[NSAttributedString alloc] initWithString:@"\u2026" attributes:[t->text attributesAtIndex:(NSUInteger)i effectiveRange:NULL]] autorelease]; MXELine *token = make_line(dots, CFRangeMake(0, 1), 0, 0, 0, [dots string]), *cut = [(id)CTLineCreateTruncatedLine((CTLineRef)l, space, mode == kCTLineBreakByTruncatingHead ? kCTLineTruncationStart : mode == kCTLineBreakByTruncatingTail ? kCTLineTruncationEnd : kCTLineTruncationMiddle, (CTLineRef)token) autorelease]; if (cut) l = cut; shown = l->width - l->trailing; }
    if (a == kCTTextAlignmentJustified) { if (!last && width < 1e6) { MXELine *j = [(id)CTLineCreateJustifiedLine((CTLineRef)l, 1, space) autorelease]; if (j) l = j; } a = kCTTextAlignmentNatural; } if (a == kCTTextAlignmentNatural) a = rtl ? kCTTextAlignmentRight : kCTTextAlignmentLeft; double flush = width > 1e6 ? 0 : a == kCTTextAlignmentRight ? 1 : a == kCTTextAlignmentCenter ? 0.5 : 0;
    double h = l->ascent + l->descent; if (p) { if (p->_multiple > 0) h *= p->_multiple; if (p->_minimum > 0) h = fmax(h, p->_minimum); if (p->_maximum > 0) h = fmin(h, p->_maximum); } double before = any ? gap + (start && p ? p->_before : 0) : 0, base = y + before + h - l->descent; if (height > 0 && y + before + h > height + 0.001) break;
    if (lines) { [lines addObject:l]; if ([lines count] > room) *origins = realloc(*origins, (room = room * 2 + 16) * sizeof(CGPoint)); (*origins)[[lines count] - 1] = CGPointMake(head + fmax(0, (space - (l->width - l->trailing)) * flush), -base); }
    any = true; y += before + h; gap = fmax(l->leading, p ? p->_least : 0); if (p) gap = fmin(gap, p->_most) + p->_spacing; if (last && p) gap += p->_after; used->width = fmax(used->width, head + shown - (tail < 0 ? tail : 0)); used->height = y; i += n; start = last;
  } return i;
}
CTFramesetterRef CTFramesetterCreateWithTypesetter(CTTypesetterRef t) { if (!t) return NULL; MXEFramesetter *f = [[MXEFramesetter alloc] init]; f->typesetter = [TS(t) retain]; return (CTFramesetterRef)f; }
CTFramesetterRef CTFramesetterCreateWithAttributedString(CFAttributedStringRef s) { CTTypesetterRef t = CTTypesetterCreateWithAttributedString(s); CTFramesetterRef f = CTFramesetterCreateWithTypesetter(t); if (t) CFRelease(t); return f; }
CTTypesetterRef CTFramesetterGetTypesetter(CTFramesetterRef f) { return (CTTypesetterRef)((MXEFramesetter *)f)->typesetter; }
static CFRange within(MXETypesetter *t, CFRange r) { if (r.location < 0) r.location = 0; if (r.location > t->n) r.location = t->n; if (!r.length || r.length > t->n - r.location) r.length = t->n - r.location; return r; }
CTFrameRef CTFramesetterCreateFrame(CTFramesetterRef cf, CFRange r, CGPathRef path, CFDictionaryRef a) {
  if (!cf || !path) return NULL; MXETypesetter *t = ((MXEFramesetter *)cf)->typesetter; MXEFrame *f = [[MXEFrame alloc] init]; f->path = CGPathRetain(path); f->attributes = [(id)a copy]; CGRect b = CGPathGetPathBoundingBox(path); if (CGRectIsNull(b)) b = CGRectZero; f->asked = r = within(t, r); NSMutableArray *l = [NSMutableArray array]; CGSize used; CFIndex end = b.size.height > 0 && b.size.width > 0 ? fill(t, r, b.size.width, b.size.height, l, &f->origins, &used) : r.location; f->shown = CFRangeMake(r.location, end - r.location); f->lines = [l copy]; for (NSUInteger i = 0; i < [l count]; i++) f->origins[i].y += b.size.height; return (CTFrameRef)f;
}
CGSize CTFramesetterSuggestFrameSizeWithConstraints(CTFramesetterRef cf, CFRange r, CFDictionaryRef a, CGSize most, CFRange *fits) { if (!cf) return CGSizeZero; MXETypesetter *t = ((MXEFramesetter *)cf)->typesetter; r = within(t, r); CGSize used; CFIndex end = fill(t, r, most.width > 0 && most.width < 1e7 ? most.width : 1e7, most.height > 0 && most.height < 1e7 ? most.height : 0, nil, NULL, &used); if (fits) *fits = CFRangeMake(r.location, end - r.location); return used; }
#define FR(f) ((MXEFrame *)(f))
CFRange CTFrameGetStringRange(CTFrameRef f) { return FR(f)->asked; }
CFRange CTFrameGetVisibleStringRange(CTFrameRef f) { return FR(f)->shown; }
CGPathRef CTFrameGetPath(CTFrameRef f) { return FR(f)->path; }
CFDictionaryRef CTFrameGetFrameAttributes(CTFrameRef f) { return (CFDictionaryRef)FR(f)->attributes; }
CFArrayRef CTFrameGetLines(CTFrameRef f) { return (CFArrayRef)FR(f)->lines; }
void CTFrameGetLineOrigins(CTFrameRef f, CFRange r, CGPoint *out) { CFIndex n = (CFIndex)[FR(f)->lines count]; if (r.location < 0 || r.location >= n) return; if (!r.length || r.length > n - r.location) r.length = n - r.location; memcpy(out, FR(f)->origins + r.location, (size_t)r.length * sizeof *out); }
void CTFrameDraw(CTFrameRef cf, CGContextRef c) { if (!cf || !c) return; MXEFrame *f = FR(cf); CGRect b = CGPathGetPathBoundingBox(f->path); NSUInteger i = 0; for (id l in f->lines) { CGContextSetTextPosition(c, b.origin.x + f->origins[i].x, b.origin.y + f->origins[i].y); i++; CTLineDraw((CTLineRef)l, c); } }

// For the setters of NSMutableParagraphStyle in AppKit.
void _MXEParagraphSet(CTParagraphStyleRef p, CTParagraphStyleSpecifier s, const void *v) { size_t n; void *f = field((id)p, s, &n); if (f && s != kCTParagraphStyleSpecifierTabStops) memcpy(f, v, n); }
