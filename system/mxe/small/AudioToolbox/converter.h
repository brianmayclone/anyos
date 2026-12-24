// Converters between formats of sound, shared by the files of AudioToolbox.
#pragma once
#include "../sound.h"

typedef OSStatus (*Source)(void *, UInt32 *, Buffers *, void **, void *);
typedef struct { UInt32 magic; Format from, to; float *held[MOST_CHANNELS]; UInt32 have, room; double at; SInt32 map[MOST_CHANNELS]; struct Coder *coder; } Converter; // held[0] is the sample before `at` 1
enum { BAD_CONVERSION = 'fmt?', BAD_SIZE = '!siz', NO_PROPERTY = 'prop' };

OSStatus AudioConverterNew(const Format *from, const Format *to, Converter **out);
OSStatus AudioConverterDispose(Converter *c);
OSStatus AudioConverterReset(Converter *c);
OSStatus AudioConverterSetProperty(Converter *c, UInt32 what, UInt32 n, const void *v);
OSStatus AudioConverterFillComplexBuffer(Converter *c, Source f, void *x, UInt32 *n, Buffers *b, void *places);
