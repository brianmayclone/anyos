// Names of the properties of pictures.
#include <CoreFoundation/CoreFoundation.h>
#define NAME(k, v) const CFStringRef k = CFSTR(v);
NAME(kCVImageBufferFieldDetailSpatialFirstLineEarly, "SpatialFirstLineEarly") NAME(kCVImageBufferFieldDetailSpatialFirstLineLate, "SpatialFirstLineLate")
NAME(kCVMetalTextureCacheMaximumTextureAgeKey, "MaximumTextureAge") NAME(kCVMetalTextureUsage, "CVMetalTextureUsage")
