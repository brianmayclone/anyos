/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#import <Foundation/Foundation.h>
#include <CoreGraphics/CoreGraphics.h>
#include <CoreText/CoreText.h>
#define APPKIT_EXTERN extern
NS_ASSUME_NONNULL_BEGIN
@class NSFontDescriptor;

typedef NSString *NSColorSpaceName;
APPKIT_EXTERN NSColorSpaceName const NSCalibratedRGBColorSpace, NSDeviceRGBColorSpace, NSCalibratedWhiteColorSpace, NSDeviceWhiteColorSpace, NSPatternColorSpace, NSNamedColorSpace;

@class NSImage;
@interface NSColor : NSObject <NSCopying, NSSecureCoding>
@property (readonly) NSInteger type;
+ (NSColor *)colorWithSRGBRed:(CGFloat)r green:(CGFloat)g blue:(CGFloat)b alpha:(CGFloat)a;
+ (NSColor *)colorWithCalibratedRed:(CGFloat)r green:(CGFloat)g blue:(CGFloat)b alpha:(CGFloat)a;
+ (NSColor *)colorWithDeviceRed:(CGFloat)r green:(CGFloat)g blue:(CGFloat)b alpha:(CGFloat)a;
+ (NSColor *)colorWithRed:(CGFloat)r green:(CGFloat)g blue:(CGFloat)b alpha:(CGFloat)a;
+ (NSColor *)colorWithWhite:(CGFloat)w alpha:(CGFloat)a;
+ (NSColor *)colorWithCalibratedWhite:(CGFloat)w alpha:(CGFloat)a;
+ (NSColor *)colorWithDeviceWhite:(CGFloat)w alpha:(CGFloat)a;
+ (NSColor *)colorWithCalibratedHue:(CGFloat)h saturation:(CGFloat)s brightness:(CGFloat)b alpha:(CGFloat)a;
+ (nullable NSColor *)colorWithCGColor:(CGColorRef)c;
- (NSColor *)colorWithAlphaComponent:(CGFloat)a;
- (nullable NSColor *)blendedColorWithFraction:(CGFloat)f ofColor:(NSColor *)c;
- (nullable NSColor *)colorUsingColorSpaceName:(nullable NSColorSpaceName)n;
@property (readonly) NSColorSpaceName colorSpaceName;
+ (NSColor *)colorWithPatternImage:(NSImage *)i;
@property (readonly, strong, nullable) NSImage *patternImage;
- (void)getRed:(nullable CGFloat *)r green:(nullable CGFloat *)g blue:(nullable CGFloat *)b alpha:(nullable CGFloat *)a;
- (void)getHue:(nullable CGFloat *)h saturation:(nullable CGFloat *)s brightness:(nullable CGFloat *)b alpha:(nullable CGFloat *)a;
- (void)set;
- (void)setFill;
- (void)setStroke;
@property (readonly) CGFloat redComponent, greenComponent, blueComponent, alphaComponent, whiteComponent, hueComponent, saturationComponent, brightnessComponent;
@property (readonly) CGColorRef CGColor;
@property (class, readonly) NSColor *blackColor, *whiteColor, *grayColor, *darkGrayColor, *lightGrayColor, *redColor, *greenColor, *blueColor, *cyanColor, *yellowColor, *magentaColor, *orangeColor, *purpleColor, *brownColor, *clearColor;
@property (class, readonly) NSColor *systemRedColor, *systemGreenColor, *systemBlueColor, *systemOrangeColor, *systemYellowColor, *systemBrownColor, *systemPinkColor, *systemPurpleColor, *systemGrayColor, *systemTealColor, *systemIndigoColor;
@property (class, readonly) NSColor *labelColor, *secondaryLabelColor, *tertiaryLabelColor, *quaternaryLabelColor, *linkColor, *placeholderTextColor, *windowFrameTextColor, *selectedMenuItemTextColor, *alternateSelectedControlTextColor, *headerTextColor, *separatorColor, *gridColor, *windowBackgroundColor, *underPageBackgroundColor, *controlBackgroundColor, *selectedContentBackgroundColor, *unemphasizedSelectedContentBackgroundColor, *unemphasizedSelectedTextBackgroundColor, *unemphasizedSelectedTextColor, *secondarySelectedControlColor, *alternateSelectedControlColor, *highlightColor, *shadowColor, *controlHighlightColor, *controlLightHighlightColor, *controlShadowColor, *controlDarkShadowColor, *findHighlightColor, *textColor, *textBackgroundColor, *selectedTextColor, *selectedTextBackgroundColor, *controlColor, *controlTextColor, *selectedControlColor, *selectedControlTextColor, *disabledControlTextColor, *keyboardFocusIndicatorColor, *controlAccentColor;
@end

