// The installed fonts, how a program finds one, and what it can ask.
#import "text.h"
#include <dirent.h>

#define NAME(k, v) const CFStringRef k = CFSTR(v);
NAME(kCTFontNameAttribute, "NSFontNameAttribute") NAME(kCTFontDisplayNameAttribute, "NSFontVisibleNameAttribute") NAME(kCTFontFamilyNameAttribute, "NSFontFamilyAttribute") NAME(kCTFontStyleNameAttribute, "NSFontFaceAttribute") NAME(kCTFontTraitsAttribute, "NSCTFontTraitsAttribute")
NAME(kCTFontVariationAttribute, "NSCTFontVariationAttribute") NAME(kCTFontSizeAttribute, "NSFontSizeAttribute") NAME(kCTFontMatrixAttribute, "NSCTFontMatrixAttribute") NAME(kCTFontCascadeListAttribute, "NSCTFontCascadeListAttribute") NAME(kCTFontCharacterSetAttribute, "NSCTFontCharacterSetAttribute")
NAME(kCTFontLanguagesAttribute, "NSCTFontLanguagesAttribute") NAME(kCTFontBaselineAdjustAttribute, "NSCTFontBaselineAdjustAttribute") NAME(kCTFontFeaturesAttribute, "NSCTFontFeaturesAttribute") NAME(kCTFontFeatureSettingsAttribute, "NSCTFontFeatureSettingsAttribute") NAME(kCTFontFixedAdvanceAttribute, "NSCTFontFixedAdvanceAttribute")
NAME(kCTFontOrientationAttribute, "NSCTFontOrientationAttribute") NAME(kCTFontFormatAttribute, "NSCTFontFormatAttribute") NAME(kCTFontRegistrationScopeAttribute, "NSCTFontRegistrationScopeAttribute") NAME(kCTFontPriorityAttribute, "NSCTFontPriorityAttribute") NAME(kCTFontEnabledAttribute, "NSCTFontEnabledAttribute") NAME(kCTFontURLAttribute, "NSCTFontFileURLAttribute")
NAME(kCTFontSymbolicTrait, "NSCTFontSymbolicTrait") NAME(kCTFontWeightTrait, "NSCTFontWeightTrait") NAME(kCTFontWidthTrait, "NSCTFontProportionTrait") NAME(kCTFontSlantTrait, "NSCTFontSlantTrait")
NAME(kCTFontCopyrightNameKey, "CTFontCopyrightName") NAME(kCTFontFamilyNameKey, "CTFontFamilyName") NAME(kCTFontSubFamilyNameKey, "CTFontSubFamilyName") NAME(kCTFontStyleNameKey, "CTFontSubFamilyName") NAME(kCTFontUniqueNameKey, "CTFontUniqueName") NAME(kCTFontFullNameKey, "CTFontFullName") NAME(kCTFontVersionNameKey, "CTFontVersionName")
NAME(kCTFontPostScriptNameKey, "CTFontPostScriptName") NAME(kCTFontTrademarkNameKey, "CTFontTrademarkName") NAME(kCTFontManufacturerNameKey, "CTFontManufacturerName") NAME(kCTFontDesignerNameKey, "CTFontDesignerName") NAME(kCTFontDescriptionNameKey, "CTFontDescriptionName") NAME(kCTFontVendorURLNameKey, "CTFontVendorURLName")
NAME(kCTFontDesignerURLNameKey, "CTFontDesignerURLName") NAME(kCTFontLicenseNameKey, "CTFontLicenseNameName") NAME(kCTFontLicenseURLNameKey, "CTFontLicenseURLName") NAME(kCTFontSampleTextNameKey, "CTFontSampleTextName") NAME(kCTFontPostScriptCIDNameKey, "CTFontPostScriptCIDName")
NAME(kCTFontVariationAxisIdentifierKey, "NSCTVariationAxisIdentifier") NAME(kCTFontVariationAxisMinimumValueKey, "NSCTVariationAxisMinimumValue") NAME(kCTFontVariationAxisMaximumValueKey, "NSCTVariationAxisMaximumValue") NAME(kCTFontVariationAxisDefaultValueKey, "NSCTVariationAxisDefaultValue") NAME(kCTFontVariationAxisNameKey, "NSCTVariationAxisName") NAME(kCTFontVariationAxisHiddenKey, "NSCTVariationAxisHidden")
NAME(kCTFontOpenTypeFeatureTag, "CTFeatureOpenTypeTag") NAME(kCTFontOpenTypeFeatureValue, "CTFeatureOpenTypeValue") NAME(kCTFontFeatureTypeIdentifierKey, "CTFeatureTypeIdentifier") NAME(kCTFontFeatureTypeNameKey, "CTFeatureTypeName") NAME(kCTFontFeatureTypeExclusiveKey, "CTFeatureTypeExclusive") NAME(kCTFontFeatureTypeSelectorsKey, "CTFeatureTypeSelectors")
NAME(kCTFontFeatureSelectorIdentifierKey, "CTFeatureSelectorIdentifier") NAME(kCTFontFeatureSelectorNameKey, "CTFeatureSelectorName") NAME(kCTFontFeatureSelectorDefaultKey, "CTFeatureSelectorDefault") NAME(kCTFontFeatureSelectorSettingKey, "CTFeatureSelectorSetting")
NAME(kCTFontManagerErrorDomain, "com.apple.CoreText.CTFontManagerErrorDomain") NAME(kCTFontManagerErrorFontURLsKey, "CTFontManagerErrorFontURLs") NAME(kCTFontManagerRegisteredFontsChangedNotification, "CTFontManagerFontChangedNotification") NAME(kCTFontCollectionRemoveDuplicatesOption, "NSCTFontCollectionRemoveDuplicatesOption")
#define K(k) ((id)(k))
CF_TYPE(CTFont) CF_TYPE(CTFontDescriptor) CF_TYPE(CTFontCollection)
uint32_t CTGetCoreTextVersion(void) { return 0x000C0000; }

static int be16(const uint8_t *p, size_t n, size_t at) { return p && at + 2 <= n ? p[at] << 8 | p[at + 1] : 0; }
#define TABLE(f, a, b, c, d) size_t len; const uint8_t *t = _MXEFontTable(f, FTAG(a, b, c, d), &len)

// ---- What is installed

