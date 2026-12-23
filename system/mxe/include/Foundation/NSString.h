/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <Foundation/NSBase.h>
typedef NS_OPTIONS(NSUInteger, NSStringCompareOptions) { NSCaseInsensitiveSearch = 1, NSLiteralSearch = 2, NSBackwardsSearch = 4, NSAnchoredSearch = 8, NSNumericSearch = 64, NSDiacriticInsensitiveSearch = 128, NSWidthInsensitiveSearch = 256, NSForcedOrderingSearch = 512, NSRegularExpressionSearch = 1024 };
typedef NSUInteger NSStringEncoding;
enum : NSStringEncoding { NSASCIIStringEncoding = 1, NSNEXTSTEPStringEncoding, NSJapaneseEUCStringEncoding, NSUTF8StringEncoding, NSISOLatin1StringEncoding, NSSymbolStringEncoding, NSNonLossyASCIIStringEncoding, NSShiftJISStringEncoding, NSISOLatin2StringEncoding, NSUnicodeStringEncoding,
  NSWindowsCP1251StringEncoding, NSWindowsCP1252StringEncoding, NSWindowsCP1253StringEncoding, NSWindowsCP1254StringEncoding, NSWindowsCP1250StringEncoding, NSISO2022JPStringEncoding = 21, NSMacOSRomanStringEncoding = 30, NSUTF16StringEncoding = 10,
  NSUTF16BigEndianStringEncoding = 0x90000100, NSUTF16LittleEndianStringEncoding = 0x94000100, NSUTF32StringEncoding = 0x8c000100, NSUTF32BigEndianStringEncoding = 0x98000100, NSUTF32LittleEndianStringEncoding = 0x9c000100 };
typedef NS_OPTIONS(NSUInteger, NSStringEncodingConversionOptions) { NSStringEncodingConversionAllowLossy = 1, NSStringEncodingConversionExternalRepresentation = 2 };
typedef NS_OPTIONS(NSUInteger, NSStringEnumerationOptions) { NSStringEnumerationByLines, NSStringEnumerationByParagraphs, NSStringEnumerationByComposedCharacterSequences, NSStringEnumerationByWords, NSStringEnumerationBySentences, NSStringEnumerationReverse = 256, NSStringEnumerationSubstringNotRequired = 512, NSStringEnumerationLocalized = 1024 };
typedef NSString *NSStringTransform;

