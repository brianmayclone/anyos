/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <CoreFoundation/CFAttributedString.h>
#include <Foundation/NSCollections.h>
#include <Foundation/NSString.h>
typedef NSString *NSAttributedStringKey;
typedef NS_OPTIONS(NSUInteger, NSAttributedStringEnumerationOptions) { NSAttributedStringEnumerationReverse = 2, NSAttributedStringEnumerationLongestEffectiveRangeNotRequired = 1 << 20 };
@interface NSAttributedString : NSObject <NSCopying, NSMutableCopying, NSSecureCoding>
@property (readonly, copy) NSString *string;
- (NSDictionary *)attributesAtIndex:(NSUInteger)i effectiveRange:(NSRangePointer)r;
@end
@interface NSAttributedString (NSExtendedAttributedString)
@property (readonly) NSUInteger length;
- (id)attribute:(NSAttributedStringKey)n atIndex:(NSUInteger)i effectiveRange:(NSRangePointer)r;
- (NSAttributedString *)attributedSubstringFromRange:(NSRange)r;
- (NSDictionary *)attributesAtIndex:(NSUInteger)i longestEffectiveRange:(NSRangePointer)r inRange:(NSRange)in;
- (id)attribute:(NSAttributedStringKey)n atIndex:(NSUInteger)i longestEffectiveRange:(NSRangePointer)r inRange:(NSRange)in;
- (BOOL)isEqualToAttributedString:(NSAttributedString *)o;
- (instancetype)initWithString:(NSString *)s;
- (instancetype)initWithString:(NSString *)s attributes:(NSDictionary *)a;
- (instancetype)initWithAttributedString:(NSAttributedString *)s;
- (void)enumerateAttributesInRange:(NSRange)r options:(NSAttributedStringEnumerationOptions)o usingBlock:(void (NS_NOESCAPE ^)(NSDictionary *a, NSRange r, BOOL *stop))b;
- (void)enumerateAttribute:(NSAttributedStringKey)n inRange:(NSRange)r options:(NSAttributedStringEnumerationOptions)o usingBlock:(void (NS_NOESCAPE ^)(id v, NSRange r, BOOL *stop))b;
@end
@interface NSMutableAttributedString : NSAttributedString
- (void)replaceCharactersInRange:(NSRange)r withString:(NSString *)s;
- (void)setAttributes:(NSDictionary *)a range:(NSRange)r;
@end
@interface NSMutableAttributedString (NSExtendedMutableAttributedString)
@property (readonly, retain) NSMutableString *mutableString;
- (void)addAttribute:(NSAttributedStringKey)n value:(id)v range:(NSRange)r;
- (void)addAttributes:(NSDictionary *)a range:(NSRange)r;
- (void)removeAttribute:(NSAttributedStringKey)n range:(NSRange)r;
- (void)replaceCharactersInRange:(NSRange)r withAttributedString:(NSAttributedString *)s;
- (void)insertAttributedString:(NSAttributedString *)s atIndex:(NSUInteger)i;
- (void)appendAttributedString:(NSAttributedString *)s;
- (void)deleteCharactersInRange:(NSRange)r;
- (void)setAttributedString:(NSAttributedString *)s;
- (void)beginEditing;
- (void)endEditing;
@end