@implementation MXEFace
- (void)dealloc { [path release]; [family release]; [style release]; [name release]; [full release]; CGFontRelease(font); if (characters) CFRelease(characters); [super dealloc]; }
@end
static MXEFace *make_face(CGFontRef f, NSString *path, int index) {
  MXEFace *x = [[[MXEFace alloc] init] autorelease]; x->font = CGFontRetain(f); x->path = [path copy]; x->index = index;
  NSString *(^get)(int, int) = ^(int a, int b) { NSString *s = (id)_MXEFontCopyName(f, a); if (![s length]) { [s release]; s = (id)_MXEFontCopyName(f, b); } return s; };
  x->family = get(16, 1); x->style = get(17, 2); x->name = get(6, 4); x->full = get(4, 6); if (!x->family) x->family = [(x->name ? x->name : @"Font") retain]; if (!x->style) x->style = [@"Regular" retain]; if (!x->name) x->name = [x->family retain]; if (!x->full) x->full = [x->name retain];
  { TABLE(f, 'O','S','/','2'); int sel = be16(t, len, 62); x->weight = be16(t, len, 4); x->width = be16(t, len, 6); x->italic = (sel & 0x201) != 0; x->mono = t && len > 42 && t[32] == 2 && t[35] == 9; if (!t) { x->weight = 400; x->width = 5; } if (x->weight < 100 || x->weight > 1000) x->weight = sel & 32 ? 700 : 400; }
  { TABLE(f, 'p','o','s','t'); if (be16(t, len, 12) || be16(t, len, 14)) x->mono = YES; } if (CGFontGetItalicAngle(f) != 0) x->italic = YES;
  { TABLE(f, 'C','B','D','T'); x->color = t != NULL; } return x;
}
static NSArray *faces_in(NSData *d, NSString *path) {
  NSMutableArray *a = [NSMutableArray array]; const uint8_t *p = [d bytes]; NSUInteger n = [d length]; if (n < 12) return a; int count = !memcmp(p, "ttcf", 4) ? MIN(256, (int)(p[8] << 24 | p[9] << 16 | p[10] << 8 | p[11])) : 1;
  for (int i = 0; i < count; i++) { CGFontRef f = _MXEFontCreate((CFDataRef)d, i); if (f) [a addObject:make_face(f, path, i)]; CGFontRelease(f); } return a;
}
static NSArray *faces_at(NSString *path) { NSData *d = [NSData dataWithContentsOfFile:path options:NSDataReadingMappedIfSafe error:NULL]; return d ? faces_in(d, path) : [NSArray array]; }
static NSMutableArray *installed;
static NSRecursiveLock *lock;
static void scan(NSString *folder, int depth) {
  for (NSString *n in [[[NSFileManager defaultManager] contentsOfDirectoryAtPath:folder error:NULL] sortedArrayUsingSelector:@selector(compare:)]) {
    NSString *p = [folder stringByAppendingPathComponent:n], *e = [[n pathExtension] lowercaseString]; if ([n hasPrefix:@"."]) continue;
    if ([e isEqual:@"ttf"] || [e isEqual:@"otf"] || [e isEqual:@"ttc"] || [e isEqual:@"otc"]) { for (MXEFace *f in faces_at(p)) { BOOL known = NO; for (MXEFace *o in installed) known |= [o->name isEqual:f->name]; if (!known) [installed addObject:f]; } } else if (depth && ![e length]) scan(p, depth - 1);
  }
}
static CGFontRef named(CFStringRef n);
static NSArray *all(void) {
  static dispatch_once_t once; dispatch_once(&once, ^{
    lock = [[NSRecursiveLock alloc] init]; installed = [[NSMutableArray alloc] init]; NSString *more = [[[NSProcessInfo processInfo] environment] objectForKey:@"MXE_FONTS"];
    @autoreleasepool { if (more) scan(more, 1); for (NSString *d in [NSArray arrayWithObjects:@"/System/fonts", @"/Library/Fonts", [NSHomeDirectory() stringByAppendingPathComponent:@"Library/Fonts"], nil]) scan(d, 2); }
  });
  [lock lock]; NSArray *a = [[installed copy] autorelease]; [lock unlock]; return a;
}
__attribute__((constructor)) static void start(void) { _MXEFontNamed = named; }

// ---- Finding a font

typedef struct { int weight; BOOL italic, mono, styled; } Want;
static NSString *plain(NSString *s) { NSMutableString *m = [[[s lowercaseString] mutableCopy] autorelease]; for (NSString *c in [NSArray arrayWithObjects:@" ", @"-", @"_", @".", nil]) [m replaceOccurrencesOfString:c withString:@"" options:0 range:NSMakeRange(0, [m length])]; return m; }
static void read_style(NSString *s, Want *w) {
  static const struct { const char *word; int weight; } words[] = {{"ultralight", 200}, {"extralight", 200}, {"thin", 100}, {"semibold", 600}, {"demibold", 600}, {"demi", 600}, {"extrabold", 800}, {"ultrabold", 800}, {"light", 300}, {"medium", 500}, {"heavy", 800}, {"black", 900}, {"bold", 700}, {"regular", 400}, {"book", 400}};
  for (size_t i = 0; i < sizeof words / sizeof *words; i++) if ([s rangeOfString:[NSString stringWithUTF8String:words[i].word]].length) { w->weight = words[i].weight; w->styled = YES; break; }
  if ([s rangeOfString:@"italic"].length || [s rangeOfString:@"oblique"].length) w->italic = w->styled = YES;
}
static MXEFace *closest(NSString *family, Want w) {
  // A variant such as "JetBrains Mono NL" serves if the family itself is missing.
  MXEFace *best = nil; int least = INT_MAX; family = plain(family); for (MXEFace *f in all()) { NSString *q = plain(f->family); if (![q hasPrefix:family]) continue; int far = [q isEqual:family] ? 0 : 5000 + (int)[q length] * 10; int d = abs(f->weight - w.weight) + (f->italic != w.italic ? 250 : 0) + abs(f->width - 5) * 50 + far; if (d < least) { least = d; best = f; } } return best;
}
// Programs ask for fonts that come with macOS. The fonts of anyOS that serve
// the same purpose stand in for them.
static NSString *stand_in(NSString *p) {
  static const char *mono[] = {"americantypewriter", "menlo", "monaco", "courier", "sfmono", "sfnsmono", "andalemono", "ptmono", "consolas", "applesystemuifontmonospaced"}, *sans[] = {"applesystemuifont", "sfns", "sfpro", "sfcompact", "sanfrancisco", "systemfont", "helvetica", "lucidagrande", "arial", "verdana", "tahoma", "geneva", "trebuchet", "avenir", "futura", "gillsans", "optima", "times", "georgia", "palatino"};
  for (size_t i = 0; i < sizeof mono / sizeof *mono; i++) if ([p hasPrefix:[NSString stringWithUTF8String:mono[i]]]) return @"JetBrains Mono"; for (size_t i = 0; i < sizeof sans / sizeof *sans; i++) if ([p hasPrefix:[NSString stringWithUTF8String:sans[i]]]) return @"Inter"; return [p isEqual:@"applecoloremoji"] ? @"Noto Color Emoji" : nil;
}
static MXEFace *by_name(NSString *n, Want *w) {
  if (![n length]) return nil; for (MXEFace *f in all()) if ([f->name caseInsensitiveCompare:n] == NSOrderedSame || [f->full caseInsensitiveCompare:n] == NSOrderedSame) { w->weight = f->weight; w->italic = f->italic; return f; }
  NSString *p = plain(n), *family = stand_in(p); if (family) { read_style(p, w); MXEFace *f = closest(family, *w); if (f) return f; }
  // "Family-Style" of a family that is there.
  NSUInteger longest = 0; for (MXEFace *f in all()) { NSString *q = plain(f->family); if ([p hasPrefix:q] && [q length] > longest) { NSString *rest = [p substringFromIndex:[q length]]; Want v = *w; read_style(rest, &v); if (![rest length] || v.styled) { longest = [q length]; family = f->family; *w = v; } } } return longest ? closest(family, *w) : nil;
}
static MXEFace *usual(Want w) { MXEFace *f = closest(w.mono ? @"JetBrains Mono" : @"Inter", w); if (f) return f; for (f in all()) if (!f->color && f->mono == w.mono) return f; for (f in all()) if (!f->color) return f; return [all() firstObject]; }
static double weight_trait(int w) { static const double v[] = {-0.8, -0.8, -0.6, -0.4, 0, 0.23, 0.3, 0.4, 0.56, 0.62, 0.62}; int i = MIN(9, MAX(0, w / 100)); return v[i] + (v[i + 1] - v[i]) * (w % 100) / 100.0; }
static int weight_number(double t) { static const double v[] = {-0.8, -0.6, -0.4, 0, 0.23, 0.3, 0.4, 0.56, 0.62}; for (int i = 0; i < 8; i++) if (t < (v[i] + v[i + 1]) / 2) return (i + 1) * 100; return 900; }
// The font that attributes ask for. Returns nil if they name one that is missing.
static MXEFace *resolve(NSDictionary *a, MXEFace *known, Want *w) {
  *w = (Want){400, NO, NO, NO}; NSString *n = [a objectForKey:K(kCTFontNameAttribute)], *family = [a objectForKey:K(kCTFontFamilyNameAttribute)], *style = [a objectForKey:K(kCTFontStyleNameAttribute)]; NSDictionary *t = [a objectForKey:K(kCTFontTraitsAttribute)]; MXEFace *f = known; if (f) { w->weight = f->weight; w->italic = f->italic; }
  else if (n && !(f = by_name(n, w)) && !family) return nil; if (family && known && ![plain(known->family) isEqual:plain(family)]) f = nil;
  if (style) read_style(plain(style), w); NSNumber *s = [t objectForKey:K(kCTFontSymbolicTrait)], *v = [t objectForKey:K(kCTFontWeightTrait)], *slant = [t objectForKey:K(kCTFontSlantTrait)]; BOOL changed = style || s || v || slant;
  if (s) { uint32_t b = [s unsignedIntValue]; if (b & kCTFontTraitBold) { if (w->weight < 600) w->weight = 700; } else if (!v && w->weight >= 600 && !style) w->weight = 400; w->italic = (b & kCTFontTraitItalic) != 0 || (style && w->italic); w->mono = (b & kCTFontTraitMonoSpace) != 0; } if (v) w->weight = weight_number([v doubleValue]); if (slant) w->italic = [slant doubleValue] > 0.01;
  if (!f && family) { f = closest(family, *w); if (!f) { NSString *other = stand_in(plain(family)); if (other) f = closest(other, *w); } if (!f) return nil; } else if (f && changed && !f->registered) { MXEFace *g = closest(f->family, *w); if (g) f = g; }
  return f ? f : usual(*w);
}
static CGFontRef named(CFStringRef n) { Want w = {400}; MXEFace *f; @autoreleasepool { f = by_name((id)n, &w); return f ? CGFontRetain(f->font) : NULL; } }

