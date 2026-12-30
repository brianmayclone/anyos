/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <CoreFoundation/CoreFoundation.h>
#include <CoreFoundation/CFCGTypes.h>
#include <stdbool.h>
#include <stdint.h>
#define CG_EXTERN CF_EXPORT
CF_EXTERN_C_BEGIN
typedef struct CGColor *CGColorRef;
typedef struct CGColorSpace *CGColorSpaceRef;
typedef struct CGPattern *CGPatternRef;
typedef struct CGPath *CGMutablePathRef;
typedef const struct CGPath *CGPathRef;
typedef struct CGImage *CGImageRef;
typedef struct CGContext *CGContextRef;
typedef struct CGLayer *CGLayerRef;
typedef struct CGGradient *CGGradientRef;
typedef struct CGFunction *CGFunctionRef;
typedef struct CGShading *CGShadingRef;
typedef struct CGDataProvider *CGDataProviderRef;
typedef struct CGDataConsumer *CGDataConsumerRef;

/* ---- Geometry */
CG_EXTERN const CGPoint CGPointZero;
CG_EXTERN const CGSize CGSizeZero;
CG_EXTERN const CGRect CGRectZero, CGRectNull, CGRectInfinite;
CG_EXTERN const CGAffineTransform CGAffineTransformIdentity;
CF_INLINE CGPoint CGPointMake(CGFloat x, CGFloat y) { CGPoint p = {x, y}; return p; }
CF_INLINE CGSize CGSizeMake(CGFloat w, CGFloat h) { CGSize s = {w, h}; return s; }
CF_INLINE CGVector CGVectorMake(CGFloat x, CGFloat y) { CGVector v = {x, y}; return v; }
CF_INLINE CGRect CGRectMake(CGFloat x, CGFloat y, CGFloat w, CGFloat h) { CGRect r = {{x, y}, {w, h}}; return r; }
CG_EXTERN CGFloat CGRectGetMinX(CGRect r), CGRectGetMidX(CGRect r), CGRectGetMaxX(CGRect r), CGRectGetMinY(CGRect r), CGRectGetMidY(CGRect r), CGRectGetMaxY(CGRect r), CGRectGetWidth(CGRect r), CGRectGetHeight(CGRect r);
CG_EXTERN bool CGPointEqualToPoint(CGPoint a, CGPoint b), CGSizeEqualToSize(CGSize a, CGSize b), CGRectEqualToRect(CGRect a, CGRect b);
CG_EXTERN CGRect CGRectStandardize(CGRect r), CGRectIntegral(CGRect r), CGRectInset(CGRect r, CGFloat dx, CGFloat dy), CGRectOffset(CGRect r, CGFloat dx, CGFloat dy), CGRectUnion(CGRect a, CGRect b), CGRectIntersection(CGRect a, CGRect b);
CG_EXTERN bool CGRectIsEmpty(CGRect r), CGRectIsNull(CGRect r), CGRectIsInfinite(CGRect r), CGRectContainsPoint(CGRect r, CGPoint p), CGRectContainsRect(CGRect a, CGRect b), CGRectIntersectsRect(CGRect a, CGRect b);
CG_EXTERN void CGRectDivide(CGRect r, CGRect *slice, CGRect *rest, CGFloat amount, CGRectEdge edge);
CG_EXTERN CFDictionaryRef CGPointCreateDictionaryRepresentation(CGPoint p), CGSizeCreateDictionaryRepresentation(CGSize s), CGRectCreateDictionaryRepresentation(CGRect r);
CG_EXTERN bool CGPointMakeWithDictionaryRepresentation(CFDictionaryRef d, CGPoint *p), CGSizeMakeWithDictionaryRepresentation(CFDictionaryRef d, CGSize *s), CGRectMakeWithDictionaryRepresentation(CFDictionaryRef d, CGRect *r);
CG_EXTERN CGAffineTransform CGAffineTransformMake(CGFloat a, CGFloat b, CGFloat c, CGFloat d, CGFloat tx, CGFloat ty), CGAffineTransformMakeTranslation(CGFloat x, CGFloat y), CGAffineTransformMakeScale(CGFloat x, CGFloat y), CGAffineTransformMakeRotation(CGFloat angle);
CG_EXTERN CGAffineTransform CGAffineTransformTranslate(CGAffineTransform t, CGFloat x, CGFloat y), CGAffineTransformScale(CGAffineTransform t, CGFloat x, CGFloat y), CGAffineTransformRotate(CGAffineTransform t, CGFloat angle), CGAffineTransformInvert(CGAffineTransform t), CGAffineTransformConcat(CGAffineTransform a, CGAffineTransform b);
CG_EXTERN bool CGAffineTransformIsIdentity(CGAffineTransform t), CGAffineTransformEqualToTransform(CGAffineTransform a, CGAffineTransform b);
CG_EXTERN CGPoint CGPointApplyAffineTransform(CGPoint p, CGAffineTransform t);
CG_EXTERN CGSize CGSizeApplyAffineTransform(CGSize s, CGAffineTransform t);
CG_EXTERN CGRect CGRectApplyAffineTransform(CGRect r, CGAffineTransform t);

