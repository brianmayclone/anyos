// Sound that arrives in parts. The decoders here work on whole files, so a
// program that parses a stream hears that the kind is not known.
#include <CoreFoundation/CoreFoundation.h>
enum { UNKNOWN_KIND = 'typ?', BAD_STREAM = 'optm' };
OSStatus AudioFileStreamOpen(void *x, void *properties, void *packets, UInt32 hint, void **out) { if (out) *out = NULL; return UNKNOWN_KIND; }
OSStatus AudioFileStreamParseBytes(void *s, UInt32 n, const void *bytes, UInt32 flags) { return BAD_STREAM; }
OSStatus AudioFileStreamGetPropertyInfo(void *s, UInt32 k, UInt32 *size, Boolean *can) { return BAD_STREAM; }
OSStatus AudioFileStreamGetProperty(void *s, UInt32 k, UInt32 *size, void *out) { return BAD_STREAM; }
OSStatus AudioFileStreamClose(void *s) { return BAD_STREAM; }
