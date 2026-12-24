/* Part of the macOS interface that MXE provides. Written from its documentation. */
#pragma once
#include <CoreGraphics/CoreGraphics.h>
CF_ASSUME_NONNULL_BEGIN
CG_EXTERN CGContextRef _Nullable CGPDFContextCreate(CGDataConsumerRef _Nullable to, const CGRect *_Nullable media, CFDictionaryRef _Nullable info), CGPDFContextCreateWithURL(CFURLRef _Nullable u, const CGRect *_Nullable media, CFDictionaryRef _Nullable info);
CG_EXTERN void CGPDFContextBeginPage(CGContextRef _Nullable c, CFDictionaryRef _Nullable info), CGPDFContextEndPage(CGContextRef _Nullable c), CGPDFContextClose(CGContextRef _Nullable c), CGPDFContextAddDocumentMetadata(CGContextRef _Nullable c, CFDataRef _Nullable d);
CG_EXTERN void CGPDFContextSetURLForRect(CGContextRef c, CFURLRef u, CGRect r), CGPDFContextAddDestinationAtPoint(CGContextRef c, CFStringRef name, CGPoint p), CGPDFContextSetDestinationForRect(CGContextRef c, CFStringRef name, CGRect r);
CG_EXTERN void CGContextBeginPage(CGContextRef _Nullable c, const CGRect *_Nullable media), CGContextEndPage(CGContextRef _Nullable c);
CG_EXTERN const CFStringRef kCGPDFContextMediaBox, kCGPDFContextCropBox, kCGPDFContextBleedBox, kCGPDFContextTrimBox, kCGPDFContextArtBox, kCGPDFContextTitle, kCGPDFContextAuthor, kCGPDFContextSubject, kCGPDFContextKeywords, kCGPDFContextCreator,
  kCGPDFContextOwnerPassword, kCGPDFContextUserPassword, kCGPDFContextEncryptionKeyLength, kCGPDFContextAllowsPrinting, kCGPDFContextAllowsCopying, kCGPDFContextOutputIntent, kCGPDFContextOutputIntents;
CF_ASSUME_NONNULL_END
