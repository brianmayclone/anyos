// Descriptions of fonts. CoreText makes them, AppKit adds these methods.
#import "kit.h"
#import <AppKit/NSFontDescriptor.h>
#define D ((CTFontDescriptorRef)self)
#define MADE(d) ([(NSFontDescriptor *)(d) autorelease])
NAMED(NSFontFamilyAttribute, "NSFontFamilyAttribute") NAMED(NSFontNameAttribute, "NSFontNameAttribute")
NAMED(NSFontFaceAttribute, "NSFontFaceAttribute") NAMED(NSFontSizeAttribute, "NSFontSizeAttribute")
NAMED(NSFontVisibleNameAttribute, "NSFontVisibleNameAttribute") NAMED(NSFontTraitsAttribute, "NSCTFontTraitsAttribute")
NAMED(NSFontCascadeListAttribute, "NSCTFontCascadeListAttribute")

@implementation NSFontDescriptor (NSFontAttributes)
+ (NSFontDescriptor *)fontDescriptorWithFontAttributes:(NSDictionary *)a { return MADE(CTFontDescriptorCreateWithAttributes((CFDictionaryRef)(a ? a : [NSDictionary dictionary]))); }
+ (NSFontDescriptor *)fontDescriptorWithName:(NSString *)n size:(CGFloat)s { return MADE(CTFontDescriptorCreateWithNameAndSize((CFStringRef)n, s)); }
- (id)initWithFontAttributes:(NSDictionary *)a { [self release]; return [[NSFontDescriptor fontDescriptorWithFontAttributes:a] retain]; }
- (NSDictionary *)fontAttributes { return [(id)CTFontDescriptorCopyAttributes(D) autorelease]; }
- (id)objectForKey:(NSString *)k { return [(id)CTFontDescriptorCopyAttribute(D, (CFStringRef)k) autorelease]; }
- (NSString *)postscriptName { return [self objectForKey:NSFontNameAttribute]; }
- (CGFloat)pointSize { return [[self objectForKey:NSFontSizeAttribute] doubleValue]; }
- (uint32_t)symbolicTraits { return [[[self objectForKey:NSFontTraitsAttribute] objectForKey:(id)kCTFontSymbolicTrait] unsignedIntValue]; }
- (NSFontDescriptor *)fontDescriptorByAddingAttributes:(NSDictionary *)a { return MADE(CTFontDescriptorCreateCopyWithAttributes(D, (CFDictionaryRef)a)); }
- (NSFontDescriptor *)fontDescriptorWithSymbolicTraits:(uint32_t)t { NSFontDescriptor *d = MADE(CTFontDescriptorCreateCopyWithSymbolicTraits(D, t, ~0u)); return d ? d : self; }
- (NSFontDescriptor *)fontDescriptorWithSize:(CGFloat)s { return [self fontDescriptorByAddingAttributes:[NSDictionary dictionaryWithObject:[NSNumber numberWithDouble:s] forKey:NSFontSizeAttribute]]; }
- (NSFontDescriptor *)fontDescriptorWithFamily:(NSString *)f { NSFontDescriptor *d = MADE(CTFontDescriptorCreateCopyWithFamily(D, (CFStringRef)f)); return d ? d : self; }
- (NSFontDescriptor *)fontDescriptorWithFace:(NSString *)f { return [self fontDescriptorByAddingAttributes:[NSDictionary dictionaryWithObject:f forKey:NSFontFaceAttribute]]; }
- (NSArray *)matchingFontDescriptorsWithMandatoryKeys:(NSSet *)k { NSArray *a = [(id)CTFontDescriptorCreateMatchingFontDescriptors(D, (CFSetRef)k) autorelease]; return a ? a : [NSArray array]; }
- (NSFontDescriptor *)matchingFontDescriptorWithMandatoryKeys:(NSSet *)k { return MADE(CTFontDescriptorCreateMatchingFontDescriptor(D, (CFSetRef)k)); }
@end