@interface NSColorList : NSObject
+ (NSArray<NSColorList *> *)availableColorLists;
+ (nullable NSColorList *)colorListNamed:(NSString *)name;
- (instancetype)initWithName:(NSString *)name;
- (instancetype)initWithName:(NSString *)name fromFile:(nullable NSString *)path;
@property (readonly, copy) NSString *name;
@property (readonly, copy) NSArray<NSString *> *allKeys;
@property (readonly, getter=isEditable) BOOL editable;
- (nullable NSColor *)colorWithKey:(NSString *)key;
- (void)setColor:(NSColor *)color forKey:(NSString *)key;
- (void)insertColor:(NSColor *)color key:(NSString *)key atIndex:(NSUInteger)index;
- (void)removeColorWithKey:(NSString *)key;
@end

typedef NS_ENUM(NSUInteger, NSCompositingOperation) { NSCompositingOperationClear, NSCompositingOperationCopy, NSCompositingOperationSourceOver, NSCompositingOperationSourceIn, NSCompositingOperationSourceOut, NSCompositingOperationSourceAtop, NSCompositingOperationDestinationOver, NSCompositingOperationDestinationIn, NSCompositingOperationDestinationOut, NSCompositingOperationDestinationAtop, NSCompositingOperationXOR };
@interface NSGraphicsContext : NSObject
@property (class, strong, nullable) NSGraphicsContext *currentContext;
+ (NSGraphicsContext *)graphicsContextWithCGContext:(CGContextRef)c flipped:(BOOL)f;
+ (void)saveGraphicsState;
+ (void)restoreGraphicsState;
- (void)saveGraphicsState;
- (void)restoreGraphicsState;
@property (readonly) CGContextRef CGContext;
@property (readonly, getter=isFlipped) BOOL flipped;
@property BOOL shouldAntialias;
@property NSCompositingOperation compositingOperation;
+ (BOOL)currentContextDrawingToScreen; @property (readonly, getter=isDrawingToScreen) BOOL drawingToScreen; // not into a file
@end