/* ---- Paths */
typedef CF_ENUM(int32_t, CGLineJoin) { kCGLineJoinMiter, kCGLineJoinRound, kCGLineJoinBevel };
typedef CF_ENUM(int32_t, CGLineCap) { kCGLineCapButt, kCGLineCapRound, kCGLineCapSquare };
typedef CF_ENUM(int32_t, CGPathElementType) { kCGPathElementMoveToPoint, kCGPathElementAddLineToPoint, kCGPathElementAddQuadCurveToPoint, kCGPathElementAddCurveToPoint, kCGPathElementCloseSubpath };
typedef struct CGPathElement { CGPathElementType type; CGPoint *points; } CGPathElement;
typedef void (*CGPathApplierFunction)(void *info, const CGPathElement *element);
typedef CF_ENUM(int32_t, CGPathDrawingMode) { kCGPathFill, kCGPathEOFill, kCGPathStroke, kCGPathFillStroke, kCGPathEOFillStroke };
CG_EXTERN CFTypeID CGPathGetTypeID(void);
CG_EXTERN CGMutablePathRef CGPathCreateMutable(void), CGPathCreateMutableCopy(CGPathRef p), CGPathCreateMutableCopyByTransformingPath(CGPathRef p, const CGAffineTransform *m);
CG_EXTERN CGPathRef CGPathCreateCopy(CGPathRef p), CGPathCreateCopyByTransformingPath(CGPathRef p, const CGAffineTransform *m), CGPathCreateWithRect(CGRect r, const CGAffineTransform *m), CGPathCreateWithEllipseInRect(CGRect r, const CGAffineTransform *m), CGPathCreateWithRoundedRect(CGRect r, CGFloat w, CGFloat h, const CGAffineTransform *m);
CG_EXTERN CGPathRef CGPathCreateCopyByDashingPath(CGPathRef p, const CGAffineTransform *m, CGFloat phase, const CGFloat *lengths, size_t count), CGPathCreateCopyByStrokingPath(CGPathRef p, const CGAffineTransform *m, CGFloat width, CGLineCap cap, CGLineJoin join, CGFloat miter);
CG_EXTERN CGPathRef CGPathRetain(CGPathRef p);
CG_EXTERN void CGPathRelease(CGPathRef p);
CG_EXTERN bool CGPathEqualToPath(CGPathRef a, CGPathRef b), CGPathIsEmpty(CGPathRef p), CGPathIsRect(CGPathRef p, CGRect *r), CGPathContainsPoint(CGPathRef p, const CGAffineTransform *m, CGPoint at, bool eo);
CG_EXTERN void CGPathMoveToPoint(CGMutablePathRef p, const CGAffineTransform *m, CGFloat x, CGFloat y), CGPathAddLineToPoint(CGMutablePathRef p, const CGAffineTransform *m, CGFloat x, CGFloat y), CGPathAddQuadCurveToPoint(CGMutablePathRef p, const CGAffineTransform *m, CGFloat cx, CGFloat cy, CGFloat x, CGFloat y), CGPathAddCurveToPoint(CGMutablePathRef p, const CGAffineTransform *m, CGFloat ax, CGFloat ay, CGFloat bx, CGFloat by, CGFloat x, CGFloat y), CGPathCloseSubpath(CGMutablePathRef p);
CG_EXTERN void CGPathAddRect(CGMutablePathRef p, const CGAffineTransform *m, CGRect r), CGPathAddRects(CGMutablePathRef p, const CGAffineTransform *m, const CGRect *r, size_t n), CGPathAddLines(CGMutablePathRef p, const CGAffineTransform *m, const CGPoint *q, size_t n), CGPathAddEllipseInRect(CGMutablePathRef p, const CGAffineTransform *m, CGRect r), CGPathAddRoundedRect(CGMutablePathRef p, const CGAffineTransform *m, CGRect r, CGFloat w, CGFloat h);
CG_EXTERN void CGPathAddArc(CGMutablePathRef p, const CGAffineTransform *m, CGFloat x, CGFloat y, CGFloat r, CGFloat from, CGFloat to, bool clockwise), CGPathAddRelativeArc(CGMutablePathRef p, const CGAffineTransform *m, CGFloat x, CGFloat y, CGFloat r, CGFloat from, CGFloat delta), CGPathAddArcToPoint(CGMutablePathRef p, const CGAffineTransform *m, CGFloat ax, CGFloat ay, CGFloat bx, CGFloat by, CGFloat r), CGPathAddPath(CGMutablePathRef p, const CGAffineTransform *m, CGPathRef q);
CG_EXTERN CGPoint CGPathGetCurrentPoint(CGPathRef p);
CG_EXTERN CGRect CGPathGetBoundingBox(CGPathRef p), CGPathGetPathBoundingBox(CGPathRef p);
CG_EXTERN void CGPathApply(CGPathRef p, void *info, CGPathApplierFunction f);

