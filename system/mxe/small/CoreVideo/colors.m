// The names of colours in films, and the numbers that ITU-T H.273 gives them.
#import <Foundation/Foundation.h>

#define NAMED(name, text) const CFStringRef name = CFSTR(text);

NAMED(kCVImageBufferCleanApertureWidthKey, "Width")
NAMED(kCVImageBufferCleanApertureHeightKey, "Height")
NAMED(kCVImageBufferCleanApertureHorizontalOffsetKey, "HorizontalOffset")
NAMED(kCVImageBufferCleanApertureVerticalOffsetKey, "VerticalOffset")
NAMED(kCVImageBufferDisplayWidthKey, "Width")
NAMED(kCVImageBufferDisplayHeightKey, "Height")
NAMED(kCVImageBufferFieldDetailTemporalTopFirst, "TemporalTopFirst")
NAMED(kCVImageBufferFieldDetailTemporalBottomFirst, "TemporalBottomFirst")
NAMED(kCVImageBufferColorPrimaries_DCI_P3, "DCI_P3")
NAMED(kCVImageBufferColorPrimaries_P22, "P22")
NAMED(kCVImageBufferTransferFunction_Linear, "Linear")
NAMED(kCVImageBufferTransferFunction_SMPTE_ST_428_1, "SMPTE_ST_428_1")
NAMED(kCVPixelFormatComponentRange_FullRange, "FullRange")
NAMED(kCVPixelFormatComponentRange_VideoRange, "VideoRange")

typedef struct { int number; CFStringRef name; } Code;
static CFStringRef name_of(const Code *p, int number) {
  for (; p->name; p++) if (p->number == number) return p->name;
  return NULL;
}

CFStringRef CVColorPrimariesGetStringForIntegerCodePoint(int number) {
  const Code all[] = {{1, CFSTR("ITU_R_709_2")}, {5, CFSTR("EBU_3213")}, {6, CFSTR("SMPTE_C")}, {9, CFSTR("ITU_R_2020")},
                       {11, CFSTR("DCI_P3")}, {12, CFSTR("P3_D65")}, {22, CFSTR("P22")}, {0, NULL}};
  return name_of(all, number);
}
CFStringRef CVTransferFunctionGetStringForIntegerCodePoint(int number) {
  const Code all[] = {{1, CFSTR("ITU_R_709_2")}, {7, CFSTR("SMPTE_240M_1995")}, {8, CFSTR("Linear")}, {13, CFSTR("IEC_sRGB")},
                       {14, CFSTR("ITU_R_2020")}, {15, CFSTR("ITU_R_2020")}, {16, CFSTR("SMPTE_ST_2084_PQ")},
                       {17, CFSTR("SMPTE_ST_428_1")}, {18, CFSTR("ITU_R_2100_HLG")}, {0, NULL}};
  return name_of(all, number);
}
CFStringRef CVYCbCrMatrixGetStringForIntegerCodePoint(int number) {
  const Code all[] = {{1, CFSTR("ITU_R_709_2")}, {5, CFSTR("ITU_R_601_4")}, {6, CFSTR("ITU_R_601_4")}, {7, CFSTR("SMPTE_240M_1995")},
                       {9, CFSTR("ITU_R_2020")}, {0, NULL}};
  return name_of(all, number);
}

typedef struct CGColorSpace *CGColorSpaceRef;
// Pictures carry no colour space of their own here.
CGColorSpaceRef CVImageBufferCreateColorSpaceFromAttachments(CFDictionaryRef notes) { return NULL; }

enum { NO_METAL = -6684 };
int CVMetalTextureCacheCreate(CFAllocatorRef a, CFDictionaryRef c, id device, CFDictionaryRef t, CFTypeRef *out) {
  if (out) *out = NULL;
  return NO_METAL;
}
int CVMetalTextureCacheCreateTextureFromImage(CFAllocatorRef a) { return NO_METAL; }
id CVMetalTextureGetTexture(CFTypeRef t) { return nil; }
void CVMetalTextureCacheFlush(CFTypeRef cache, uint64_t options) { }
Boolean CVIsCompressedPixelFormatAvailable(OSType f) { return false; }