typedef NS_ENUM(NSUInteger, NSBezierPathElement) { NSBezierPathElementMoveTo, NSBezierPathElementLineTo, NSBezierPathElementCurveTo, NSBezierPathElementClosePath };
typedef NS_ENUM(NSUInteger, NSLineCapStyle) { NSLineCapStyleButt, NSLineCapStyleRound, NSLineCapStyleSquare };
typedef NS_ENUM(NSUInteger, NSLineJoinStyle) { NSLineJoinStyleMiter, NSLineJoinStyleRound, NSLineJoinStyleBevel };
typedef NS_ENUM(NSUInteger, NSWindingRule) { NSWindingRuleNonZero, NSWindingRuleEvenOdd };
@interface NSBezierPath : NSObject <NSCopying>
+ (NSBezierPath *)bezierPath;
+ (NSBezierPath *)bezierPathWithRect:(NSRect)r;
+ (NSBezierPath *)bezierPathWithOvalInRect:(NSRect)r;
+ (NSBezierPath *)bezierPathWithRoundedRect:(NSRect)r xRadius:(CGFloat)x yRadius:(CGFloat)y;
+ (void)fillRect:(NSRect)r;
+ (void)strokeRect:(NSRect)r;
+ (void)strokeLineFromPoint:(NSPoint)a toPoint:(NSPoint)b;
- (void)moveToPoint:(NSPoint)p;
- (void)lineToPoint:(NSPoint)p;
- (void)curveToPoint:(NSPoint)p controlPoint1:(NSPoint)a controlPoint2:(NSPoint)b;
- (void)relativeMoveToPoint:(NSPoint)p;
- (void)relativeLineToPoint:(NSPoint)p;
- (void)closePath;
- (void)removeAllPoints;
- (void)appendBezierPath:(NSBezierPath *)p;
- (void)appendBezierPathWithRect:(NSRect)r;
- (void)appendBezierPathWithOvalInRect:(NSRect)r;
- (void)appendBezierPathWithRoundedRect:(NSRect)r xRadius:(CGFloat)x yRadius:(CGFloat)y;
- (void)appendBezierPathWithArcFromPoint:(NSPoint)a toPoint:(NSPoint)b radius:(CGFloat)r;
- (void)appendBezierPathWithArcWithCenter:(NSPoint)c radius:(CGFloat)r startAngle:(CGFloat)a endAngle:(CGFloat)b;
- (void)appendBezierPathWithArcWithCenter:(NSPoint)c radius:(CGFloat)r startAngle:(CGFloat)a endAngle:(CGFloat)b clockwise:(BOOL)cw;
- (void)setLineDash:(nullable const CGFloat *)d count:(NSInteger)n phase:(CGFloat)p;
- (void)stroke;
- (void)fill;
- (void)addClip;
- (void)setClip;
- (BOOL)containsPoint:(NSPoint)p;
@property (class) CGFloat defaultLineWidth;
@property CGFloat lineWidth, miterLimit, flatness;
@property NSLineCapStyle lineCapStyle;
@property NSLineJoinStyle lineJoinStyle;
@property NSWindingRule windingRule;
@property (readonly, getter=isEmpty) BOOL empty;
@property (readonly) NSPoint currentPoint;
@property (readonly) NSRect bounds, controlPointBounds;
@end
APPKIT_EXTERN void NSRectFill(NSRect r);
APPKIT_EXTERN void NSRectFillUsingOperation(NSRect r, NSCompositingOperation o);
APPKIT_EXTERN void NSRectFillList(const NSRect *r, NSInteger n);
APPKIT_EXTERN void NSRectFillListUsingOperation(const NSRect *r, NSInteger n, NSCompositingOperation o);
APPKIT_EXTERN void NSRectFillListWithColors(const NSRect *r, NSColor *_Nonnull const *_Nonnull c, NSInteger n);
APPKIT_EXTERN void NSFrameRect(NSRect r);
APPKIT_EXTERN void NSFrameRectWithWidth(NSRect r, CGFloat w);
APPKIT_EXTERN void NSRectClip(NSRect r);
APPKIT_EXTERN void NSEraseRect(NSRect r);

@interface NSShadow : NSObject <NSCopying, NSSecureCoding>
@property NSSize shadowOffset;
@property CGFloat shadowBlurRadius;
@property (copy, nullable) NSColor *shadowColor;
- (void)set;
@end
@interface NSGradient : NSObject <NSCopying>
- (nullable instancetype)initWithStartingColor:(NSColor *)a endingColor:(NSColor *)b;
- (nullable instancetype)initWithColors:(NSArray<NSColor *> *)c;
- (nullable instancetype)initWithColorsAndLocations:(NSColor *)c, ... NS_REQUIRES_NIL_TERMINATION;
- (void)drawInRect:(NSRect)r angle:(CGFloat)a;
- (void)drawInBezierPath:(NSBezierPath *)p angle:(CGFloat)a;
- (void)drawFromPoint:(NSPoint)a toPoint:(NSPoint)b options:(NSUInteger)o;
@end

