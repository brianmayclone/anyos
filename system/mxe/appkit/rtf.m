// Texts from RTF files: characters, paragraphs, sizes, bold and italic. Other
// marks are read over. Plain texts too.
#import "view.h"

NAMED(NSDocumentTypeDocumentAttribute, "DocumentType") NAMED(NSPlainTextDocumentType, "NSPlainText") NAMED(NSRTFTextDocumentType, "NSRTF") NAMED(NSHTMLTextDocumentType, "NSHTML")
typedef struct { BOOL skip, bold, italic; int size, uc; } Mark;
static NSFont *font_of(Mark m) { NSFont *f = [NSFont systemFontOfSize:m.size / 2.]; NSFontTraitMask t = (m.bold ? NSBoldFontMask : 0) | (m.italic ? NSItalicFontMask : 0); return t ? [[NSFontManager sharedFontManager] convertFont:f toHaveTrait:t] : f; }
static NSMutableAttributedString *from_rtf(NSData *d) {
  static const char *over[] = {"fonttbl", "colortbl", "stylesheet", "info", "pict", "header", "footer", "listtable", "listoverridetable", "object"}; static const struct { const char *name; unichar c; } sign[] = {{"par", '\n'}, {"line", '\n'}, {"sect", '\n'}, {"page", '\n'}, {"tab", '\t'}, {"emdash", 0x2014}, {"endash", 0x2013}, {"lquote", 0x2018}, {"rquote", 0x2019}, {"ldblquote", 0x201c}, {"rdblquote", 0x201d}, {"bullet", 0x2022}, {"cell", '\t'}, {"row", '\n'}};
  const char *s = [d bytes], *end = s + [d length]; Mark stack[64] = {{.size = 24, .uc = 1}}; int depth = 0, drop = 0; __block Mark now = stack[0]; NSMutableAttributedString *all = [[[NSMutableAttributedString alloc] init] autorelease]; NSMutableString *run = [NSMutableString string];
  void (^flush)(void) = ^{ if ([run length]) { [all appendAttributedString:[[[NSAttributedString alloc] initWithString:run attributes:[NSDictionary dictionaryWithObjectsAndKeys:font_of(now), NSFontAttributeName, [NSColor labelColor], NSForegroundColorAttributeName, nil]] autorelease]]; [run setString:@""]; } };
#define PUT(c) do { if (drop > 0) drop--; else if (!now.skip) { unichar u_ = (c); [run appendString:[NSString stringWithCharacters:&u_ length:1]]; } } while (0)
  while (s < end) {
    char c = *s++; if (c == '\r' || c == '\n' || !c) continue; if (c == '{') { flush(); if (depth >= 63) return nil; stack[depth++] = now; continue; } if (c == '}') { flush(); if (!depth) break; now = stack[--depth]; continue; } if (c != '\\') { PUT((unsigned char)c); continue; } if (s == end) break; c = *s++;
    if (c == '\'') { if (end - s < 2) break; char h[3] = {s[0], s[1], 0}; s += 2; char b = (char)strtol(h, NULL, 16); NSString *t = [[[NSString alloc] initWithBytes:&b length:1 encoding:NSWindowsCP1252StringEncoding] autorelease]; if ([t length]) PUT([t characterAtIndex:0]); continue; }
    if (c == '\n' || c == '\r') { PUT('\n'); continue; } if (c == '~') { PUT(0xa0); continue; } if (c == '*') { now.skip = YES; continue; } if (!((c | 32) >= 'a' && (c | 32) <= 'z')) { if (c == '\\' || c == '{' || c == '}') PUT(c); continue; }
    char name[33] = {c}; int n = 1; while (s < end && ((*s | 32) >= 'a' && (*s | 32) <= 'z')) { if (n < 32) name[n++] = *s; s++; } BOOL minus = NO, given = NO; long v = 0; if (s < end && *s == '-') { minus = YES; s++; } while (s < end && *s >= '0' && *s <= '9') { if (v < 1000000) v = v * 10 + *s - '0'; given = YES; s++; } if (minus) v = -v; if (s < end && *s == ' ') s++;
#define IS(x) (!strcmp(name, x))
    if (IS("u")) { drop = 0; PUT((unichar)v); drop = now.uc; } else if (IS("uc")) now.uc = given && v >= 0 && v < 9 ? (int)v : 1; else if (IS("b")) { flush(); now.bold = !given || v; } else if (IS("i")) { flush(); now.italic = !given || v; } else if (IS("fs")) { flush(); now.size = v >= 8 && v <= 400 ? (int)v : 24; } else if (IS("plain")) { flush(); now.bold = now.italic = NO; now.size = 24; }
    else if (IS("bin")) { if (v > 0) s += MIN(v, end - s); } else { for (size_t i = 0; i < sizeof over / sizeof *over; i++) if (IS(over[i])) now.skip = YES; for (size_t i = 0; i < sizeof sign / sizeof *sign; i++) if (IS(sign[i].name)) { drop = 0; PUT(sign[i].c); } }
  }
  flush(); return all;
}
@implementation NSAttributedString (NSAttributedStringDocumentFormats)
- (id)initWithData:(NSData *)d options:(NSDictionary *)o documentAttributes:(NSDictionary **)a error:(NSError **)e {
  NSAttributedString *t = nil; BOOL rich = [d length] > 5 && !memcmp([d bytes], "{\\rtf", 5); if (rich) t = from_rtf(d); else if (d) { NSString *s = [[[NSString alloc] initWithData:d encoding:NSUTF8StringEncoding] autorelease]; if (!s) s = [[[NSString alloc] initWithData:d encoding:NSWindowsCP1252StringEncoding] autorelease]; if (s) t = [[[NSAttributedString alloc] initWithString:s attributes:[NSDictionary dictionaryWithObject:[NSFont systemFontOfSize:12] forKey:NSFontAttributeName]] autorelease]; }
  if (!t) { if (e) *e = [NSError errorWithDomain:NSCocoaErrorDomain code:256 userInfo:nil]; [self release]; return nil; } if (a) *a = [NSDictionary dictionaryWithObject:rich ? NSRTFTextDocumentType : NSPlainTextDocumentType forKey:NSDocumentTypeDocumentAttribute]; return [self initWithAttributedString:t];
}
- (id)initWithURL:(NSURL *)u options:(NSDictionary *)o documentAttributes:(NSDictionary **)a error:(NSError **)e { NSData *d = [NSData dataWithContentsOfURL:u options:0 error:e]; if (!d) { [self release]; return nil; } return [self initWithData:d options:o documentAttributes:a error:e]; }
- (id)initWithRTF:(NSData *)d documentAttributes:(NSDictionary **)a { return [self initWithData:d options:nil documentAttributes:a error:NULL]; } - (id)initWithPath:(NSString *)p documentAttributes:(NSDictionary **)a { return [self initWithURL:[NSURL fileURLWithPath:p] options:nil documentAttributes:a error:NULL]; }
@end

