// Converters with AAC on one side. A plain converter works on the other one.
#pragma once
#include "converter.h"
#pragma GCC visibility push(hidden)

typedef struct { SInt64 start; UInt32 frames, bytes; } PacketPlace;

bool compressed(const Format *f);
OSStatus coder_new(Converter *c);
void coder_dispose(Converter *c);
void coder_reset(Converter *c);
OSStatus coder_set(Converter *c, UInt32 what, UInt32 n, const void *v);
/// With `v` NULL only the size.
OSStatus coder_get(Converter *c, UInt32 what, UInt32 *n, void *v, Boolean *writable);
OSStatus coder_fill(Converter *c, Source f, void *x, UInt32 *n, Buffers *b, PacketPlace *places);

#pragma GCC visibility pop