/* ---- Colours */
typedef CF_ENUM(int32_t, CGColorSpaceModel) { kCGColorSpaceModelUnknown = -1, kCGColorSpaceModelMonochrome, kCGColorSpaceModelRGB, kCGColorSpaceModelCMYK, kCGColorSpaceModelLab, kCGColorSpaceModelDeviceN, kCGColorSpaceModelIndexed, kCGColorSpaceModelPattern, kCGColorSpaceModelXYZ };
typedef CF_ENUM(int32_t, CGColorRenderingIntent) { kCGRenderingIntentDefault, kCGRenderingIntentAbsoluteColorimetric, kCGRenderingIntentRelativeColorimetric, kCGRenderingIntentPerceptual, kCGRenderingIntentSaturation };
CG_EXTERN const CFStringRef kCGColorSpaceGenericGray, kCGColorSpaceGenericRGB, kCGColorSpaceGenericCMYK, kCGColorSpaceGenericRGBLinear, kCGColorSpaceAdobeRGB1998, kCGColorSpaceSRGB, kCGColorSpaceGenericGrayGamma2_2, kCGColorSpaceDisplayP3, kCGColorSpaceLinearSRGB, kCGColorSpaceExtendedSRGB, kCGColorSpaceExtendedLinearSRGB, kCGColorSpaceExtendedDisplayP3, kCGColorSpaceExtendedLinearDisplayP3, kCGColorSpaceLinearGray, kCGColorSpaceExtendedGray, kCGColorSpaceITUR_709, kCGColorSpaceITUR_2100_PQ;
CG_EXTERN CFTypeID CGColorSpaceGetTypeID(void);
CG_EXTERN CGColorSpaceRef CGColorSpaceCreateDeviceGray(void), CGColorSpaceCreateDeviceRGB(void), CGColorSpaceCreateDeviceCMYK(void), CGColorSpaceCreateWithName(CFStringRef name), CGColorSpaceCreateWithICCData(CFTypeRef data), CGColorSpaceCreateWithPropertyList(CFPropertyListRef list), CGColorSpaceCreatePattern(CGColorSpaceRef base);
CG_EXTERN CGColorSpaceRef CGColorSpaceCreateLab(const CGFloat white[3], const CGFloat black[3], const CGFloat range[4]), CGColorSpaceCreateIndexed(CGColorSpaceRef base, size_t last, const unsigned char *table);
CG_EXTERN CGColorSpaceRef CGColorSpaceRetain(CGColorSpaceRef s), CGColorSpaceGetBaseColorSpace(CGColorSpaceRef s);
CG_EXTERN void CGColorSpaceRelease(CGColorSpaceRef s);
CG_EXTERN size_t CGColorSpaceGetNumberOfComponents(CGColorSpaceRef s), CGColorSpaceGetColorTableCount(CGColorSpaceRef s);
CG_EXTERN void CGColorSpaceGetColorTable(CGColorSpaceRef s, uint8_t *table);
CG_EXTERN CGColorSpaceModel CGColorSpaceGetModel(CGColorSpaceRef s);
CG_EXTERN CFStringRef CGColorSpaceCopyName(CGColorSpaceRef s), CGColorSpaceGetName(CGColorSpaceRef s);
CG_EXTERN CFDataRef CGColorSpaceCopyICCData(CGColorSpaceRef s);
CG_EXTERN CFPropertyListRef CGColorSpaceCopyPropertyList(CGColorSpaceRef s);
CG_EXTERN bool CGColorSpaceSupportsOutput(CGColorSpaceRef s), CGColorSpaceIsWideGamutRGB(CGColorSpaceRef s);
CG_EXTERN const CFStringRef kCGColorWhite, kCGColorBlack, kCGColorClear;
CG_EXTERN CFTypeID CGColorGetTypeID(void);
CG_EXTERN CGColorRef CGColorCreate(CGColorSpaceRef s, const CGFloat *c), CGColorCreateGenericGray(CGFloat g, CGFloat a), CGColorCreateGenericRGB(CGFloat r, CGFloat g, CGFloat b, CGFloat a), CGColorCreateSRGB(CGFloat r, CGFloat g, CGFloat b, CGFloat a), CGColorCreateGenericCMYK(CGFloat c, CGFloat m, CGFloat y, CGFloat k, CGFloat a), CGColorCreateCopy(CGColorRef c), CGColorCreateCopyWithAlpha(CGColorRef c, CGFloat a), CGColorCreateWithPattern(CGColorSpaceRef s, CGPatternRef p, const CGFloat *c), CGColorCreateCopyByMatchingToColorSpace(CGColorSpaceRef s, CGColorRenderingIntent i, CGColorRef c, CFDictionaryRef o), CGColorGetConstantColor(CFStringRef name), CGColorRetain(CGColorRef c);
CG_EXTERN void CGColorRelease(CGColorRef c);
CG_EXTERN bool CGColorEqualToColor(CGColorRef a, CGColorRef b);
CG_EXTERN size_t CGColorGetNumberOfComponents(CGColorRef c);
CG_EXTERN const CGFloat *CGColorGetComponents(CGColorRef c);
CG_EXTERN CGFloat CGColorGetAlpha(CGColorRef c);
CG_EXTERN CGColorSpaceRef CGColorGetColorSpace(CGColorRef c);
CG_EXTERN CGPatternRef CGColorGetPattern(CGColorRef c);
typedef CF_ENUM(int32_t, CGPatternTiling) { kCGPatternTilingNoDistortion, kCGPatternTilingConstantSpacingMinimalDistortion, kCGPatternTilingConstantSpacing };
typedef struct CGPatternCallbacks { unsigned version; void (*drawPattern)(void *info, CGContextRef c); void (*releaseInfo)(void *info); } CGPatternCallbacks;
CG_EXTERN CFTypeID CGPatternGetTypeID(void);
CG_EXTERN CGPatternRef CGPatternCreate(void *info, CGRect bounds, CGAffineTransform m, CGFloat xstep, CGFloat ystep, CGPatternTiling tiling, bool colored, const CGPatternCallbacks *f), CGPatternRetain(CGPatternRef p);
CG_EXTERN void CGPatternRelease(CGPatternRef p);
typedef struct CGFunctionCallbacks { unsigned version; void (*evaluate)(void *info, const CGFloat *in, CGFloat *out); void (*releaseInfo)(void *info); } CGFunctionCallbacks;
CG_EXTERN CFTypeID CGFunctionGetTypeID(void), CGGradientGetTypeID(void), CGShadingGetTypeID(void);
CG_EXTERN CGFunctionRef CGFunctionCreate(void *info, size_t in, const CGFloat *domain, size_t out, const CGFloat *range, const CGFunctionCallbacks *f), CGFunctionRetain(CGFunctionRef f);
CG_EXTERN void CGFunctionRelease(CGFunctionRef f);
typedef CF_OPTIONS(uint32_t, CGGradientDrawingOptions) { kCGGradientDrawsBeforeStartLocation = 1, kCGGradientDrawsAfterEndLocation = 2 };
CG_EXTERN CGGradientRef CGGradientCreateWithColorComponents(CGColorSpaceRef s, const CGFloat *c, const CGFloat *at, size_t n), CGGradientCreateWithColors(CGColorSpaceRef s, CFArrayRef colors, const CGFloat *at), CGGradientRetain(CGGradientRef g);
CG_EXTERN void CGGradientRelease(CGGradientRef g);
CG_EXTERN CGShadingRef CGShadingCreateAxial(CGColorSpaceRef s, CGPoint a, CGPoint b, CGFunctionRef f, bool before, bool after), CGShadingCreateRadial(CGColorSpaceRef s, CGPoint a, CGFloat ra, CGPoint b, CGFloat rb, CGFunctionRef f, bool before, bool after), CGShadingRetain(CGShadingRef s);
CG_EXTERN void CGShadingRelease(CGShadingRef s);

