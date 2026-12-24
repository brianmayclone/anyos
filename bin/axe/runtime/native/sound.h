// Sound between the audio driver of Android and the desktop.
#pragma once
#include <stddef.h>

// Sound of the microphone. Nothing ends the recording.
void axe_heard(const char *sound, size_t size);
// Whether the app announced that it records.
void axe_may_record(bool yes);