// ---- Descriptors

static uint32_t symbolic(MXEFace *f, int weight, BOOL italic) { return (italic ? kCTFontTraitItalic : 0) | (weight >= 600 ? kCTFontTraitBold : 0) | (f->mono ? kCTFontTraitMonoSpace : 0) | (f->width > 5 ? kCTFontTraitExpanded : f->width < 5 ? kCTFontTraitCondensed : 0) | (f->color ? kCTFontTraitColorGlyphs : 0); }
static NSDictionary *traits(MXEFace *f, int weight, BOOL italic) { return [NSDictionary dictionaryWithObjectsAndKeys:[NSNumber numberWithUnsignedInt:symbolic(f, weight, italic)], K(kCTFontSymbolicTrait), [NSNumber numberWithDouble:weight_trait(weight)], K(kCTFontWeightTrait), [NSNumber numberWithDouble:(f->width - 5) / 10.0], K(kCTFontWidthTrait), [NSNumber numberWithDouble:italic ? 0.07 : 0], K(kCTFontSlantTrait), nil]; }
static CFCharacterSetRef characters(MXEFace *f) {
  @synchronized(f) { if (!f->characters) { CFMutableCharacterSetRef m = CFCharacterSetCreateMutable(NULL); for (uint32_t c = 32, from = 0; c <= 0x30000; c++) { BOOL has = c < 0x30000 && (c < 0xD800 || c > 0xDFFF) && _MXEFontGlyph(f->font, c); if (has && !from) from = c; if (!has && from) { CFCharacterSetAddCharactersInRange(m, CFRangeMake(from, c - from)); from = 0; } } f->characters = m; } } return f->characters;
}
static id face_attribute(MXEFace *f, NSString *n, int weight, BOOL italic) {
  if ([n isEqual:K(kCTFontNameAttribute)]) return f->name; if ([n isEqual:K(kCTFontFamilyNameAttribute)]) return f->family; if ([n isEqual:K(kCTFontStyleNameAttribute)]) return f->style; if ([n isEqual:K(kCTFontDisplayNameAttribute)]) return f->full; if ([n isEqual:K(kCTFontTraitsAttribute)]) return traits(f, weight, italic);
  if ([n isEqual:K(kCTFontURLAttribute)]) return f->path ? [NSURL fileURLWithPath:f->path] : nil; if ([n isEqual:K(kCTFontCharacterSetAttribute)]) return (id)characters(f); if ([n isEqual:K(kCTFontEnabledAttribute)]) return [NSNumber numberWithBool:YES];
  if ([n isEqual:K(kCTFontFormatAttribute)]) return [NSNumber numberWithInt:_MXEFontTable(f->font, FTAG('C','F','F',' '), NULL) ? kCTFontFormatOpenTypePostScript : kCTFontFormatOpenTypeTrueType]; if ([n isEqual:K(kCTFontRegistrationScopeAttribute)]) return [NSNumber numberWithInt:f->registered ? kCTFontManagerScopeProcess : kCTFontManagerScopePersistent];
  if ([n isEqual:K(kCTFontLanguagesAttribute)]) { NSMutableArray *l = [NSMutableArray array]; static const struct { const char *name; uint32_t c; } some[] = {{"en", 'a'}, {"de", 0xDF}, {"fr", 0xE7}, {"es", 0xF1}, {"pl", 0x142}, {"tr", 0x131}, {"el", 0x3B1}, {"ru", 0x431}, {"uk", 0x457}, {"vi", 0x1EA1}, {"he", 0x5D0}, {"ar", 0x628}, {"hi", 0x915}, {"th", 0xE01}, {"ja", 0x3042}, {"ko", 0xAC00}, {"zh-Hans", 0x8FD9}, {"zh-Hant", 0x9019}}; for (size_t i = 0; i < sizeof some / sizeof *some; i++) if (_MXEFontGlyph(f->font, some[i].c)) [l addObject:[NSString stringWithUTF8String:some[i].name]]; return l; }
  return nil;
}
static NSFontDescriptor *descriptor(NSDictionary *a, MXEFace *f) { NSFontDescriptor *d = [[[NSFontDescriptor alloc] init] autorelease]; d->_attributes = a ? [a copy] : [[NSDictionary alloc] init]; d->_face = [f retain]; return d; }
static NSFontDescriptor *matched(MXEFace *f, NSDictionary *a) { NSMutableDictionary *m = [NSMutableDictionary dictionaryWithObject:f->name forKey:K(kCTFontNameAttribute)]; for (id k in [NSArray arrayWithObjects:K(kCTFontSizeAttribute), K(kCTFontMatrixAttribute), K(kCTFontFeatureSettingsAttribute), K(kCTFontCascadeListAttribute), nil]) if ([a objectForKey:k]) [m setObject:[a objectForKey:k] forKey:k]; return descriptor(m, f); }
@implementation NSFontDescriptor
TYPE_ID(CTFontDescriptor)
+ (BOOL)supportsSecureCoding { return YES; }
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
- (void)dealloc { [_attributes release]; [_face release]; [super dealloc]; }
- (NSUInteger)hash { return [[_attributes objectForKey:K(kCTFontNameAttribute)] hash]; }
- (BOOL)isEqual:(id)o { return o == self || ([o isKindOfClass:[NSFontDescriptor class]] && [_attributes isEqual:((NSFontDescriptor *)o)->_attributes] && (!_face || !((NSFontDescriptor *)o)->_face || _face == ((NSFontDescriptor *)o)->_face)); }
- (void)encodeWithCoder:(NSCoder *)c { [c encodeObject:_attributes forKey:@"NSFontDescriptorAttributes"]; }
- (id)initWithCoder:(NSCoder *)c { if ((self = [super init])) { NSDictionary *a = [c decodeObjectForKey:@"NSFontDescriptorAttributes"]; _attributes = [a isKindOfClass:[NSDictionary class]] ? [a copy] : [[NSDictionary alloc] init]; } return self; }
- (NSString *)description { return [NSString stringWithFormat:@"<NSFontDescriptor %p> %@", self, _attributes]; }
@end
#define D(d) ((NSFontDescriptor *)(d))
CTFontDescriptorRef CTFontDescriptorCreateWithAttributes(CFDictionaryRef a) { return (CTFontDescriptorRef)[descriptor((id)a, nil) retain]; }
CTFontDescriptorRef CTFontDescriptorCreateWithNameAndSize(CFStringRef n, CGFloat s) { NSMutableDictionary *a = [NSMutableDictionary dictionary]; if (n) [a setObject:(id)n forKey:K(kCTFontNameAttribute)]; if (s) [a setObject:[NSNumber numberWithDouble:s] forKey:K(kCTFontSizeAttribute)]; return CTFontDescriptorCreateWithAttributes((CFDictionaryRef)a); }
CTFontDescriptorRef CTFontDescriptorCreateCopyWithAttributes(CTFontDescriptorRef d, CFDictionaryRef a) {
  NSMutableDictionary *m = [[D(d)->_attributes mutableCopy] autorelease]; [m addEntriesFromDictionary:(id)a]; BOOL other = [(id)a objectForKey:K(kCTFontNameAttribute)] || [(id)a objectForKey:K(kCTFontFamilyNameAttribute)] || [(id)a objectForKey:K(kCTFontURLAttribute)];
  if (![(id)a objectForKey:K(kCTFontNameAttribute)] && [(id)a objectForKey:K(kCTFontFamilyNameAttribute)]) [m removeObjectForKey:K(kCTFontNameAttribute)]; return (CTFontDescriptorRef)[descriptor(m, other ? nil : D(d)->_face) retain];
}
CTFontDescriptorRef CTFontDescriptorCreateCopyWithFamily(CTFontDescriptorRef d, CFStringRef f) { Want w; MXEFace *o = resolve(D(d)->_attributes, D(d)->_face, &w), *n; if (!o) return NULL; n = closest((id)f, w); return n ? (CTFontDescriptorRef)[matched(n, D(d)->_attributes) retain] : NULL; }
CTFontDescriptorRef CTFontDescriptorCreateCopyWithSymbolicTraits(CTFontDescriptorRef d, CTFontSymbolicTraits v, CTFontSymbolicTraits mask) {
  Want w; MXEFace *f = resolve(D(d)->_attributes, D(d)->_face, &w); if (!f) return NULL; uint32_t t = (symbolic(f, w.weight, w.italic) & ~mask) | (v & mask); NSMutableDictionary *m = [[D(d)->_attributes mutableCopy] autorelease]; [m setObject:[NSDictionary dictionaryWithObject:[NSNumber numberWithUnsignedInt:t] forKey:K(kCTFontSymbolicTrait)] forKey:K(kCTFontTraitsAttribute)]; [m removeObjectForKey:K(kCTFontStyleNameAttribute)]; return (CTFontDescriptorRef)[descriptor(m, f) retain];
}
CTFontDescriptorRef CTFontDescriptorCreateCopyWithVariation(CTFontDescriptorRef d, CFNumberRef axis, CGFloat v) { return (CTFontDescriptorRef)[D(d) retain]; }
CFDictionaryRef CTFontDescriptorCopyAttributes(CTFontDescriptorRef d) { return (CFDictionaryRef)[D(d)->_attributes copy]; }
CFTypeRef CTFontDescriptorCopyAttribute(CTFontDescriptorRef d, CFStringRef n) { if (!d || !n) return NULL; id v = [D(d)->_attributes objectForKey:(id)n]; if (!v) { Want w; MXEFace *f = resolve(D(d)->_attributes, D(d)->_face, &w); if (f) v = face_attribute(f, (id)n, w.weight, w.italic); } return (CFTypeRef)[v retain]; }
CFTypeRef CTFontDescriptorCopyLocalizedAttribute(CTFontDescriptorRef d, CFStringRef n, CFStringRef *l) { if (l) *l = CFSTR("en"); if (l) CFRetain(*l); return CTFontDescriptorCopyAttribute(d, n); }
CFArrayRef CTFontDescriptorCreateMatchingFontDescriptors(CTFontDescriptorRef d, CFSetRef must) {
  NSDictionary *a = D(d)->_attributes; NSMutableArray *out = [NSMutableArray array];
  // All faces of the stand-in, or a bold Helvetica would be a thickened regular one.
  NSString *family = [a objectForKey:K(kCTFontFamilyNameAttribute)], *real = nil; if (family) { NSString *q = plain(family); BOOL there = NO; for (MXEFace *f in all()) there |= [plain(f->family) isEqual:q]; if (!there && (real = stand_in(q))) { MXEFace *f = closest(real, (Want){400}); real = f ? f->family : nil; } }
  for (MXEFace *f in all()) {
    BOOL ok = YES; for (NSString *k in a) { id v = [a objectForKey:k], has = face_attribute(f, k, f->weight, f->italic); if (real && [k isEqual:K(kCTFontFamilyNameAttribute)]) v = real; if ([k isEqual:K(kCTFontTraitsAttribute)]) { uint32_t want = [[v objectForKey:K(kCTFontSymbolicTrait)] unsignedIntValue]; ok = (symbolic(f, f->weight, f->italic) & want) == want; NSNumber *g = [v objectForKey:K(kCTFontWeightTrait)]; if (g && weight_number([g doubleValue]) != f->weight / 100 * 100) ok = NO; } else if ([k isEqual:K(kCTFontCharacterSetAttribute)]) ok = CFCharacterSetIsSupersetOfSet(characters(f), (CFCharacterSetRef)v); else if ([k isEqual:K(kCTFontLanguagesAttribute)]) ok = [[NSSet setWithArray:v] isSubsetOfSet:[NSSet setWithArray:has]]; else if (has && [has isKindOfClass:[NSString class]]) ok = [has caseInsensitiveCompare:v] == NSOrderedSame; else if (has) ok = [has isEqual:v]; if (!ok) break; }
    if (ok) [out addObject:matched(f, a)];
  }
  if (![out count]) { Want w; MXEFace *f = [a objectForKey:K(kCTFontNameAttribute)] || [a objectForKey:K(kCTFontFamilyNameAttribute)] ? resolve(a, D(d)->_face, &w) : nil; if (f && ![(id)must count]) [out addObject:matched(f, a)]; } return [out count] ? (CFArrayRef)[out retain] : NULL;
}
CTFontDescriptorRef CTFontDescriptorCreateMatchingFontDescriptor(CTFontDescriptorRef d, CFSetRef must) { Want w; MXEFace *f = resolve(D(d)->_attributes, D(d)->_face, &w); return f ? (CTFontDescriptorRef)[matched(f, D(d)->_attributes) retain] : NULL; }

