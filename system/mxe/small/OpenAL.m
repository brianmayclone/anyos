// The sound interface of games that macOS still has. No device can be opened, so programs use Core Audio.
#include <stddef.h>
void *alcOpenDevice(const char *name) { return NULL; } void *alcCaptureOpenDevice(const char *name, unsigned rate, int format, int size) { return NULL; } void *alcCreateContext(void *device, const int *a) { return NULL; }
int alcGetError(void *device) { return 0xA001; } // no such device
const char *alcGetString(void *device, int what) { return ""; } const char *alGetString(int what) { return ""; }
void alcGetIntegerv(void *device, int what, int room, int *out) { for (int i = 0; out && i < room; i++) out[i] = 0; }
int alGetError(void) { return 0xA004; } // needs a context
#define NO(name) long name(void) { return 0; }
NO(alBufferData) NO(alDeleteBuffers) NO(alDeleteSources) NO(alDistanceModel) NO(alDopplerFactor) NO(alGenBuffers) NO(alGenSources) NO(alGetEnumValue) NO(alGetFloat) NO(alGetInteger) NO(alGetListenerf) NO(alGetListenerfv) NO(alGetSourcef) NO(alGetSourcefv) NO(alGetSourcei) NO(alIsExtensionPresent) NO(alListenerf) NO(alListenerfv) NO(alSourcePause) NO(alSourcePlay) NO(alSourceQueueBuffers) NO(alSourceRewind) NO(alSourceStop) NO(alSourceUnqueueBuffers) NO(alSourcef) NO(alSourcefv) NO(alSourcei) NO(alSpeedOfSound) NO(alcCaptureCloseDevice) NO(alcCaptureSamples) NO(alcCaptureStart) NO(alcCaptureStop) NO(alcCloseDevice) NO(alcDestroyContext) NO(alcGetEnumValue) NO(alcIsExtensionPresent) NO(alcMakeContextCurrent) NO(alcProcessContext) NO(alcSuspendContext)
