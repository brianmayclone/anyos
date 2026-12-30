/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#import <AppKit/NSControls.h>
#include <ImageIO/ImageIO.h>
NS_ASSUME_NONNULL_BEGIN
@class NSImage;
typedef NSString *NSImageName;
typedef NSString *NSImageHintKey;
APPKIT_EXTERN NSImageHintKey const NSImageHintCTM, NSImageHintInterpolation, NSImageHintUserInterfaceLayoutDirection;
APPKIT_EXTERN NSImageName const NSImageNameApplicationIcon, NSImageNameCaution, NSImageNameFolder, NSImageNameMultipleDocuments, NSImageNameInfo, NSImageNameAdvanced, NSImageNamePreferencesGeneral, NSImageNameColorPanel, NSImageNameQuickLookTemplate, NSImageNameShareTemplate, NSImageNameStatusAvailable, NSImageNameStatusPartiallyAvailable, NSImageNameStatusUnavailable, NSImageNameStatusNone, NSImageNameAddTemplate, NSImageNameRemoveTemplate, NSImageNameMenuOnStateTemplate, NSImageNameMenuMixedStateTemplate, NSImageNameGoLeftTemplate, NSImageNameGoRightTemplate, NSImageNameStopProgressTemplate;

@interface NSImageRep : NSObject <NSCopying>
@property NSSize size;
@property NSInteger pixelsWide, pixelsHigh, bitsPerSample;
@property (getter=hasAlpha) BOOL alpha;
@property (getter=isOpaque) BOOL opaque;
@property (copy) NSColorSpaceName colorSpaceName;
- (BOOL)draw;
- (BOOL)drawAtPoint:(NSPoint)p;
- (BOOL)drawInRect:(NSRect)r;
- (nullable CGImageRef)CGImageForProposedRect:(nullable NSRect *)r context:(nullable NSGraphicsContext *)c hints:(nullable NSDictionary *)h;
+ (nullable NSArray<NSImageRep *> *)imageRepsWithContentsOfFile:(NSString *)p;
+ (nullable NSArray<NSImageRep *> *)imageRepsWithContentsOfURL:(NSURL *)u;
@end
typedef NS_OPTIONS(NSUInteger, NSBitmapFormat) { NSBitmapFormatAlphaFirst = 1, NSBitmapFormatAlphaNonpremultiplied = 2, NSBitmapFormatFloatingPointSamples = 4 };
@interface NSPDFImageRep : NSImageRep
+ (nullable instancetype)imageRepWithData:(NSData *)d; - (nullable instancetype)initWithData:(NSData *)d;
@property (readonly, copy) NSData *PDFRepresentation; @property (readonly) NSRect bounds; @property NSInteger currentPage; @property (readonly) NSInteger pageCount;
@end
typedef NS_ENUM(NSUInteger, NSBitmapImageFileType) { NSBitmapImageFileTypeTIFF, NSBitmapImageFileTypeBMP, NSBitmapImageFileTypeGIF, NSBitmapImageFileTypeJPEG, NSBitmapImageFileTypePNG, NSBitmapImageFileTypeJPEG2000 };
typedef NSString *NSBitmapImageRepPropertyKey;
@interface NSBitmapImageRep : NSImageRep
+ (nullable NSArray<NSImageRep *> *)imageRepsWithData:(NSData *)d;
+ (nullable instancetype)imageRepWithData:(NSData *)d;
- (nullable instancetype)initWithData:(NSData *)d;
- (instancetype)initWithCGImage:(CGImageRef)i;
- (nullable instancetype)initWithBitmapDataPlanes:(unsigned char *_Nullable *_Nullable)p pixelsWide:(NSInteger)w pixelsHigh:(NSInteger)h bitsPerSample:(NSInteger)b samplesPerPixel:(NSInteger)s hasAlpha:(BOOL)a isPlanar:(BOOL)planar colorSpaceName:(NSColorSpaceName)n bytesPerRow:(NSInteger)row bitsPerPixel:(NSInteger)bpp;
- (nullable instancetype)initWithBitmapDataPlanes:(unsigned char *_Nullable *_Nullable)p pixelsWide:(NSInteger)w pixelsHigh:(NSInteger)h bitsPerSample:(NSInteger)b samplesPerPixel:(NSInteger)s hasAlpha:(BOOL)a isPlanar:(BOOL)planar colorSpaceName:(NSColorSpaceName)n bitmapFormat:(NSBitmapFormat)f bytesPerRow:(NSInteger)row bitsPerPixel:(NSInteger)bpp;
@property (readonly, nullable) unsigned char *bitmapData;
@property (readonly, nullable) CGImageRef CGImage;
@property (readonly) NSInteger bytesPerRow, bitsPerPixel, samplesPerPixel;
@property (readonly) NSBitmapFormat bitmapFormat;
- (nullable NSColor *)colorAtX:(NSInteger)x y:(NSInteger)y;
// PNG and TIFF; nothing for the other types.
- (nullable NSData *)representationUsingType:(NSBitmapImageFileType)t properties:(NSDictionary<NSBitmapImageRepPropertyKey, id> *)p;
@property (readonly, copy, nullable) NSData *TIFFRepresentation;
@end
@interface NSGraphicsContext (NSImages)
+ (nullable NSGraphicsContext *)graphicsContextWithBitmapImageRep:(NSBitmapImageRep *)r;
@end