// ---- Fonts

// The older settings of Apple as features of OpenType.
static uint32_t feature_of(int type, int choice, uint32_t *value) {
  *value = 1; switch (type) {
    case 1: *value = !(choice & 1); return choice < 2 ? FTAG('r','l','i','g') : choice < 4 ? FTAG('l','i','g','a') : choice < 6 ? FTAG('d','l','i','g') : 0; case 6: return choice == 0 ? FTAG('t','n','u','m') : choice == 1 ? FTAG('p','n','u','m') : 0; case 10: return choice == 1 ? FTAG('s','u','p','s') : choice == 2 ? FTAG('s','u','b','s') : 0;
    case 11: return choice ? FTAG('f','r','a','c') : 0; case 14: *value = !(choice & 1); return choice == 4 || choice == 5 ? FTAG('z','e','r','o') : 0; case 21: return choice == 0 ? FTAG('o','n','u','m') : choice == 1 ? FTAG('l','n','u','m') : 0; case 33: *value = !(choice & 1); return choice < 2 ? FTAG('c','a','s','e') : 0;
    case 35: *value = !(choice & 1); return choice >= 2 && choice < 42 ? FTAG('s','s', '0' + choice / 2 / 10, '0' + choice / 2 % 10) : 0; case 36: *value = !(choice & 1); return choice < 2 ? FTAG('c','a','l','t') : 0; case 37: return choice == 1 ? FTAG('s','m','c','p') : 0; case 38: return choice == 1 ? FTAG('c','2','s','c') : 0; default: return 0;
  }
}
static NSFont *configure_font(NSFont *x, MXEFace *f, Want w, CGFloat size, const CGAffineTransform *m, NSDictionary *a) {
  NSNumber *s = [a objectForKey:K(kCTFontSizeAttribute)]; x->_face = [f retain]; x->_size = size > 0 ? size : [s doubleValue] > 0 ? [s doubleValue] : 12; x->_k = x->_size / CGFontGetUnitsPerEm(f->font); x->_weight = w.weight; x->_italic = w.italic; x->_matrix = CGAffineTransformIdentity;
  NSData *given = [a objectForKey:K(kCTFontMatrixAttribute)]; if (m) x->_matrix = *m; else if ([given isKindOfClass:[NSData class]] && [given length] == sizeof(CGAffineTransform)) memcpy(&x->_matrix, [given bytes], sizeof x->_matrix); x->_matrix.tx = x->_matrix.ty = 0; x->_shape = x->_matrix;
  if (w.italic && !f->italic) x->_shape = CGAffineTransformConcat((CGAffineTransform){1, 0, 0.2126, 1, 0, 0}, x->_shape); if (w.weight >= 600 && f->weight < 600) x->_bold = x->_size * 0.032; x->_settings = [[a objectForKey:K(kCTFontFeatureSettingsAttribute)] copy]; x->_cascade = [[a objectForKey:K(kCTFontCascadeListAttribute)] copy];
  for (NSDictionary *d in x->_settings) { if (x->_count == 16) break; id tag = [d objectForKey:K(kCTFontOpenTypeFeatureTag)]; Feature v = {0, 1}; if ([tag isKindOfClass:[NSString class]] && [tag length] == 4) { v.tag = FTAG([tag characterAtIndex:0], [tag characterAtIndex:1], [tag characterAtIndex:2], [tag characterAtIndex:3]); id n = [d objectForKey:K(kCTFontOpenTypeFeatureValue)]; if (n) v.value = [n unsignedIntValue]; } else if ([d objectForKey:K(kCTFontFeatureTypeIdentifierKey)]) v.tag = feature_of([[d objectForKey:K(kCTFontFeatureTypeIdentifierKey)] intValue], [[d objectForKey:K(kCTFontFeatureSelectorIdentifierKey)] intValue], &v.value); if (v.tag) x->_features[x->_count++] = v; }
  return x;
}
static NSFont *make_font(MXEFace *f, Want w, CGFloat size, const CGAffineTransform *m, NSDictionary *a) {
  return f ? configure_font([[[NSFont alloc] init] autorelease], f, w, size, m, a) : nil;
}
@implementation NSFont
TYPE_ID(CTFont)
+ (BOOL)supportsSecureCoding { return YES; }
- (id)copyWithZone:(NSZone *)z { return [self retain]; }
- (void)dealloc { [_face release]; [_settings release]; [_cascade release]; [_descriptor release]; [super dealloc]; }
- (NSUInteger)hash { return [_face->name hash] ^ (NSUInteger)(_size * 16); }
- (BOOL)isEqual:(id)o { if (o == self) return YES; if (![o isKindOfClass:[NSFont class]]) return NO; NSFont *f = o; return f->_face == _face && f->_size == _size && f->_bold == _bold && CGAffineTransformEqualToTransform(f->_shape, _shape) && (f->_settings == _settings || [f->_settings isEqual:_settings]); }
- (NSString *)description { return [NSString stringWithFormat:@"\"%@ %.2f pt.\"", _face->name, _size]; }
- (void)encodeWithCoder:(NSCoder *)c { [c encodeObject:_face->name forKey:@"NSName"]; [c encodeDouble:_size forKey:@"NSSize"]; [c encodeInt:16 forKey:@"NSfFlags"]; }
- (id)initWithCoder:(NSCoder *)c { NSString *n = [c decodeObjectForKey:@"NSName"]; double s = [c decodeDoubleForKey:@"NSSize"]; [self release]; return (id)CTFontCreateWithName([n isKindOfClass:[NSString class]] ? (CFStringRef)n : CFSTR(".AppleSystemUIFont"), s, NULL); }
@end
#define F(f) ((NSFont *)(f))
CTFontRef CTFontCreateWithName(CFStringRef n, CGFloat s, const CGAffineTransform *m) { @autoreleasepool { Want w = {400}; MXEFace *f = by_name((id)n, &w); if (!f) f = usual(w); return (CTFontRef)[make_font(f, w, s, m, nil) retain]; } }
CTFontRef CTFontCreateWithNameAndOptions(CFStringRef n, CGFloat s, const CGAffineTransform *m, CTFontOptions o) { return CTFontCreateWithName(n, s, m); }
CTFontRef CTFontCreateWithFontDescriptor(CTFontDescriptorRef d, CGFloat s, const CGAffineTransform *m) { if (!d) return NULL; @autoreleasepool { Want w; MXEFace *f = resolve(D(d)->_attributes, D(d)->_face, &w); if (!f) f = usual(w); return (CTFontRef)[make_font(f, w, s, m, D(d)->_attributes) retain]; } }
CTFontRef CTFontCreateWithFontDescriptorAndOptions(CTFontDescriptorRef d, CGFloat s, const CGAffineTransform *m, CTFontOptions o) { return CTFontCreateWithFontDescriptor(d, s, m); }
CTFontRef CTFontCreateWithGraphicsFont(CGFontRef g, CGFloat s, const CGAffineTransform *m, CTFontDescriptorRef d) {
  if (!g) return NULL; @autoreleasepool { MXEFace *f = nil; for (MXEFace *x in all()) if (x->font == g) { f = x; break; } if (!f) { f = make_face(g, nil, 0); f->registered = YES; } return (CTFontRef)[make_font(f, (Want){f->weight, f->italic}, s, m, d ? D(d)->_attributes : nil) retain]; }
}
// Only the two default system faces live for the lifetime of the process.
// Older callers may autorelease a borrowed system font. A strong cache alone
// would leave a stale entry after the pool drains.
PRIVATE @interface MXEDefaultSystemFont : NSFont
@end
@implementation MXEDefaultSystemFont
- (id)retain { return self; }
- (oneway void)release {}
- (id)autorelease { return self; }
- (NSUInteger)retainCount { return NSUIntegerMax; }
- (BOOL)allowsWeakReference { return YES; }
- (BOOL)retainWeakReference { return YES; }
- (Class)classForCoder { return [NSFont class]; }
@end

