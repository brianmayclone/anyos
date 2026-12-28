// QEMU WAV capture only. No sound device is opened by the offline suite.
#include "../../system/mxe/small/sound.h"
#include <stdio.h>

typedef OSStatus (*Output)(UInt32, const Stamp *, const Buffers *, const Stamp *, Buffers *, const Stamp *, void *);
extern OSStatus AudioHardwareGetProperty(UInt32, UInt32 *, void *);
extern OSStatus AudioDeviceCreateIOProcID(UInt32, Output, void *, void **);
extern OSStatus AudioDeviceStart(UInt32, void *);
extern OSStatus AudioDeviceStop(UInt32, void *);
extern OSStatus AudioDeviceDestroyIOProcID(UInt32, void *);

enum { FRAMES = 4800 };
static OSStatus tone(UInt32 device, const Stamp *now, const Buffers *in, const Stamp *input,
                     Buffers *out, const Stamp *when, void *state) {
    if (!out || out->count != 1 || out->buffers[0].channels != 2) return -50;
    UInt32 *frame = state;
    float *pcm = out->buffers[0].data;
    for (UInt32 i = 0; i < out->buffers[0].bytes / (2 * sizeof(float)); ++i, ++*frame) {
        float value = *frame < FRAMES ? .1f * sinf(*frame * (float)M_PI / 24) : 0;
        pcm[2 * i] = pcm[2 * i + 1] = value;
    }
    return 0;
}

int main(void) {
    UInt32 output = 0, bytes = sizeof output;
    if (AudioHardwareGetProperty('dOut', &bytes, &output)) return 91;
    if (!output) {
        puts("BLOCKED Core Audio: no default output");
        return 92;
    }
    UInt32 frame = 0;
    void *proc = NULL;
    if (AudioDeviceCreateIOProcID(output, tone, &frame, &proc) || !proc) return 93;
    if (AudioDeviceStart(output, proc)) return 94;
    usleep(400000);
    if (AudioDeviceStop(output, proc) || AudioDeviceDestroyIOProcID(output, proc)) return 95;
    if (frame < FRAMES) return 96;
    puts("PASS Core Audio output");
    return 0;
}
