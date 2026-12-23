/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
NS_ASSUME_NONNULL_BEGIN
@interface NSScanner : NSObject <NSCopying>
+ (instancetype)scannerWithString:(NSString *)s; + (id)localizedScannerWithString:(NSString *)s; - (instancetype)initWithString:(NSString *)s;
@property (readonly, copy) NSString *string;
@property NSUInteger scanLocation;
@property (copy, nullable) NSCharacterSet *charactersToBeSkipped;
@property BOOL caseSensitive;
@property (retain, nullable) id locale;
@property (getter=isAtEnd, readonly) BOOL atEnd;
- (BOOL)scanInt:(nullable int *)v; - (BOOL)scanInteger:(nullable NSInteger *)v; - (BOOL)scanLongLong:(nullable long long *)v; - (BOOL)scanUnsignedLongLong:(nullable unsigned long long *)v; - (BOOL)scanFloat:(nullable float *)v; - (BOOL)scanDouble:(nullable double *)v; - (BOOL)scanHexInt:(nullable unsigned *)v; - (BOOL)scanHexLongLong:(nullable unsigned long long *)v;
- (BOOL)scanString:(NSString *)s intoString:(NSString *_Nullable *_Nullable)v; - (BOOL)scanCharactersFromSet:(NSCharacterSet *)c intoString:(NSString *_Nullable *_Nullable)v; - (BOOL)scanUpToString:(NSString *)s intoString:(NSString *_Nullable *_Nullable)v; - (BOOL)scanUpToCharactersFromSet:(NSCharacterSet *)c intoString:(NSString *_Nullable *_Nullable)v;
@end
NS_ASSUME_NONNULL_END