CTFontRef CTFontCreateUIFontForLanguage(CTFontUIFontType t, CGFloat s, CFStringRef language) {
  static const uint8_t sizes[] = {12, 11, 13, 13, 11, 11, 9, 9, 12, 13, 10, 13, 13, 13, 13, 13, 13, 11, 13, 9, 9, 11, 11, 13, 11, 11, 12}; if (t >= sizeof sizes) return NULL; Want w = {400}; w.mono = t == kCTFontUIFontUserFixedPitch; if (t == kCTFontUIFontEmphasizedSystem || t == kCTFontUIFontSmallEmphasizedSystem || t == kCTFontUIFontMiniEmphasizedSystem || t == kCTFontUIFontEmphasizedSystemDetail || t == kCTFontUIFontWindowTitle || t == kCTFontUIFontAlertHeader) w.weight = 700;
  if (!language && (t == kCTFontUIFontSystem || t == kCTFontUIFontEmphasizedSystem) &&
      (s == 0 || s == sizes[t])) {
    static NSFont *fonts[2];
    static dispatch_once_t once[2];
    unsigned slot = t == kCTFontUIFontEmphasizedSystem;
    dispatch_once(&once[slot], ^{
      @autoreleasepool {
        MXEFace *face = usual(w);
        if (face) fonts[slot] = configure_font([[MXEDefaultSystemFont alloc] init], face, w, sizes[t], NULL, nil);
      }
    });
    if (fonts[slot]) return (CTFontRef)fonts[slot];
  }
  @autoreleasepool { return (CTFontRef)[make_font(usual(w), w, s > 0 ? s : sizes[t], NULL, nil) retain]; }
}
CTFontDescriptorRef CTFontCopyFontDescriptor(CTFontRef cf) {
  NSFont *f = F(cf); if (!f) return NULL; @synchronized(f) { if (!f->_descriptor) @autoreleasepool {
    NSMutableDictionary *a = [NSMutableDictionary dictionaryWithObjectsAndKeys:f->_face->name, K(kCTFontNameAttribute), [NSNumber numberWithDouble:f->_size], K(kCTFontSizeAttribute), nil]; if (f->_settings) [a setObject:f->_settings forKey:K(kCTFontFeatureSettingsAttribute)]; if (f->_cascade) [a setObject:f->_cascade forKey:K(kCTFontCascadeListAttribute)];
    if (!CGAffineTransformIsIdentity(f->_matrix)) [a setObject:[NSData dataWithBytes:&f->_matrix length:sizeof f->_matrix] forKey:K(kCTFontMatrixAttribute)]; if (f->_weight != f->_face->weight || f->_italic != f->_face->italic) [a setObject:traits(f->_face, f->_weight, f->_italic) forKey:K(kCTFontTraitsAttribute)]; f->_descriptor = [descriptor(a, f->_face) retain];
  } } return (CTFontDescriptorRef)[f->_descriptor retain];
}
static CTFontRef from(CTFontDescriptorRef d, CTFontRef f, CGFloat s, const CGAffineTransform *m) { if (!d) return NULL; CTFontRef r = CTFontCreateWithFontDescriptor(d, s > 0 ? s : F(f)->_size, m ? m : &F(f)->_matrix); CFRelease(d); return r; }
CTFontRef CTFontCreateCopyWithAttributes(CTFontRef f, CGFloat s, const CGAffineTransform *m, CTFontDescriptorRef d) { if (!f) return NULL; CTFontDescriptorRef o = CTFontCopyFontDescriptor(f); if (d) { CTFontDescriptorRef n = CTFontDescriptorCreateCopyWithAttributes(o, (CFDictionaryRef)D(d)->_attributes); CFRelease(o); o = n; } return from(o, f, s, m); }
CTFontRef CTFontCreateCopyWithSymbolicTraits(CTFontRef f, CGFloat s, const CGAffineTransform *m, CTFontSymbolicTraits v, CTFontSymbolicTraits mask) { if (!f) return NULL; CTFontDescriptorRef o = CTFontCopyFontDescriptor(f), n = CTFontDescriptorCreateCopyWithSymbolicTraits(o, v, mask); CFRelease(o); return from(n, f, s, m); }
CTFontRef CTFontCreateCopyWithFamily(CTFontRef f, CGFloat s, const CGAffineTransform *m, CFStringRef family) { if (!f) return NULL; CTFontDescriptorRef o = CTFontCopyFontDescriptor(f), n = CTFontDescriptorCreateCopyWithFamily(o, family); CFRelease(o); return from(n, f, s, m); }
NSFont *font_for(NSFont *f, uint32_t c) {
  if (_MXEFontGlyph(f->_face->font, c)) return f; Want w = {f->_weight, f->_italic, f->_face->mono}; for (id d in f->_cascade) { if (![d isKindOfClass:[NSFontDescriptor class]]) continue; Want v; MXEFace *g = resolve(D(d)->_attributes, D(d)->_face, &v); if (g && _MXEFontGlyph(g->font, c)) return make_font(g, v, f->_size, &f->_matrix, nil); }
  MXEFace *best = nil; int least = INT_MAX; BOOL emoji = c >= 0x1F000 && c < 0x20000; for (MXEFace *g in all()) { if (!_MXEFontGlyph(g->font, c)) continue; int d = abs(g->weight - w.weight) + (g->italic != w.italic) * 250 + (g->mono != w.mono) * 100 + (g->color != emoji) * 5000; if (d < least) { least = d; best = g; } } return best ? make_font(best, w, f->_size, &f->_matrix, nil) : f;
}
CTFontRef CTFontCreateForString(CTFontRef f, CFStringRef s, CFRange r) { @autoreleasepool { NSUInteger end = (NSUInteger)(r.location + r.length); for (NSUInteger i = (NSUInteger)r.location; i < end; i++) { uint32_t c = [(id)s characterAtIndex:i]; if (c >= 0xD800 && c < 0xDC00 && i + 1 < end) c = 0x10000 + ((c - 0xD800) << 10) + ([(id)s characterAtIndex:++i] - 0xDC00); if (c < 33 || _MXEFontGlyph(F(f)->_face->font, c)) continue; return (CTFontRef)[font_for(F(f), c) retain]; } return (CTFontRef)CFRetain(f); } }