#if defined(__x86_64__)
typedef NS_ENUM(NSInteger, NSImageResizingMode) { NSImageResizingModeStretch, NSImageResizingModeTile };
#else
typedef NS_ENUM(NSInteger, NSImageResizingMode) { NSImageResizingModeTile, NSImageResizingModeStretch };
#endif
@interface NSImage : NSObject <NSCopying, NSSecureCoding>
+ (nullable NSImage *)imageNamed:(NSImageName)n;
+ (nullable instancetype)imageWithSystemSymbolName:(NSString *)n accessibilityDescription:(nullable NSString *)d;
+ (instancetype)imageWithSize:(NSSize)s flipped:(BOOL)f drawingHandler:(BOOL (^)(NSRect r))b;
- (instancetype)initWithSize:(NSSize)s;
- (nullable instancetype)initWithData:(NSData *)d;
- (nullable instancetype)initWithContentsOfFile:(NSString *)p;
- (nullable instancetype)initWithContentsOfURL:(NSURL *)u;
- (instancetype)initByReferencingFile:(NSString *)p;
- (instancetype)initWithCGImage:(CGImageRef)i size:(NSSize)s;
@property NSSize size;
@property (getter=isTemplate) BOOL template;
// Each representation already draws independently in MXE.
@property (getter=isCachedSeparately) BOOL cachedSeparately;
@property (getter=isFlipped) BOOL flipped;
@property (readonly, getter=isValid) BOOL valid;
@property (copy, nullable) NSString *accessibilityDescription;
@property (retain) NSColor *backgroundColor;
@property NSEdgeInsets capInsets;
@property NSImageResizingMode resizingMode;
@property (readonly, copy) NSArray<NSImageRep *> *representations;
@property (readonly, copy, class) NSArray<NSString *> *imageTypes, *imageUnfilteredTypes;
- (nullable NSImageName)name;
- (BOOL)setName:(nullable NSImageName)n;
- (void)addRepresentation:(NSImageRep *)r;
- (void)addRepresentations:(NSArray<NSImageRep *> *)r;
- (void)removeRepresentation:(NSImageRep *)r;
- (nullable NSImageRep *)bestRepresentationForRect:(NSRect)r context:(nullable NSGraphicsContext *)c hints:(nullable NSDictionary *)h;
- (nullable CGImageRef)CGImageForProposedRect:(nullable NSRect *)r context:(nullable NSGraphicsContext *)c hints:(nullable NSDictionary *)h;
- (void)lockFocus;
- (void)lockFocusFlipped:(BOOL)f;
- (void)unlockFocus;
- (void)recache;
- (void)drawInRect:(NSRect)r;
- (void)drawAtPoint:(NSPoint)p fromRect:(NSRect)f operation:(NSCompositingOperation)o fraction:(CGFloat)a;
- (void)drawInRect:(NSRect)r fromRect:(NSRect)f operation:(NSCompositingOperation)o fraction:(CGFloat)a;
- (void)drawInRect:(NSRect)r fromRect:(NSRect)f operation:(NSCompositingOperation)o fraction:(CGFloat)a respectFlipped:(BOOL)y hints:(nullable NSDictionary *)h;
@end

typedef NS_ENUM(NSUInteger, NSImageScaling) { NSImageScaleProportionallyDown, NSImageScaleAxesIndependently, NSImageScaleNone, NSImageScaleProportionallyUpOrDown };
typedef NS_ENUM(NSUInteger, NSImageAlignment) { NSImageAlignCenter, NSImageAlignTop, NSImageAlignTopLeft, NSImageAlignTopRight, NSImageAlignLeft, NSImageAlignBottom, NSImageAlignBottomLeft, NSImageAlignBottomRight, NSImageAlignRight };
typedef NS_ENUM(NSUInteger, NSImageFrameStyle) { NSImageFrameNone, NSImageFramePhoto, NSImageFrameGrayBezel, NSImageFrameGroove, NSImageFrameButton };
@interface NSImageView : NSControl
+ (instancetype)imageViewWithImage:(NSImage *)i;
@property (strong, nullable) NSImage *image;
@property NSImageScaling imageScaling;
@property NSImageAlignment imageAlignment;
@property NSImageFrameStyle imageFrameStyle;
@property (copy, nullable) NSColor *contentTintColor;
@property (getter=isEditable) BOOL editable;
@property BOOL animates, allowsCutCopyPaste;
@end
@interface NSBundle (NSBundleImageExtension)
- (nullable NSImage *)imageForResource:(NSString *)n;
@end
@interface NSImage (Files)
@property (readonly, copy, nullable) NSData *TIFFRepresentation; // the best picture alone
- (nullable NSData *)TIFFRepresentationUsingCompression:(NSUInteger)c factor:(float)f;
@end
NS_ASSUME_NONNULL_END