@implementation NSFontManager { __weak id _target, _delegate; SEL _action; NSFont *_chosen; }
+ (NSFontManager *)sharedFontManager { static NSFontManager *m; if (!m) m = [[self alloc] init]; return m; } - (id)target { return _target; } - (void)setTarget:(id)t { _target = t; } - (id)delegate { return _delegate; } - (void)setDelegate:(id)d { _delegate = d; } - (SEL)action { return _action; } - (void)setAction:(SEL)a { _action = a; } - (NSFont *)selectedFont { return _chosen; } - (void)setSelectedFont:(NSFont *)f isMultiple:(BOOL)y { [_chosen autorelease]; _chosen = [f retain]; }
- (NSArray *)availableFonts {
  NSMutableArray *all = [NSMutableArray array]; for (NSString *family in [self availableFontFamilies]) for (NSArray *one in [self availableMembersOfFontFamily:family]) [all addObject:[one objectAtIndex:0]]; return all;
}
- (NSArray *)availableFontFamilies { return [(NSArray *)CTFontManagerCopyAvailableFontFamilyNames() autorelease]; } - (NSFont *)convertFont:(NSFont *)f { return f; } - (NSFont *)convertFont:(NSFont *)f toSize:(CGFloat)s { NSFont *n = [NSFont fontWithName:[f fontName] size:s]; return n ? n : f; }
- (NSFont *)_font:(NSFont *)f on:(CTFontSymbolicTraits)on of:(CTFontSymbolicTraits)of { CTFontRef n = CTFontCreateCopyWithSymbolicTraits((CTFontRef)f, 0, NULL, on, of); return n ? [(NSFont *)n autorelease] : f; }
static CTFontSymbolicTraits traits(NSFontTraitMask t) { return (t & NSItalicFontMask ? kCTFontItalicTrait : 0) | (t & NSBoldFontMask ? kCTFontBoldTrait : 0) | (t & NSFixedPitchFontMask ? kCTFontMonoSpaceTrait : 0); }
- (NSFont *)convertFont:(NSFont *)f toHaveTrait:(NSFontTraitMask)t { return [self _font:f on:traits(t) of:traits(t) | (t & NSUnboldFontMask ? kCTFontBoldTrait : 0) | (t & NSUnitalicFontMask ? kCTFontItalicTrait : 0)]; } - (NSFont *)convertFont:(NSFont *)f toNotHaveTrait:(NSFontTraitMask)t { return [self _font:f on:0 of:traits(t)]; }
- (NSFontTraitMask)traitsOfFont:(NSFont *)f { CTFontSymbolicTraits t = CTFontGetSymbolicTraits((CTFontRef)f); return (t & kCTFontItalicTrait ? NSItalicFontMask : 0) | (t & kCTFontBoldTrait ? NSBoldFontMask : 0) | (t & kCTFontMonoSpaceTrait ? NSFixedPitchFontMask : 0); }
- (NSFont *)fontWithFamily:(NSString *)n traits:(NSFontTraitMask)t weight:(NSInteger)w size:(CGFloat)s { NSFont *f = [NSFont fontWithName:n size:s]; return f ? [self convertFont:f toHaveTrait:t | (w >= 9 ? NSBoldFontMask : 0)] : nil; }
@end