CGFloat CTFontGetSize(CTFontRef f) { return f ? F(f)->_size : 0; }
#define SCALED(Name, value) CGFloat Name(CTFontRef cf) { if (!cf) return 0; NSFont *f = F(cf); CGFontRef g = f->_face->font; (void)g; return (value) * f->_k; }
static int post(CGFontRef f, size_t at) { TABLE(f, 'p','o','s','t'); return (int16_t)be16(t, len, at); }
SCALED(CTFontGetAscent, CGFontGetAscent(g)) SCALED(CTFontGetDescent, abs(CGFontGetDescent(g))) SCALED(CTFontGetLeading, MAX(0, CGFontGetLeading(g))) SCALED(CTFontGetCapHeight, CGFontGetCapHeight(g)) SCALED(CTFontGetXHeight, CGFontGetXHeight(g)) SCALED(CTFontGetUnderlinePosition, post(g, 8) ? post(g, 8) : -CGFontGetUnitsPerEm(g) / 10) SCALED(CTFontGetUnderlineThickness, post(g, 10) > 0 ? post(g, 10) : CGFontGetUnitsPerEm(g) / 20)
CGFloat CTFontGetSlantAngle(CTFontRef f) { return !f ? 0 : F(f)->_italic && !F(f)->_face->italic ? -12 : CGFontGetItalicAngle(F(f)->_face->font); }
CGAffineTransform CTFontGetMatrix(CTFontRef f) { return f ? F(f)->_matrix : CGAffineTransformIdentity; }
CTFontSymbolicTraits CTFontGetSymbolicTraits(CTFontRef f) { return f ? symbolic(F(f)->_face, F(f)->_weight, F(f)->_italic) : 0; }
CFDictionaryRef CTFontCopyTraits(CTFontRef f) { return (CFDictionaryRef)[traits(F(f)->_face, F(f)->_weight, F(f)->_italic) retain]; }
CFDictionaryRef CTFontCopyVariation(CTFontRef f) { return NULL; }
CFTypeRef CTFontCopyAttribute(CTFontRef f, CFStringRef n) { if (!f || !n) return NULL; CTFontDescriptorRef d = CTFontCopyFontDescriptor(f); CFTypeRef v = CTFontDescriptorCopyAttribute(d, n); CFRelease(d); return v; }
CFStringRef CTFontCopyPostScriptName(CTFontRef f) { return f ? (CFStringRef)[F(f)->_face->name copy] : NULL; }
CFStringRef CTFontCopyFamilyName(CTFontRef f) { return f ? (CFStringRef)[F(f)->_face->family copy] : NULL; }
CFStringRef CTFontCopyFullName(CTFontRef f) { return f ? (CFStringRef)[F(f)->_face->full copy] : NULL; }
CFStringRef CTFontCopyDisplayName(CTFontRef f) { return CTFontCopyFullName(f); }
CFStringRef CTFontCopyName(CTFontRef f, CFStringRef key) {
  if (!f || !key) return NULL; if (CFEqual(key, kCTFontFamilyNameKey)) return CTFontCopyFamilyName(f); if (CFEqual(key, kCTFontPostScriptNameKey)) return CTFontCopyPostScriptName(f); if (CFEqual(key, kCTFontStyleNameKey)) return (CFStringRef)[F(f)->_face->style copy];
  const struct { CFStringRef k; int id; } ids[] = {{kCTFontCopyrightNameKey, 0}, {kCTFontUniqueNameKey, 3}, {kCTFontFullNameKey, 4}, {kCTFontVersionNameKey, 5}, {kCTFontTrademarkNameKey, 7}, {kCTFontManufacturerNameKey, 8}, {kCTFontDesignerNameKey, 9}, {kCTFontDescriptionNameKey, 10}, {kCTFontVendorURLNameKey, 11}, {kCTFontDesignerURLNameKey, 12}, {kCTFontLicenseNameKey, 13}, {kCTFontLicenseURLNameKey, 14}, {kCTFontSampleTextNameKey, 19}, {kCTFontPostScriptCIDNameKey, 20}};
  for (size_t i = 0; i < sizeof ids / sizeof *ids; i++) if (CFEqual(key, ids[i].k)) return _MXEFontCopyName(F(f)->_face->font, ids[i].id); return NULL;
}
CFStringRef CTFontCopyLocalizedName(CTFontRef f, CFStringRef key, CFStringRef *l) { CFStringRef s = CTFontCopyName(f, key); if (l) *l = s ? CFRetain(CFSTR("en")) : NULL; return s; }
CFStringRef CTFontCopyNameForGlyph(CTFontRef f, CGGlyph g) { return f ? CGFontCopyGlyphNameForGlyph(F(f)->_face->font, g) : NULL; }
CGGlyph CTFontGetGlyphWithName(CTFontRef f, CFStringRef n) { return f ? CGFontGetGlyphWithGlyphName(F(f)->_face->font, n) : 0; }
CFCharacterSetRef CTFontCopyCharacterSet(CTFontRef f) { return f ? CFRetain(characters(F(f)->_face)) : NULL; }
CFStringEncoding CTFontGetStringEncoding(CTFontRef f) { return kCFStringEncodingMacRoman; }
CFArrayRef CTFontCopySupportedLanguages(CTFontRef f) { return CTFontCopyAttribute(f, kCTFontLanguagesAttribute); }
CFArrayRef CTFontCopyVariationAxes(CTFontRef f) { return NULL; }
CFArrayRef CTFontCopyFeatures(CTFontRef f) { return NULL; }
CFArrayRef CTFontCopyFeatureSettings(CTFontRef f) { return f ? (CFArrayRef)[F(f)->_settings copy] : NULL; }
CFArrayRef CTFontCopyAvailableTables(CTFontRef f, CTFontTableOptions o) { return f ? CGFontCopyTableTags(F(f)->_face->font) : NULL; }
CFDataRef CTFontCopyTable(CTFontRef f, CTFontTableTag t, CTFontTableOptions o) { return f ? CGFontCopyTableForTag(F(f)->_face->font, t) : NULL; }
// The font of the system first, then those of the same kind, colour last: that of the emoji has digits too, but
// they are empty, and programs take the first font that has a character.
CFArrayRef CTFontCopyDefaultCascadeListForLanguages(CTFontRef f, CFArrayRef languages) {
  if (!f) return NULL;
  NSMutableArray *a = [[NSMutableArray alloc] init];
  NSMutableSet *seen = [NSMutableSet setWithObject:F(f)->_face->family];
  BOOL mono = F(f)->_face->mono;
  for (int turn = 0; turn < 4; turn++) for (MXEFace *x in all()) {
    int kind = x->color ? 3 : !x->mono != !mono ? 2 : ![x->family hasPrefix:mono ? @"JetBrains Mono" : @"Inter"];
    if (kind != turn || [seen containsObject:x->family]) continue;
    [seen addObject:x->family];
    MXEFace *g = closest(x->family, (Want){F(f)->_weight, F(f)->_italic});
    [a addObject:matched(g ? g : x, nil)];
  }
  return (CFArrayRef)a;
}
bool CTFontGetGlyphsForCharacters(CTFontRef f, const UniChar *c, CGGlyph *g, CFIndex n) { bool every = f != NULL; for (CFIndex i = 0; i < n; i++) { uint32_t v = c[i]; bool pair = v >= 0xD800 && v < 0xDC00 && i + 1 < n && c[i + 1] >= 0xDC00 && c[i + 1] < 0xE000; if (pair) v = 0x10000 + ((v - 0xD800) << 10) + (c[i + 1] - 0xDC00u); g[i] = f ? _MXEFontGlyph(F(f)->_face->font, v) : 0; if (!g[i]) every = false; if (pair) g[++i] = 0; } return every; }
CFIndex CTFontGetGlyphCount(CTFontRef f) { return f ? (CFIndex)CGFontGetNumberOfGlyphs(F(f)->_face->font) : 0; }
unsigned CTFontGetUnitsPerEm(CTFontRef f) { return f ? (unsigned)CGFontGetUnitsPerEm(F(f)->_face->font) : 0; }
static CGAffineTransform scaled(NSFont *f) { return CGAffineTransformConcat(CGAffineTransformMakeScale(f->_k, f->_k), f->_shape); }
CGRect CTFontGetBoundingBox(CTFontRef f) { return f ? CGRectApplyAffineTransform(CGFontGetFontBBox(F(f)->_face->font), scaled(F(f))) : CGRectZero; }
CGRect CTFontGetBoundingRectsForGlyphs(CTFontRef cf, CTFontOrientation o, const CGGlyph *g, CGRect *r, CFIndex n) {
  if (!cf) return CGRectNull; NSFont *f = F(cf); CGAffineTransform t = scaled(f); CGRect all = CGRectNull; for (CFIndex i = 0; i < n; i++) { CGPathRef p = _MXEFontPath(f->_face->font, g[i]); CGRect b = p && !CGPathIsEmpty(p) ? CGPathGetPathBoundingBox(p) : CGRectNull; b = CGRectIsNull(b) ? CGRectZero : CGRectInset(CGRectApplyAffineTransform(b, t), -f->_bold / 2, -f->_bold / 2); if (r) r[i] = b; if (!CGRectIsEmpty(b)) all = CGRectUnion(all, b); } return CGRectIsNull(all) ? CGRectZero : all;
}
CGRect CTFontGetOpticalBoundsForGlyphs(CTFontRef f, const CGGlyph *g, CGRect *r, CFIndex n, CFOptionFlags o) { double x = 0; for (CFIndex i = 0; i < n; i++) { CGSize a; CTFontGetAdvancesForGlyphs(f, 0, g + i, &a, 1); CGRect b = CGRectMake(0, -CTFontGetDescent(f), a.width, CTFontGetAscent(f) + CTFontGetDescent(f)); if (r) r[i] = b; x = fmax(x, a.width); } return CGRectMake(0, -CTFontGetDescent(f), x, CTFontGetAscent(f) + CTFontGetDescent(f)); }
double CTFontGetAdvancesForGlyphs(CTFontRef cf, CTFontOrientation o, const CGGlyph *g, CGSize *a, CFIndex n) { if (!cf) return 0; NSFont *f = F(cf); double sum = 0; for (CFIndex i = 0; i < n; i++) { double w = o == kCTFontOrientationVertical ? f->_size : _MXEFontAdvance(f->_face->font, g[i]) * f->_k * f->_matrix.a; if (a) a[i] = CGSizeMake(w, 0); sum += w; } return sum; }
void CTFontGetVerticalTranslationsForGlyphs(CTFontRef cf, const CGGlyph *g, CGSize *t, CFIndex n) { for (CFIndex i = 0; i < n; i++) t[i] = CGSizeMake(-_MXEFontAdvance(F(cf)->_face->font, g[i]) * F(cf)->_k / 2, -CTFontGetAscent(cf)); }
CFIndex CTFontGetLigatureCaretPositions(CTFontRef f, CGGlyph g, CGFloat *at, CFIndex n) { return 0; }
CGPathRef CTFontCreatePathForGlyph(CTFontRef f, CGGlyph g, const CGAffineTransform *m) { CGPathRef p = f ? _MXEFontPath(F(f)->_face->font, g) : NULL; if (!p || CGPathIsEmpty(p)) return NULL; CGAffineTransform t = scaled(F(f)); if (m) t = CGAffineTransformConcat(t, *m); return CGPathCreateCopyByTransformingPath(p, &t); }
CGFontRef CTFontCopyGraphicsFont(CTFontRef f, CTFontDescriptorRef *d) { if (!f) return NULL; if (d) *d = CTFontCopyFontDescriptor(f); return CGFontRetain(F(f)->_face->font); }
void CTFontDrawGlyphs(CTFontRef cf, const CGGlyph *g, const CGPoint *at, size_t n, CGContextRef c) { if (!cf) return; NSFont *f = F(cf); _MXEContextDrawGlyphs(c, f->_face->font, f->_size, f->_shape, f->_bold, g, at, n); }