@interface NSString : NSObject <NSCopying, NSMutableCopying, NSSecureCoding>
@property (readonly) NSUInteger length;
- (unichar)characterAtIndex:(NSUInteger)i;
- (instancetype)init;
@end
@interface NSString (NSStringExtensionMethods)
- (void)getCharacters:(unichar *)to range:(NSRange)r;
- (void)getCharacters:(unichar *)to;
- (NSString *)substringFromIndex:(NSUInteger)i;
- (NSString *)substringToIndex:(NSUInteger)i;
- (NSString *)substringWithRange:(NSRange)r;
- (NSComparisonResult)compare:(NSString *)s;
- (NSComparisonResult)compare:(NSString *)s options:(NSStringCompareOptions)o;
- (NSComparisonResult)compare:(NSString *)s options:(NSStringCompareOptions)o range:(NSRange)r;
- (NSComparisonResult)compare:(NSString *)s options:(NSStringCompareOptions)o range:(NSRange)r locale:(id)locale;
- (NSComparisonResult)caseInsensitiveCompare:(NSString *)s;
- (NSComparisonResult)localizedCompare:(NSString *)s;
- (NSComparisonResult)localizedCaseInsensitiveCompare:(NSString *)s;
- (NSComparisonResult)localizedStandardCompare:(NSString *)s;
- (BOOL)isEqualToString:(NSString *)s;
- (BOOL)hasPrefix:(NSString *)s;
- (BOOL)hasSuffix:(NSString *)s;
- (NSString *)commonPrefixWithString:(NSString *)s options:(NSStringCompareOptions)o;
- (BOOL)containsString:(NSString *)s;
- (BOOL)localizedCaseInsensitiveContainsString:(NSString *)s;
- (BOOL)localizedStandardContainsString:(NSString *)s;
- (NSRange)localizedStandardRangeOfString:(NSString *)s;
- (NSRange)rangeOfString:(NSString *)s;
- (NSRange)rangeOfString:(NSString *)s options:(NSStringCompareOptions)o;
- (NSRange)rangeOfString:(NSString *)s options:(NSStringCompareOptions)o range:(NSRange)r;
- (NSRange)rangeOfString:(NSString *)s options:(NSStringCompareOptions)o range:(NSRange)r locale:(NSLocale *)locale;
- (NSRange)rangeOfCharacterFromSet:(NSCharacterSet *)set;
- (NSRange)rangeOfCharacterFromSet:(NSCharacterSet *)set options:(NSStringCompareOptions)o;
- (NSRange)rangeOfCharacterFromSet:(NSCharacterSet *)set options:(NSStringCompareOptions)o range:(NSRange)r;
- (NSRange)rangeOfComposedCharacterSequenceAtIndex:(NSUInteger)i;
- (NSRange)rangeOfComposedCharacterSequencesForRange:(NSRange)r;
- (NSString *)stringByAppendingString:(NSString *)s;
- (NSString *)stringByAppendingFormat:(NSString *)format, ... NS_FORMAT_FUNCTION(1, 2);
@property (readonly) double doubleValue;
@property (readonly) float floatValue;
@property (readonly) int intValue;
@property (readonly) NSInteger integerValue;
@property (readonly) long long longLongValue;
@property (readonly) BOOL boolValue;
@property (readonly, copy) NSString *uppercaseString;
@property (readonly, copy) NSString *lowercaseString;
@property (readonly, copy) NSString *capitalizedString;
@property (readonly, copy) NSString *localizedUppercaseString;
@property (readonly, copy) NSString *localizedLowercaseString;
@property (readonly, copy) NSString *localizedCapitalizedString;
- (NSString *)uppercaseStringWithLocale:(NSLocale *)locale;
- (NSString *)lowercaseStringWithLocale:(NSLocale *)locale;
- (NSString *)capitalizedStringWithLocale:(NSLocale *)locale;
- (void)getLineStart:(NSUInteger *)start end:(NSUInteger *)end contentsEnd:(NSUInteger *)contents forRange:(NSRange)r;
- (NSRange)lineRangeForRange:(NSRange)r;
- (void)getParagraphStart:(NSUInteger *)start end:(NSUInteger *)end contentsEnd:(NSUInteger *)contents forRange:(NSRange)r;
- (NSRange)paragraphRangeForRange:(NSRange)r;
- (void)enumerateSubstringsInRange:(NSRange)r options:(NSStringEnumerationOptions)o usingBlock:(void (^)(NSString *substring, NSRange range, NSRange enclosing, BOOL *stop))block;
- (void)enumerateLinesUsingBlock:(void (^)(NSString *line, BOOL *stop))block;
@property (readonly) const char *UTF8String;
@property (readonly) NSStringEncoding fastestEncoding;
@property (readonly) NSStringEncoding smallestEncoding;
- (NSData *)dataUsingEncoding:(NSStringEncoding)e allowLossyConversion:(BOOL)lossy;
- (NSData *)dataUsingEncoding:(NSStringEncoding)e;
- (BOOL)canBeConvertedToEncoding:(NSStringEncoding)e;
- (const char *)cStringUsingEncoding:(NSStringEncoding)e;
- (BOOL)getCString:(char *)to maxLength:(NSUInteger)n encoding:(NSStringEncoding)e;
- (BOOL)getBytes:(void *)to maxLength:(NSUInteger)n usedLength:(NSUInteger *)used encoding:(NSStringEncoding)e options:(NSStringEncodingConversionOptions)o range:(NSRange)r remainingRange:(NSRangePointer)left;
- (NSUInteger)maximumLengthOfBytesUsingEncoding:(NSStringEncoding)e;
- (NSUInteger)lengthOfBytesUsingEncoding:(NSStringEncoding)e;
@property (class, readonly) const NSStringEncoding *availableStringEncodings;
@property (class, readonly) NSStringEncoding defaultCStringEncoding;
+ (NSString *)localizedNameOfStringEncoding:(NSStringEncoding)e;
- (NSArray<NSString *> *)componentsSeparatedByString:(NSString *)s;
- (NSArray<NSString *> *)componentsSeparatedByCharactersInSet:(NSCharacterSet *)set;
- (NSString *)stringByTrimmingCharactersInSet:(NSCharacterSet *)set;
- (NSString *)stringByPaddingToLength:(NSUInteger)n withString:(NSString *)pad startingAtIndex:(NSUInteger)i;
- (NSString *)stringByFoldingWithOptions:(NSStringCompareOptions)o locale:(NSLocale *)locale;
- (NSString *)stringByReplacingOccurrencesOfString:(NSString *)a withString:(NSString *)b options:(NSStringCompareOptions)o range:(NSRange)r;
- (NSString *)stringByReplacingOccurrencesOfString:(NSString *)a withString:(NSString *)b;
- (NSString *)stringByReplacingCharactersInRange:(NSRange)r withString:(NSString *)s;
- (NSString *)stringByApplyingTransform:(NSStringTransform)t reverse:(BOOL)reverse;
@property (readonly, copy) NSString *decomposedStringWithCanonicalMapping;
@property (readonly, copy) NSString *precomposedStringWithCanonicalMapping;
@property (readonly, copy) NSString *decomposedStringWithCompatibilityMapping;
@property (readonly, copy) NSString *precomposedStringWithCompatibilityMapping;
- (NSString *)stringByAddingPercentEncodingWithAllowedCharacters:(NSCharacterSet *)set;
@property (readonly, copy) NSString *stringByRemovingPercentEncoding;
- (NSString *)stringByAddingPercentEscapesUsingEncoding:(NSStringEncoding)e;
- (NSString *)stringByReplacingPercentEscapesUsingEncoding:(NSStringEncoding)e;
- (BOOL)writeToURL:(NSURL *)url atomically:(BOOL)atomic encoding:(NSStringEncoding)e error:(NSError **)error;
- (BOOL)writeToFile:(NSString *)path atomically:(BOOL)atomic encoding:(NSStringEncoding)e error:(NSError **)error;
- (id)propertyList;
- (NSDictionary *)propertyListFromStringsFileFormat;
// Objects of the class cluster
- (instancetype)initWithCharactersNoCopy:(unichar *)c length:(NSUInteger)n freeWhenDone:(BOOL)free;
- (instancetype)initWithCharacters:(const unichar *)c length:(NSUInteger)n;
- (instancetype)initWithUTF8String:(const char *)s;
- (instancetype)initWithString:(NSString *)s;
- (instancetype)initWithFormat:(NSString *)format, ... NS_FORMAT_FUNCTION(1, 2);
- (instancetype)initWithFormat:(NSString *)format arguments:(va_list)arguments;
- (instancetype)initWithFormat:(NSString *)format locale:(id)locale, ... NS_FORMAT_FUNCTION(1, 3);
- (instancetype)initWithFormat:(NSString *)format locale:(id)locale arguments:(va_list)arguments;
- (instancetype)initWithData:(NSData *)data encoding:(NSStringEncoding)e;
- (instancetype)initWithBytes:(const void *)b length:(NSUInteger)n encoding:(NSStringEncoding)e;
- (instancetype)initWithBytesNoCopy:(void *)b length:(NSUInteger)n encoding:(NSStringEncoding)e freeWhenDone:(BOOL)free;
- (instancetype)initWithCString:(const char *)s encoding:(NSStringEncoding)e;
- (instancetype)initWithContentsOfURL:(NSURL *)url encoding:(NSStringEncoding)e error:(NSError **)error;
- (instancetype)initWithContentsOfFile:(NSString *)path encoding:(NSStringEncoding)e error:(NSError **)error;
- (instancetype)initWithContentsOfURL:(NSURL *)url usedEncoding:(NSStringEncoding *)e error:(NSError **)error;
- (instancetype)initWithContentsOfFile:(NSString *)path usedEncoding:(NSStringEncoding *)e error:(NSError **)error;
+ (instancetype)string;
+ (instancetype)stringWithString:(NSString *)s;
+ (instancetype)stringWithCharacters:(const unichar *)c length:(NSUInteger)n;
+ (instancetype)stringWithUTF8String:(const char *)s;
+ (instancetype)stringWithFormat:(NSString *)format, ... NS_FORMAT_FUNCTION(1, 2);
+ (instancetype)localizedStringWithFormat:(NSString *)format, ... NS_FORMAT_FUNCTION(1, 2);
+ (instancetype)stringWithCString:(const char *)s encoding:(NSStringEncoding)e;
+ (instancetype)stringWithContentsOfURL:(NSURL *)url encoding:(NSStringEncoding)e error:(NSError **)error;
+ (instancetype)stringWithContentsOfFile:(NSString *)path encoding:(NSStringEncoding)e error:(NSError **)error;
+ (instancetype)stringWithContentsOfURL:(NSURL *)url usedEncoding:(NSStringEncoding *)e error:(NSError **)error;
+ (instancetype)stringWithContentsOfFile:(NSString *)path usedEncoding:(NSStringEncoding *)e error:(NSError **)error;
// Old names that programs still use
- (const char *)cString;
- (const char *)lossyCString;
- (NSUInteger)cStringLength;
- (void)getCString:(char *)to;
- (void)getCString:(char *)to maxLength:(NSUInteger)n;
- (BOOL)writeToFile:(NSString *)path atomically:(BOOL)atomic;
- (instancetype)initWithContentsOfFile:(NSString *)path;
+ (instancetype)stringWithContentsOfFile:(NSString *)path;
+ (instancetype)stringWithCString:(const char *)s;
+ (instancetype)stringWithCString:(const char *)s length:(NSUInteger)n;
@end
@interface NSString (NSStringPathExtensions)
+ (NSString *)pathWithComponents:(NSArray<NSString *> *)parts;
@property (readonly, copy) NSArray<NSString *> *pathComponents;
@property (getter=isAbsolutePath, readonly) BOOL absolutePath;
@property (readonly, copy) NSString *lastPathComponent;
@property (readonly, copy) NSString *stringByDeletingLastPathComponent;
- (NSString *)stringByAppendingPathComponent:(NSString *)s;
@property (readonly, copy) NSString *pathExtension;
@property (readonly, copy) NSString *stringByDeletingPathExtension;
- (NSString *)stringByAppendingPathExtension:(NSString *)s;
@property (readonly, copy) NSString *stringByAbbreviatingWithTildeInPath;
@property (readonly, copy) NSString *stringByExpandingTildeInPath;
@property (readonly, copy) NSString *stringByStandardizingPath;
@property (readonly, copy) NSString *stringByResolvingSymlinksInPath;
- (NSArray<NSString *> *)stringsByAppendingPaths:(NSArray<NSString *> *)paths;
@property (readonly) const char *fileSystemRepresentation;
- (BOOL)getFileSystemRepresentation:(char *)to maxLength:(NSUInteger)n;
@end
@interface NSMutableString : NSString
- (void)replaceCharactersInRange:(NSRange)r withString:(NSString *)s;
@end
@interface NSMutableString (NSMutableStringExtensionMethods)
- (void)insertString:(NSString *)s atIndex:(NSUInteger)i;
- (void)deleteCharactersInRange:(NSRange)r;
- (void)appendString:(NSString *)s;
- (void)appendFormat:(NSString *)format, ... NS_FORMAT_FUNCTION(1, 2);
- (void)setString:(NSString *)s;
- (NSUInteger)replaceOccurrencesOfString:(NSString *)a withString:(NSString *)b options:(NSStringCompareOptions)o range:(NSRange)r;
- (BOOL)applyTransform:(NSStringTransform)t reverse:(BOOL)reverse range:(NSRange)r updatedRange:(NSRangePointer)updated;
- (instancetype)initWithCapacity:(NSUInteger)n;
+ (instancetype)stringWithCapacity:(NSUInteger)n;
@end

