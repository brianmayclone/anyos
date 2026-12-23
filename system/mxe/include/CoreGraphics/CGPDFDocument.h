/* Part of the macOS interface that MXE provides. Written from its documentation. */
#pragma once
#include <CoreGraphics/CoreGraphics.h>
CF_ASSUME_NONNULL_BEGIN
typedef struct CGPDFDocument *CGPDFDocumentRef;
typedef struct CGPDFPage *CGPDFPageRef;
typedef CF_ENUM(int32_t, CGPDFBox) { kCGPDFMediaBox, kCGPDFCropBox, kCGPDFBleedBox, kCGPDFTrimBox, kCGPDFArtBox };
CG_EXTERN CGPDFDocumentRef _Nullable CGPDFDocumentCreateWithProvider(CGDataProviderRef _Nullable p), CGPDFDocumentCreateWithURL(CFURLRef _Nullable u), CGPDFDocumentRetain(CGPDFDocumentRef _Nullable d), CGPDFPageGetDocument(CGPDFPageRef _Nullable p);
CG_EXTERN void CGPDFDocumentRelease(CGPDFDocumentRef _Nullable d), CGPDFPageRelease(CGPDFPageRef _Nullable p), CGPDFDocumentGetVersion(CGPDFDocumentRef _Nullable d, int *_Nullable major, int *_Nullable minor);
CG_EXTERN size_t CGPDFDocumentGetNumberOfPages(CGPDFDocumentRef _Nullable d), CGPDFPageGetPageNumber(CGPDFPageRef _Nullable p);
CG_EXTERN bool CGPDFDocumentIsEncrypted(CGPDFDocumentRef _Nullable d), CGPDFDocumentIsUnlocked(CGPDFDocumentRef _Nullable d), CGPDFDocumentUnlockWithPassword(CGPDFDocumentRef _Nullable d, const char *word), CGPDFDocumentAllowsPrinting(CGPDFDocumentRef _Nullable d), CGPDFDocumentAllowsCopying(CGPDFDocumentRef _Nullable d);
CG_EXTERN CGPDFPageRef _Nullable CGPDFDocumentGetPage(CGPDFDocumentRef _Nullable d, size_t number), CGPDFPageRetain(CGPDFPageRef _Nullable p);
CG_EXTERN CGRect CGPDFPageGetBoxRect(CGPDFPageRef _Nullable p, CGPDFBox b);
CG_EXTERN int CGPDFPageGetRotationAngle(CGPDFPageRef _Nullable p);
CG_EXTERN CGAffineTransform CGPDFPageGetDrawingTransform(CGPDFPageRef _Nullable p, CGPDFBox b, CGRect r, int rotate, bool keepAspect);
CG_EXTERN CFTypeID CGPDFDocumentGetTypeID(void), CGPDFPageGetTypeID(void);
CG_EXTERN void CGContextDrawPDFPage(CGContextRef _Nullable c, CGPDFPageRef _Nullable p);
CF_ASSUME_NONNULL_END