/* ---- Data and images */
typedef size_t (*CGDataProviderGetBytesCallback)(void *info, void *buffer, size_t n);
typedef off_t (*CGDataProviderSkipForwardCallback)(void *info, off_t n);
typedef void (*CGDataProviderRewindCallback)(void *info);
typedef void (*CGDataProviderReleaseInfoCallback)(void *info);
typedef struct CGDataProviderSequentialCallbacks { unsigned version; CGDataProviderGetBytesCallback getBytes; CGDataProviderSkipForwardCallback skipForward; CGDataProviderRewindCallback rewind; CGDataProviderReleaseInfoCallback releaseInfo; } CGDataProviderSequentialCallbacks;
typedef struct CGDataProviderDirectCallbacks { unsigned version; const void *(*getBytePointer)(void *info); void (*releaseBytePointer)(void *info, const void *p); size_t (*getBytesAtPosition)(void *info, void *buffer, off_t at, size_t n); void (*releaseInfo)(void *info); } CGDataProviderDirectCallbacks;
typedef void (*CGDataProviderReleaseDataCallback)(void *info, const void *data, size_t size);
CG_EXTERN CFTypeID CGDataProviderGetTypeID(void), CGDataConsumerGetTypeID(void);
CG_EXTERN CGDataProviderRef CGDataProviderCreateWithData(void *info, const void *data, size_t size, CGDataProviderReleaseDataCallback f), CGDataProviderCreateWithCFData(CFDataRef d), CGDataProviderCreateWithURL(CFURLRef u), CGDataProviderCreateWithFilename(const char *path), CGDataProviderCreateSequential(void *info, const CGDataProviderSequentialCallbacks *f), CGDataProviderCreateDirect(void *info, off_t size, const CGDataProviderDirectCallbacks *f), CGDataProviderRetain(CGDataProviderRef p);
CG_EXTERN void CGDataProviderRelease(CGDataProviderRef p);
CG_EXTERN CFDataRef CGDataProviderCopyData(CGDataProviderRef p);
typedef struct CGDataConsumerCallbacks { size_t (*putBytes)(void *info, const void *buffer, size_t n); void (*releaseConsumer)(void *info); } CGDataConsumerCallbacks;
CG_EXTERN CGDataConsumerRef CGDataConsumerCreate(void *info, const CGDataConsumerCallbacks *f), CGDataConsumerCreateWithCFData(CFMutableDataRef d), CGDataConsumerCreateWithURL(CFURLRef u), CGDataConsumerRetain(CGDataConsumerRef c);
CG_EXTERN void CGDataConsumerRelease(CGDataConsumerRef c);
typedef CF_ENUM(uint32_t, CGImageAlphaInfo) { kCGImageAlphaNone, kCGImageAlphaPremultipliedLast, kCGImageAlphaPremultipliedFirst, kCGImageAlphaLast, kCGImageAlphaFirst, kCGImageAlphaNoneSkipLast, kCGImageAlphaNoneSkipFirst, kCGImageAlphaOnly };
typedef CF_OPTIONS(uint32_t, CGBitmapInfo) { kCGBitmapAlphaInfoMask = 0x1F, kCGBitmapFloatInfoMask = 0xF00, kCGBitmapFloatComponents = 1 << 8, kCGBitmapByteOrderMask = 0x7000, kCGBitmapByteOrderDefault = 0, kCGBitmapByteOrder16Little = 1 << 12, kCGBitmapByteOrder32Little = 2 << 12, kCGBitmapByteOrder16Big = 3 << 12, kCGBitmapByteOrder32Big = 4 << 12 };
#define kCGBitmapByteOrder16Host kCGBitmapByteOrder16Little
#define kCGBitmapByteOrder32Host kCGBitmapByteOrder32Little
typedef CF_ENUM(int32_t, CGInterpolationQuality) { kCGInterpolationDefault, kCGInterpolationNone, kCGInterpolationLow, kCGInterpolationHigh, kCGInterpolationMedium };
CG_EXTERN CFTypeID CGImageGetTypeID(void);
CG_EXTERN CGImageRef CGImageCreate(size_t w, size_t h, size_t bpc, size_t bpp, size_t row, CGColorSpaceRef s, CGBitmapInfo info, CGDataProviderRef p, const CGFloat *decode, bool smooth, CGColorRenderingIntent i), CGImageMaskCreate(size_t w, size_t h, size_t bpc, size_t bpp, size_t row, CGDataProviderRef p, const CGFloat *decode, bool smooth), CGImageCreateCopy(CGImageRef i), CGImageCreateWithImageInRect(CGImageRef i, CGRect r), CGImageCreateWithMask(CGImageRef i, CGImageRef mask), CGImageCreateWithMaskingColors(CGImageRef i, const CGFloat *c), CGImageCreateCopyWithColorSpace(CGImageRef i, CGColorSpaceRef s), CGImageRetain(CGImageRef i);
CG_EXTERN void CGImageRelease(CGImageRef i);
CG_EXTERN bool CGImageIsMask(CGImageRef i), CGImageGetShouldInterpolate(CGImageRef i);
CG_EXTERN size_t CGImageGetWidth(CGImageRef i), CGImageGetHeight(CGImageRef i), CGImageGetBitsPerComponent(CGImageRef i), CGImageGetBitsPerPixel(CGImageRef i), CGImageGetBytesPerRow(CGImageRef i);
CG_EXTERN CGColorSpaceRef CGImageGetColorSpace(CGImageRef i);
CG_EXTERN CGImageAlphaInfo CGImageGetAlphaInfo(CGImageRef i);
CG_EXTERN CGDataProviderRef CGImageGetDataProvider(CGImageRef i);
CG_EXTERN const CGFloat *CGImageGetDecode(CGImageRef i);
CG_EXTERN CGColorRenderingIntent CGImageGetRenderingIntent(CGImageRef i);
CG_EXTERN CGBitmapInfo CGImageGetBitmapInfo(CGImageRef i);