@interface NSCharacterSet : NSObject <NSCopying, NSMutableCopying, NSSecureCoding>
@property (class, readonly, copy) NSCharacterSet *controlCharacterSet, *whitespaceCharacterSet, *whitespaceAndNewlineCharacterSet, *decimalDigitCharacterSet, *letterCharacterSet, *lowercaseLetterCharacterSet, *uppercaseLetterCharacterSet,
    *nonBaseCharacterSet, *alphanumericCharacterSet, *decomposableCharacterSet, *illegalCharacterSet, *punctuationCharacterSet, *capitalizedLetterCharacterSet, *symbolCharacterSet, *newlineCharacterSet;
@property (class, readonly, copy) NSCharacterSet *URLUserAllowedCharacterSet, *URLPasswordAllowedCharacterSet, *URLHostAllowedCharacterSet, *URLPathAllowedCharacterSet, *URLQueryAllowedCharacterSet, *URLFragmentAllowedCharacterSet;
+ (instancetype)characterSetWithRange:(NSRange)r;
+ (instancetype)characterSetWithCharactersInString:(NSString *)s;
+ (instancetype)characterSetWithBitmapRepresentation:(NSData *)data;
- (BOOL)characterIsMember:(unichar)c;
- (BOOL)longCharacterIsMember:(UTF32Char)c;
- (BOOL)hasMemberInPlane:(uint8_t)plane;
- (BOOL)isSupersetOfSet:(NSCharacterSet *)other;
@property (readonly, copy) NSData *bitmapRepresentation;
@property (readonly, copy) NSCharacterSet *invertedSet;
@end
@interface NSMutableCharacterSet : NSCharacterSet
- (void)addCharactersInRange:(NSRange)r;
- (void)removeCharactersInRange:(NSRange)r;
- (void)addCharactersInString:(NSString *)s;
- (void)removeCharactersInString:(NSString *)s;
- (void)formUnionWithCharacterSet:(NSCharacterSet *)other;
- (void)formIntersectionWithCharacterSet:(NSCharacterSet *)other;
- (void)invert;
@end