typedef CGFloat NSFontWeight;
APPKIT_EXTERN const NSFontWeight NSFontWeightUltraLight, NSFontWeightThin, NSFontWeightLight, NSFontWeightRegular, NSFontWeightMedium, NSFontWeightSemibold, NSFontWeightBold, NSFontWeightHeavy, NSFontWeightBlack;
/* CoreText implements the class, a CTFontRef is an NSFont. */
@interface NSFont : NSObject <NSCopying>
@end
typedef uint32_t NSGlyph;
enum { NSNullGlyph = 0, NSControlGlyph = 0x00ffffff };
typedef NS_ENUM(NSUInteger, NSFontRenderingMode) {
    NSFontDefaultRenderingMode = 0,
    NSFontAntialiasedRenderingMode = 1,
    NSFontIntegerAdvancementsRenderingMode = 2,
    NSFontAntialiasedIntegerAdvancementsRenderingMode = 3
};
@interface NSFont (AppKit)
@property (readonly, copy) NSFont *screenFont, *printerFont;
@property (readonly) NSFontRenderingMode renderingMode;
- (nullable NSFont *)screenFontWithRenderingMode:(NSFontRenderingMode)mode;
+ (nullable NSFont *)fontWithName:(NSString *)n size:(CGFloat)s;
+ (nullable NSFont *)fontWithDescriptor:(NSFontDescriptor *)d size:(CGFloat)s;
+ (NSFont *)systemFontOfSize:(CGFloat)s;
+ (NSFont *)systemFontOfSize:(CGFloat)s weight:(NSFontWeight)w;
+ (NSFont *)boldSystemFontOfSize:(CGFloat)s;
+ (NSFont *)monospacedSystemFontOfSize:(CGFloat)s weight:(NSFontWeight)w;
+ (NSFont *)monospacedDigitSystemFontOfSize:(CGFloat)s weight:(NSFontWeight)w;
+ (nullable NSFont *)userFontOfSize:(CGFloat)s;
+ (nullable NSFont *)userFixedPitchFontOfSize:(CGFloat)s;
+ (NSFont *)labelFontOfSize:(CGFloat)s;
+ (NSFont *)menuFontOfSize:(CGFloat)s; + (NSFont *)menuBarFontOfSize:(CGFloat)s;
+ (NSFont *)messageFontOfSize:(CGFloat)s;
+ (NSFont *)titleBarFontOfSize:(CGFloat)s;
+ (NSFont *)toolTipsFontOfSize:(CGFloat)s;
+ (NSFont *)controlContentFontOfSize:(CGFloat)s;
@property (class, readonly) CGFloat systemFontSize, smallSystemFontSize, labelFontSize;
@property (readonly, copy) NSString *fontName;
@property (readonly, copy, nullable) NSString *familyName, *displayName;
@property (readonly) CGFloat pointSize, ascender, descender, leading, capHeight, xHeight, underlinePosition, underlineThickness, italicAngle;
@property (readonly, strong) NSFontDescriptor *fontDescriptor;
@property (readonly) NSSize maximumAdvancement;
- (NSSize)advancementForGlyph:(NSGlyph)glyph;
- (NSSize)advancementForCGGlyph:(CGGlyph)glyph;
@property (readonly) NSRect boundingRectForFont;
@property (readonly, getter=isFixedPitch) BOOL fixedPitch;
- (void)setInContext:(NSGraphicsContext *)context;
- (void)set;
@end

