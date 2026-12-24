/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#import <AppKit/NSDrawing.h>
NS_ASSUME_NONNULL_BEGIN
typedef NSString *NSFontDescriptorAttributeName;
typedef uint32_t NSFontDescriptorSymbolicTraits;
enum { NSFontDescriptorTraitItalic = 1, NSFontDescriptorTraitBold = 2, NSFontDescriptorTraitExpanded = 1 << 5,
  NSFontDescriptorTraitCondensed = 1 << 6, NSFontDescriptorTraitMonoSpace = 1 << 10 };
APPKIT_EXTERN NSFontDescriptorAttributeName const NSFontFamilyAttribute, NSFontNameAttribute, NSFontFaceAttribute,
    NSFontSizeAttribute, NSFontVisibleNameAttribute, NSFontTraitsAttribute, NSFontCascadeListAttribute;

@interface NSFontDescriptor : NSObject <NSCopying, NSSecureCoding>
@end
@interface NSFontDescriptor (NSFontAttributes)
+ (NSFontDescriptor *)fontDescriptorWithFontAttributes:(nullable NSDictionary *)a;
+ (NSFontDescriptor *)fontDescriptorWithName:(NSString *)n size:(CGFloat)s;
- (instancetype)initWithFontAttributes:(nullable NSDictionary *)a;
@property (readonly, copy) NSDictionary *fontAttributes;
@property (readonly, copy, nullable) NSString *postscriptName;
@property (readonly) CGFloat pointSize;
@property (readonly) NSFontDescriptorSymbolicTraits symbolicTraits;
- (nullable id)objectForKey:(NSFontDescriptorAttributeName)k;
- (NSFontDescriptor *)fontDescriptorByAddingAttributes:(NSDictionary *)a;
- (NSFontDescriptor *)fontDescriptorWithSymbolicTraits:(NSFontDescriptorSymbolicTraits)t;
- (NSFontDescriptor *)fontDescriptorWithSize:(CGFloat)s;
- (NSFontDescriptor *)fontDescriptorWithFamily:(NSString *)f;
- (NSFontDescriptor *)fontDescriptorWithFace:(NSString *)f;
- (NSArray *)matchingFontDescriptorsWithMandatoryKeys:(nullable NSSet *)k;
- (nullable NSFontDescriptor *)matchingFontDescriptorWithMandatoryKeys:(nullable NSSet *)k;
@end
NS_ASSUME_NONNULL_END