// ---- All fonts, and fonts of the program
// Toolkits look for these families in the list and give up without them. Each has the faces of its stand-in.
static NSString *const expected[] = {@"American Typewriter", @"Apple Color Emoji", @"Arial", @"Courier", @"Courier New", @"Helvetica", @"Helvetica Neue", @"Menlo", @"Monaco", @"Times", @"Times New Roman"};
static NSArray *stand_ins(void) {
  NSMutableArray *a = [NSMutableArray array]; NSArray *faces = all(); for (size_t i = 0; i < sizeof expected / sizeof *expected; i++) { NSString *q = plain(expected[i]), *real = stand_in(q); BOOL there = NO; for (MXEFace *f in faces) there |= [plain(f->family) isEqual:q]; if (there) continue;
    MXEFace *one = real ? closest(real, (Want){400}) : nil; if (!one) continue; real = one->family;
    for (MXEFace *f in faces) if ([f->family isEqual:real]) [a addObject:descriptor([NSDictionary dictionaryWithObjectsAndKeys:f->name, K(kCTFontNameAttribute), expected[i], K(kCTFontFamilyNameAttribute), nil], f)]; }
  return a;
}

static NSArray *listed(NSString *(^b)(MXEFace *)) { NSMutableSet *s = [NSMutableSet set]; for (MXEFace *f in all()) { NSString *v = b(f); if (v) [s addObject:v]; } return [[s allObjects] sortedArrayUsingSelector:@selector(compare:)]; }
CFArrayRef CTFontManagerCopyAvailablePostScriptNames(void) { return (CFArrayRef)[listed(^(MXEFace *f) { return f->name; }) retain]; }
CFArrayRef CTFontManagerCopyAvailableFontFamilyNames(void) { NSMutableSet *s = [NSMutableSet setWithArray:listed(^(MXEFace *f) { return f->family; })]; for (NSFontDescriptor *d in stand_ins()) [s addObject:[D(d)->_attributes objectForKey:K(kCTFontFamilyNameAttribute)]]; return (CFArrayRef)[[[s allObjects] sortedArrayUsingSelector:@selector(compare:)] retain]; }
CFArrayRef CTFontManagerCopyAvailableFontURLs(void) { NSMutableArray *a = [[NSMutableArray alloc] init]; for (NSString *p in listed(^(MXEFace *f) { return f->path; })) [a addObject:[NSURL fileURLWithPath:p]]; return (CFArrayRef)a; }
static CFArrayRef described(NSArray *faces) { if (![faces count]) return NULL; NSMutableArray *a = [[NSMutableArray alloc] init]; for (MXEFace *f in faces) { f->registered = YES; [a addObject:matched(f, nil)]; } return (CFArrayRef)a; }
CFArrayRef CTFontManagerCreateFontDescriptorsFromURL(CFURLRef u) { return described(faces_at([(id)u path])); }
CFArrayRef CTFontManagerCreateFontDescriptorsFromData(CFDataRef d) { CFArrayRef a = described(faces_in((id)d, nil)); return a ? a : (CFArrayRef)[[NSArray alloc] init]; }
CTFontDescriptorRef CTFontManagerCreateFontDescriptorFromData(CFDataRef d) { CFArrayRef a = described(faces_in((id)d, nil)); if (!a) return NULL; id x = [[(id)a objectAtIndex:0] retain]; CFRelease(a); return (CTFontDescriptorRef)x; }
static bool refuse(CFErrorRef *e, NSInteger code) { if (e) *e = (CFErrorRef)[[NSError alloc] initWithDomain:K(kCTFontManagerErrorDomain) code:code userInfo:nil]; return false; }
static bool add(NSArray *faces, CFErrorRef *e) { if (![faces count]) return refuse(e, 103); all(); [lock lock]; bool ok = true; for (MXEFace *f in faces) { for (MXEFace *o in installed) if ([o->name isEqual:f->name]) { ok = false; break; } if (!ok) break; f->registered = YES; [installed addObject:f]; } [lock unlock]; if (!ok) return refuse(e, 105); [[NSNotificationCenter defaultCenter] postNotificationName:K(kCTFontManagerRegisteredFontsChangedNotification) object:nil]; return true; }
static bool take_out(BOOL (^b)(MXEFace *), CFErrorRef *e) { all(); [lock lock]; NSMutableArray *gone = [NSMutableArray array]; for (MXEFace *f in installed) if (f->registered && b(f)) [gone addObject:f]; [installed removeObjectsInArray:gone]; [lock unlock]; return [gone count] ? true : refuse(e, 201); }
bool CTFontManagerRegisterFontsForURL(CFURLRef u, CTFontManagerScope s, CFErrorRef *e) { return add(faces_at([(id)u path]), e); }
bool CTFontManagerUnregisterFontsForURL(CFURLRef u, CTFontManagerScope s, CFErrorRef *e) { NSString *p = [(id)u path]; return take_out(^BOOL(MXEFace *f) { return [f->path isEqual:p]; }, e); }
bool CTFontManagerRegisterFontsForURLs(CFArrayRef u, CTFontManagerScope s, CFArrayRef *errors) { NSMutableArray *a = [NSMutableArray array]; for (NSURL *x in (NSArray *)u) { CFErrorRef e = NULL; if (!CTFontManagerRegisterFontsForURL((CFURLRef)x, s, &e)) [a addObject:[(id)e autorelease]]; } if (errors) *errors = [a count] ? (CFArrayRef)[a retain] : NULL; return ![a count]; }
bool CTFontManagerRegisterGraphicsFont(CGFontRef f, CFErrorRef *e) { return f ? add([NSArray arrayWithObject:make_face(f, nil, 0)], e) : refuse(e, 103); }
bool CTFontManagerUnregisterGraphicsFont(CGFontRef g, CFErrorRef *e) { return take_out(^BOOL(MXEFace *f) { return f->font == g; }, e); }
CTFontManagerScope CTFontManagerGetScopeForURL(CFURLRef u) { for (MXEFace *f in all()) if ([f->path isEqual:[(id)u path]]) return f->registered ? kCTFontManagerScopeProcess : kCTFontManagerScopePersistent; return kCTFontManagerScopeNone; }
@interface MXEFontCollection : NSObject { @public NSArray *_wanted; }
@end
@implementation MXEFontCollection
TYPE_ID(CTFontCollection)
- (void)dealloc { [_wanted release]; [super dealloc]; }
@end
CTFontCollectionRef CTFontCollectionCreateWithFontDescriptors(CFArrayRef d, CFDictionaryRef o) { MXEFontCollection *c = [[MXEFontCollection alloc] init]; c->_wanted = [(id)d copy]; return (CTFontCollectionRef)c; }
CTFontCollectionRef CTFontCollectionCreateFromAvailableFonts(CFDictionaryRef o) { return CTFontCollectionCreateWithFontDescriptors(NULL, o); }
CFArrayRef CTFontCollectionCreateMatchingFontDescriptors(CTFontCollectionRef c) { NSMutableArray *a = [[NSMutableArray alloc] init]; NSArray *w = ((MXEFontCollection *)c)->_wanted; if (!w) { for (MXEFace *f in all()) [a addObject:matched(f, nil)]; [a addObjectsFromArray:stand_ins()]; } for (id d in w) { CFArrayRef m = CTFontDescriptorCreateMatchingFontDescriptors((CTFontDescriptorRef)d, NULL); for (id x in (NSArray *)m) if (![a containsObject:x]) [a addObject:x]; if (m) CFRelease(m); } return (CFArrayRef)a; }
const CFStringRef kCTFontVariationAxesAttribute = CFSTR("NSCTFontVariationAxesAttribute");
CTFontRef CTFontCreateForStringWithLanguage(CTFontRef f, CFStringRef s, CFRange r, CFStringRef language) { return CTFontCreateForString(f, s, r); }
// With an answer in parts. All of it is there at once.
void CTFontManagerRegisterFontURLs(CFArrayRef u, CTFontManagerScope s, bool enabled, bool (^b)(CFArrayRef, bool)) {
  CFArrayRef e = NULL;
  CTFontManagerRegisterFontsForURLs(u, s, &e);
  if (b) b(e ? e : (CFArrayRef)[NSArray array], true);
  if (e) CFRelease(e);
}
CFArrayRef CTFontCopyVariationAxesInternal(CTFontRef f) { return CTFontCopyVariationAxes(f); }
bool CTFontDescriptorIsSystemUIFont(CTFontDescriptorRef d) { CFStringRef n = CTFontDescriptorCopyAttribute(d, kCTFontNameAttribute); const bool is = n && CFStringHasPrefix(n, CFSTR(".")); if (n) CFRelease(n); return is; }
// Of all that match, those of one family.
CFArrayRef CTFontCollectionCreateMatchingFontDescriptorsForFamily(CTFontCollectionRef c, CFStringRef family, CFDictionaryRef options) {
  CFArrayRef all = CTFontCollectionCreateMatchingFontDescriptors(c); NSMutableArray *a = [[NSMutableArray alloc] init];
  for (id d in (NSArray *)all) { CFStringRef n = CTFontDescriptorCopyAttribute((CTFontDescriptorRef)d, kCTFontFamilyNameAttribute); if (n && family && CFEqual(n, family)) [a addObject:d]; if (n) CFRelease(n); }
  if (all) CFRelease(all); return (CFArrayRef)a;
}