/* ---- Drawing */
typedef CF_ENUM(int32_t, CGBlendMode) { kCGBlendModeNormal, kCGBlendModeMultiply, kCGBlendModeScreen, kCGBlendModeOverlay, kCGBlendModeDarken, kCGBlendModeLighten, kCGBlendModeColorDodge, kCGBlendModeColorBurn, kCGBlendModeSoftLight, kCGBlendModeHardLight, kCGBlendModeDifference, kCGBlendModeExclusion, kCGBlendModeHue, kCGBlendModeSaturation, kCGBlendModeColor, kCGBlendModeLuminosity, kCGBlendModeClear, kCGBlendModeCopy, kCGBlendModeSourceIn, kCGBlendModeSourceOut, kCGBlendModeSourceAtop, kCGBlendModeDestinationOver, kCGBlendModeDestinationIn, kCGBlendModeDestinationOut, kCGBlendModeDestinationAtop, kCGBlendModeXOR, kCGBlendModePlusDarker, kCGBlendModePlusLighter };
CG_EXTERN CFTypeID CGContextGetTypeID(void);
typedef void (*CGBitmapContextReleaseDataCallback)(void *info, void *data);
CG_EXTERN CGContextRef CGBitmapContextCreate(void *data, size_t w, size_t h, size_t bpc, size_t row, CGColorSpaceRef s, uint32_t info), CGBitmapContextCreateWithData(void *data, size_t w, size_t h, size_t bpc, size_t row, CGColorSpaceRef s, uint32_t info, CGBitmapContextReleaseDataCallback f, void *arg), CGContextRetain(CGContextRef c);
CG_EXTERN void CGContextRelease(CGContextRef c);
CG_EXTERN void *CGBitmapContextGetData(CGContextRef c);
CG_EXTERN size_t CGBitmapContextGetWidth(CGContextRef c), CGBitmapContextGetHeight(CGContextRef c), CGBitmapContextGetBitsPerComponent(CGContextRef c), CGBitmapContextGetBitsPerPixel(CGContextRef c), CGBitmapContextGetBytesPerRow(CGContextRef c);
CG_EXTERN CGColorSpaceRef CGBitmapContextGetColorSpace(CGContextRef c);
CG_EXTERN CGImageAlphaInfo CGBitmapContextGetAlphaInfo(CGContextRef c);
CG_EXTERN CGBitmapInfo CGBitmapContextGetBitmapInfo(CGContextRef c);
CG_EXTERN CGImageRef CGBitmapContextCreateImage(CGContextRef c);
CG_EXTERN void CGContextSaveGState(CGContextRef c), CGContextRestoreGState(CGContextRef c), CGContextFlush(CGContextRef c), CGContextSynchronize(CGContextRef c);
CG_EXTERN void CGContextScaleCTM(CGContextRef c, CGFloat x, CGFloat y), CGContextTranslateCTM(CGContextRef c, CGFloat x, CGFloat y), CGContextRotateCTM(CGContextRef c, CGFloat angle), CGContextConcatCTM(CGContextRef c, CGAffineTransform t);
CG_EXTERN CGAffineTransform CGContextGetCTM(CGContextRef c), CGContextGetUserSpaceToDeviceSpaceTransform(CGContextRef c);
CG_EXTERN CGPoint CGContextConvertPointToDeviceSpace(CGContextRef c, CGPoint p), CGContextConvertPointToUserSpace(CGContextRef c, CGPoint p);
CG_EXTERN CGSize CGContextConvertSizeToDeviceSpace(CGContextRef c, CGSize s), CGContextConvertSizeToUserSpace(CGContextRef c, CGSize s);
CG_EXTERN CGRect CGContextConvertRectToDeviceSpace(CGContextRef c, CGRect r), CGContextConvertRectToUserSpace(CGContextRef c, CGRect r);
CG_EXTERN void CGContextSetLineWidth(CGContextRef c, CGFloat w), CGContextSetLineCap(CGContextRef c, CGLineCap v), CGContextSetLineJoin(CGContextRef c, CGLineJoin v), CGContextSetMiterLimit(CGContextRef c, CGFloat v), CGContextSetLineDash(CGContextRef c, CGFloat phase, const CGFloat *lengths, size_t n), CGContextSetFlatness(CGContextRef c, CGFloat v), CGContextSetAlpha(CGContextRef c, CGFloat a), CGContextSetBlendMode(CGContextRef c, CGBlendMode m), CGContextSetInterpolationQuality(CGContextRef c, CGInterpolationQuality q), CGContextSetShouldAntialias(CGContextRef c, bool v), CGContextSetAllowsAntialiasing(CGContextRef c, bool v), CGContextSetRenderingIntent(CGContextRef c, CGColorRenderingIntent i);
CG_EXTERN CGInterpolationQuality CGContextGetInterpolationQuality(CGContextRef c);
CG_EXTERN void CGContextBeginPath(CGContextRef c), CGContextClosePath(CGContextRef c), CGContextMoveToPoint(CGContextRef c, CGFloat x, CGFloat y), CGContextAddLineToPoint(CGContextRef c, CGFloat x, CGFloat y), CGContextAddCurveToPoint(CGContextRef c, CGFloat ax, CGFloat ay, CGFloat bx, CGFloat by, CGFloat x, CGFloat y), CGContextAddQuadCurveToPoint(CGContextRef c, CGFloat cx, CGFloat cy, CGFloat x, CGFloat y), CGContextAddRect(CGContextRef c, CGRect r), CGContextAddRects(CGContextRef c, const CGRect *r, size_t n), CGContextAddLines(CGContextRef c, const CGPoint *p, size_t n), CGContextAddEllipseInRect(CGContextRef c, CGRect r), CGContextAddArc(CGContextRef c, CGFloat x, CGFloat y, CGFloat r, CGFloat from, CGFloat to, int clockwise), CGContextAddArcToPoint(CGContextRef c, CGFloat ax, CGFloat ay, CGFloat bx, CGFloat by, CGFloat r), CGContextAddPath(CGContextRef c, CGPathRef p), CGContextReplacePathWithStrokedPath(CGContextRef c);
CG_EXTERN bool CGContextIsPathEmpty(CGContextRef c), CGContextPathContainsPoint(CGContextRef c, CGPoint p, CGPathDrawingMode m);
CG_EXTERN CGPoint CGContextGetPathCurrentPoint(CGContextRef c);
CG_EXTERN CGRect CGContextGetPathBoundingBox(CGContextRef c), CGContextGetClipBoundingBox(CGContextRef c);
CG_EXTERN CGPathRef CGContextCopyPath(CGContextRef c);
CG_EXTERN void CGContextDrawPath(CGContextRef c, CGPathDrawingMode m), CGContextFillPath(CGContextRef c), CGContextEOFillPath(CGContextRef c), CGContextStrokePath(CGContextRef c), CGContextFillRect(CGContextRef c, CGRect r), CGContextFillRects(CGContextRef c, const CGRect *r, size_t n), CGContextStrokeRect(CGContextRef c, CGRect r), CGContextStrokeRectWithWidth(CGContextRef c, CGRect r, CGFloat w), CGContextClearRect(CGContextRef c, CGRect r), CGContextFillEllipseInRect(CGContextRef c, CGRect r), CGContextStrokeEllipseInRect(CGContextRef c, CGRect r), CGContextStrokeLineSegments(CGContextRef c, const CGPoint *p, size_t n);
CG_EXTERN void CGContextClip(CGContextRef c), CGContextEOClip(CGContextRef c), CGContextResetClip(CGContextRef c), CGContextClipToRect(CGContextRef c, CGRect r), CGContextClipToRects(CGContextRef c, const CGRect *r, size_t n), CGContextClipToMask(CGContextRef c, CGRect r, CGImageRef mask);
CG_EXTERN void CGContextSetFillColorWithColor(CGContextRef c, CGColorRef v), CGContextSetStrokeColorWithColor(CGContextRef c, CGColorRef v), CGContextSetFillColorSpace(CGContextRef c, CGColorSpaceRef s), CGContextSetStrokeColorSpace(CGContextRef c, CGColorSpaceRef s), CGContextSetFillColor(CGContextRef c, const CGFloat *v), CGContextSetStrokeColor(CGContextRef c, const CGFloat *v), CGContextSetFillPattern(CGContextRef c, CGPatternRef p, const CGFloat *v), CGContextSetStrokePattern(CGContextRef c, CGPatternRef p, const CGFloat *v), CGContextSetPatternPhase(CGContextRef c, CGSize s);
CG_EXTERN void CGContextSetGrayFillColor(CGContextRef c, CGFloat g, CGFloat a), CGContextSetGrayStrokeColor(CGContextRef c, CGFloat g, CGFloat a), CGContextSetRGBFillColor(CGContextRef c, CGFloat r, CGFloat g, CGFloat b, CGFloat a), CGContextSetRGBStrokeColor(CGContextRef c, CGFloat r, CGFloat g, CGFloat b, CGFloat a), CGContextSetCMYKFillColor(CGContextRef x, CGFloat c, CGFloat m, CGFloat y, CGFloat k, CGFloat a), CGContextSetCMYKStrokeColor(CGContextRef x, CGFloat c, CGFloat m, CGFloat y, CGFloat k, CGFloat a);
CG_EXTERN void CGContextSetShadow(CGContextRef c, CGSize offset, CGFloat blur), CGContextSetShadowWithColor(CGContextRef c, CGSize offset, CGFloat blur, CGColorRef color);
CG_EXTERN void CGContextDrawImage(CGContextRef c, CGRect r, CGImageRef i), CGContextDrawTiledImage(CGContextRef c, CGRect r, CGImageRef i), CGContextDrawLinearGradient(CGContextRef c, CGGradientRef g, CGPoint a, CGPoint b, CGGradientDrawingOptions o), CGContextDrawRadialGradient(CGContextRef c, CGGradientRef g, CGPoint a, CGFloat ra, CGPoint b, CGFloat rb, CGGradientDrawingOptions o), CGContextDrawShading(CGContextRef c, CGShadingRef s);
CG_EXTERN void CGContextBeginTransparencyLayer(CGContextRef c, CFDictionaryRef info), CGContextBeginTransparencyLayerWithRect(CGContextRef c, CGRect r, CFDictionaryRef info), CGContextEndTransparencyLayer(CGContextRef c);

