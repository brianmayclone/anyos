/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#include <CoreGraphics/CoreGraphics.h>
#define IMAGEIO_EXTERN CG_EXTERN
CF_ASSUME_NONNULL_BEGIN
typedef struct CF_BRIDGED_TYPE(id) CGImageSource *CGImageSourceRef;
typedef CF_ENUM(int32_t, CGImageSourceStatus) { kCGImageStatusUnexpectedEOF = -5, kCGImageStatusInvalidData = -4, kCGImageStatusUnknownType = -3, kCGImageStatusReadingHeader = -2, kCGImageStatusIncomplete = -1, kCGImageStatusComplete = 0 };
IMAGEIO_EXTERN CFTypeID CGImageSourceGetTypeID(void);
IMAGEIO_EXTERN CGImageSourceRef _Nullable CGImageSourceCreateWithData(CFDataRef d, CFDictionaryRef _Nullable o);
IMAGEIO_EXTERN CGImageSourceRef _Nullable CGImageSourceCreateWithURL(CFURLRef u, CFDictionaryRef _Nullable o);
IMAGEIO_EXTERN CGImageSourceRef _Nullable CGImageSourceCreateWithDataProvider(CGDataProviderRef p, CFDictionaryRef _Nullable o);
IMAGEIO_EXTERN CFStringRef _Nullable CGImageSourceGetType(CGImageSourceRef s);
IMAGEIO_EXTERN size_t CGImageSourceGetCount(CGImageSourceRef s);
IMAGEIO_EXTERN size_t CGImageSourceGetPrimaryImageIndex(CGImageSourceRef s);
IMAGEIO_EXTERN CGImageSourceStatus CGImageSourceGetStatus(CGImageSourceRef s);
IMAGEIO_EXTERN CGImageSourceStatus CGImageSourceGetStatusAtIndex(CGImageSourceRef s, size_t i);
IMAGEIO_EXTERN CGImageRef _Nullable CGImageSourceCreateImageAtIndex(CGImageSourceRef s, size_t i, CFDictionaryRef _Nullable o);
IMAGEIO_EXTERN CGImageRef _Nullable CGImageSourceCreateThumbnailAtIndex(CGImageSourceRef s, size_t i, CFDictionaryRef _Nullable o);
IMAGEIO_EXTERN CFDictionaryRef _Nullable CGImageSourceCopyProperties(CGImageSourceRef s, CFDictionaryRef _Nullable o);
IMAGEIO_EXTERN CFDictionaryRef _Nullable CGImageSourceCopyPropertiesAtIndex(CGImageSourceRef s, size_t i, CFDictionaryRef _Nullable o);
IMAGEIO_EXTERN CFArrayRef CGImageSourceCopyTypeIdentifiers(void);
IMAGEIO_EXTERN const CFStringRef kCGImageSourceShouldCache, kCGImageSourceShouldCacheImmediately, kCGImageSourceShouldAllowFloat, kCGImageSourceTypeIdentifierHint, kCGImageSourceCreateThumbnailFromImageAlways, kCGImageSourceCreateThumbnailFromImageIfAbsent, kCGImageSourceCreateThumbnailWithTransform, kCGImageSourceThumbnailMaxPixelSize;
IMAGEIO_EXTERN const CFStringRef kCGImagePropertyDPIWidth, kCGImagePropertyDPIHeight, kCGImagePropertyPixelWidth, kCGImagePropertyPixelHeight, kCGImagePropertyDepth, kCGImagePropertyHasAlpha, kCGImagePropertyColorModel, kCGImagePropertyOrientation, kCGImagePropertyFileSize;
typedef struct CGImageDestination *CGImageDestinationRef;
CF_EXPORT CGImageDestinationRef CGImageDestinationCreateWithData(CFMutableDataRef d, CFStringRef type, size_t count, CFDictionaryRef o), CGImageDestinationCreateWithDataConsumer(CGDataConsumerRef c, CFStringRef type, size_t count, CFDictionaryRef o), CGImageDestinationCreateWithURL(CFURLRef u, CFStringRef type, size_t count, CFDictionaryRef o);
CF_EXPORT void CGImageDestinationAddImage(CGImageDestinationRef d, CGImageRef i, CFDictionaryRef o), CGImageDestinationAddImageFromSource(CGImageDestinationRef d, CGImageSourceRef s, size_t n, CFDictionaryRef o), CGImageDestinationSetProperties(CGImageDestinationRef d, CFDictionaryRef o);
CF_EXPORT bool CGImageDestinationFinalize(CGImageDestinationRef d);
CF_EXPORT CFArrayRef CGImageDestinationCopyTypeIdentifiers(void);
CF_EXPORT const CFStringRef kCGImageDestinationLossyCompressionQuality, kCGImageDestinationBackgroundColor;
CF_ASSUME_NONNULL_END