APPKIT_EXTERN NSAttributedStringKey const NSFontAttributeName, NSParagraphStyleAttributeName, NSForegroundColorAttributeName, NSBackgroundColorAttributeName, NSLigatureAttributeName, NSKernAttributeName, NSStrikethroughStyleAttributeName, NSUnderlineStyleAttributeName, NSStrokeColorAttributeName, NSStrokeWidthAttributeName, NSShadowAttributeName, NSAttachmentAttributeName, NSLinkAttributeName, NSBaselineOffsetAttributeName, NSUnderlineColorAttributeName, NSStrikethroughColorAttributeName, NSToolTipAttributeName, NSCursorAttributeName;
typedef NS_OPTIONS(NSInteger, NSUnderlineStyle) { NSUnderlineStyleNone, NSUnderlineStyleSingle, NSUnderlineStyleThick, NSUnderlineStyleDouble = 9 };
// Programs for Apple Silicon count some things like iOS: https://developer.apple.com/documentation/uikit/nstextalignment
#if defined(__x86_64__)
typedef NS_ENUM(NSInteger, NSTextAlignment) { NSTextAlignmentLeft, NSTextAlignmentRight, NSTextAlignmentCenter, NSTextAlignmentJustified, NSTextAlignmentNatural };
#else
typedef NS_ENUM(NSInteger, NSTextAlignment) { NSTextAlignmentLeft, NSTextAlignmentCenter, NSTextAlignmentRight, NSTextAlignmentJustified, NSTextAlignmentNatural };
#endif
// CoreText and files count the same everywhere.
APPKIT_EXTERN CTTextAlignment NSTextAlignmentToCTTextAlignment(NSTextAlignment a);
APPKIT_EXTERN NSTextAlignment NSTextAlignmentFromCTTextAlignment(CTTextAlignment a);
typedef NS_ENUM(NSUInteger, NSLineBreakMode) { NSLineBreakByWordWrapping, NSLineBreakByCharWrapping, NSLineBreakByClipping, NSLineBreakByTruncatingHead, NSLineBreakByTruncatingTail, NSLineBreakByTruncatingMiddle };
typedef NS_ENUM(NSInteger, NSWritingDirection) { NSWritingDirectionNatural = -1, NSWritingDirectionLeftToRight, NSWritingDirectionRightToLeft };
typedef NS_OPTIONS(NSInteger, NSStringDrawingOptions) { NSStringDrawingUsesLineFragmentOrigin = 1, NSStringDrawingUsesFontLeading = 2, NSStringDrawingUsesDeviceMetrics = 8, NSStringDrawingTruncatesLastVisibleLine = 32 };
@class NSTextTab;
@interface NSParagraphStyle : NSObject <NSCopying, NSMutableCopying, NSSecureCoding>
@end
@interface NSParagraphStyle (AppKit)
@property (class, readonly, copy) NSParagraphStyle *defaultParagraphStyle;
@property (readonly) NSTextAlignment alignment;
@property (readonly) NSLineBreakMode lineBreakMode;
@property (readonly) CGFloat lineSpacing, paragraphSpacing, headIndent, tailIndent, firstLineHeadIndent, minimumLineHeight, maximumLineHeight, lineHeightMultiple, paragraphSpacingBefore, defaultTabInterval;
@property (readonly) NSWritingDirection baseWritingDirection;
@property (readonly, copy) NSArray<NSTextTab *> *tabStops;
@end
@interface NSMutableParagraphStyle : NSParagraphStyle
@end
@interface NSMutableParagraphStyle (AppKit)
@property NSTextAlignment alignment;
@property NSLineBreakMode lineBreakMode;
@property CGFloat lineSpacing, paragraphSpacing, headIndent, tailIndent, firstLineHeadIndent, minimumLineHeight, maximumLineHeight, lineHeightMultiple, paragraphSpacingBefore, defaultTabInterval;
@property NSWritingDirection baseWritingDirection;
- (void)setParagraphStyle:(NSParagraphStyle *)p;
@property (null_resettable, copy) NSArray<NSTextTab *> *tabStops;
- (void)addTabStop:(NSTextTab *)t; - (void)removeTabStop:(NSTextTab *)t;
@end
@interface NSString (NSStringDrawing)
- (NSSize)sizeWithAttributes:(nullable NSDictionary<NSAttributedStringKey, id> *)a;
- (void)drawAtPoint:(NSPoint)p withAttributes:(nullable NSDictionary<NSAttributedStringKey, id> *)a;
- (void)drawInRect:(NSRect)r withAttributes:(nullable NSDictionary<NSAttributedStringKey, id> *)a;
- (NSRect)boundingRectWithSize:(NSSize)s options:(NSStringDrawingOptions)o attributes:(nullable NSDictionary<NSAttributedStringKey, id> *)a;
@end
@interface NSAttributedString (NSStringDrawing)
@property (readonly) NSSize size;
- (void)drawAtPoint:(NSPoint)p;
- (void)drawInRect:(NSRect)r;
- (void)drawWithRect:(NSRect)r options:(NSStringDrawingOptions)o;
- (NSRect)boundingRectWithSize:(NSSize)s options:(NSStringDrawingOptions)o;
@end
NS_ASSUME_NONNULL_END