/* ---- Fonts and text */
typedef struct CGFont *CGFontRef;
typedef unsigned short CGFontIndex;
typedef CGFontIndex CGGlyph;
#define kCGFontIndexInvalid ((CGFontIndex)-1)
#define kCGGlyphMax kCGFontIndexInvalid
typedef CF_ENUM(int32_t, CGTextDrawingMode) { kCGTextFill, kCGTextStroke, kCGTextFillStroke, kCGTextInvisible, kCGTextFillClip, kCGTextStrokeClip, kCGTextFillStrokeClip, kCGTextClip };
CG_EXTERN CFTypeID CGFontGetTypeID(void);
CG_EXTERN CGFontRef CGFontCreateWithDataProvider(CGDataProviderRef p), CGFontCreateWithFontName(CFStringRef name), CGFontCreateCopyWithVariations(CGFontRef f, CFDictionaryRef v), CGFontRetain(CGFontRef f);
CG_EXTERN void CGFontRelease(CGFontRef f);
CG_EXTERN size_t CGFontGetNumberOfGlyphs(CGFontRef f);
CG_EXTERN int CGFontGetUnitsPerEm(CGFontRef f), CGFontGetAscent(CGFontRef f), CGFontGetDescent(CGFontRef f), CGFontGetLeading(CGFontRef f), CGFontGetCapHeight(CGFontRef f), CGFontGetXHeight(CGFontRef f);
CG_EXTERN CFStringRef CGFontCopyPostScriptName(CGFontRef f), CGFontCopyFullName(CGFontRef f), CGFontCopyGlyphNameForGlyph(CGFontRef f, CGGlyph g);
CG_EXTERN CGRect CGFontGetFontBBox(CGFontRef f);
CG_EXTERN CGFloat CGFontGetItalicAngle(CGFontRef f), CGFontGetStemV(CGFontRef f);
CG_EXTERN bool CGFontGetGlyphAdvances(CGFontRef f, const CGGlyph *g, size_t n, int *advances), CGFontGetGlyphBBoxes(CGFontRef f, const CGGlyph *g, size_t n, CGRect *boxes);
// Older functions that programs with their own text drawing still use.
CG_EXTERN void CGFontGetGlyphsForUnichars(CGFontRef f, const UniChar *c, CGGlyph *g, size_t n);
CG_EXTERN CGFontRef CGContextGetFont(CGContextRef c);
CG_EXTERN CGGlyph CGFontGetGlyphWithGlyphName(CGFontRef f, CFStringRef name);
CG_EXTERN CFArrayRef CGFontCopyTableTags(CGFontRef f), CGFontCopyVariationAxes(CGFontRef f);
CG_EXTERN CFDictionaryRef CGFontCopyVariations(CGFontRef f);
CG_EXTERN CFDataRef CGFontCopyTableForTag(CGFontRef f, uint32_t tag);
CG_EXTERN void CGContextSetFont(CGContextRef c, CGFontRef f), CGContextSetFontSize(CGContextRef c, CGFloat s), CGContextSetCharacterSpacing(CGContextRef c, CGFloat s), CGContextSetTextDrawingMode(CGContextRef c, CGTextDrawingMode m), CGContextSetTextMatrix(CGContextRef c, CGAffineTransform t), CGContextSetTextPosition(CGContextRef c, CGFloat x, CGFloat y);
CG_EXTERN CGAffineTransform CGContextGetTextMatrix(CGContextRef c);
CG_EXTERN CGPoint CGContextGetTextPosition(CGContextRef c);
CG_EXTERN void CGContextShowGlyphsAtPositions(CGContextRef c, const CGGlyph *g, const CGPoint *at, size_t n), CGContextShowGlyphsWithAdvances(CGContextRef c, const CGGlyph *g, const CGSize *advances, size_t n), CGContextShowGlyphsAtPoint(CGContextRef c, CGFloat x, CGFloat y, const CGGlyph *g, size_t n);
CG_EXTERN void CGContextSetShouldSmoothFonts(CGContextRef c, bool v), CGContextSetAllowsFontSmoothing(CGContextRef c, bool v), CGContextSetShouldSubpixelPositionFonts(CGContextRef c, bool v), CGContextSetAllowsFontSubpixelPositioning(CGContextRef c, bool v), CGContextSetShouldSubpixelQuantizeFonts(CGContextRef c, bool v), CGContextSetAllowsFontSubpixelQuantization(CGContextRef c, bool v), CGContextSetFontSmoothingStyle(CGContextRef c, int v);
CG_EXTERN int CGContextGetFontSmoothingStyle(CGContextRef c);
CG_EXTERN CFTypeID CGLayerGetTypeID(void);
CG_EXTERN CGLayerRef CGLayerCreateWithContext(CGContextRef c, CGSize s, CFDictionaryRef info), CGLayerRetain(CGLayerRef l);
CG_EXTERN void CGLayerRelease(CGLayerRef l);
CG_EXTERN CGSize CGLayerGetSize(CGLayerRef l);
CG_EXTERN CGContextRef CGLayerGetContext(CGLayerRef l);
CG_EXTERN void CGContextDrawLayerInRect(CGContextRef c, CGRect r, CGLayerRef l), CGContextDrawLayerAtPoint(CGContextRef c, CGPoint p, CGLayerRef l);
CF_EXTERN_C_END