@implementation NSFontManager (Members)
- (NSInteger)weightOfFont:(NSFont *)f { return [self traitsOfFont:f] & NSBoldFontMask ? 9 : 5; }
// Each one: the name of the font, that of the style, its weight and its traits.
- (NSArray *)availableMembersOfFontFamily:(NSString *)family {
  if (!family) return nil; // Chromium passes on a family that it did not find.
  CTFontDescriptorRef d = CTFontDescriptorCreateWithAttributes((CFDictionaryRef)[NSDictionary dictionaryWithObject:family forKey:(id)kCTFontFamilyNameAttribute]);
  NSArray *all = [(NSArray *)CTFontDescriptorCreateMatchingFontDescriptors(d, NULL) autorelease];
  NSMutableArray *members = [NSMutableArray array];
  CFRelease(d);
  for (id one in all) {
    CTFontRef f = CTFontCreateWithFontDescriptor((CTFontDescriptorRef)one, 12, NULL);
    if (!f) continue;
    NSString *style = [(NSString *)CTFontCopyName(f, kCTFontStyleNameKey) autorelease];
    [members addObject:[NSArray arrayWithObjects:[(NSFont *)f fontName], style ? style : @"Regular", [NSNumber numberWithInteger:[self weightOfFont:(NSFont *)f]], [NSNumber numberWithUnsignedInteger:[self traitsOfFont:(NSFont *)f]], nil]];
    CFRelease(f);
  }
  return [members count] ? members : nil;
}
@end
