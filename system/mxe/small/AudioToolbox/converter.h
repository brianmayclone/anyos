// Converters between formats of sound, shared by the files of AudioToolbox.
#pragma once
#include "../sound.h"

typedef OSStatus (*Source)(void *, UInt32 *, Buffers *, void **, void *);
typedef struct { UInt32 magic; Format from, to; float *held[MOST_CHANNELS]; UInt32 have, room; double at; SInt32 map[MOST_CHANNELS]; } Converter; // held[0] is the sample before `at` 1
enum { BAD_CONVERSION = 'fmt?', BAD_SIZE = '!siz', NO_PROPERTY = 'prop' };
