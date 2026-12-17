// SPDX-License-Identifier: MIT
// Play an original two-tone clip through the default OpenAL device.
// The guest harness checks the audio reaching the emulated sound card.
#include <AL/al.h>
#include <AL/alc.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <unistd.h>

#define CHECK(expr) do { if (!(expr)) { \
    fprintf(stderr, "LXE_OPENAL_FAIL line %d\n", __LINE__); return 1; \
} } while (0)

enum { RATE = 48000, HALF = RATE * 3 / 2 };
static int16_t samples[2 * HALF];

int main(void) {
    ALCdevice *device = alcOpenDevice(NULL);
    CHECK(device);
    ALCcontext *context = alcCreateContext(device, NULL);
    CHECK(context && alcMakeContextCurrent(context));
    printf("OpenAL renderer: %s\n", alGetString(AL_RENDERER));
    for (int i = 0; i < 2 * HALF; i++) {
        const double hz = i < HALF ? 440 : 660;
        samples[i] = (int16_t)(12000 * sin(2 * M_PI * hz * i / RATE));
    }

    ALuint buffer, source;
    alGenBuffers(1, &buffer);
    alBufferData(buffer, AL_FORMAT_MONO16, samples, sizeof(samples), RATE);
    alGenSources(1, &source);
    alSourcei(source, AL_BUFFER, buffer);
    CHECK(alGetError() == AL_NO_ERROR);
    alSourcePlay(source);
    ALint state = AL_INITIAL;
    alGetSourcei(source, AL_SOURCE_STATE, &state);
    CHECK(alGetError() == AL_NO_ERROR && state == AL_PLAYING);
    for (int i = 0; state == AL_PLAYING && i < 1000; i++) {
        usleep(10000);
        alGetSourcei(source, AL_SOURCE_STATE, &state);
    }
    CHECK(alGetError() == AL_NO_ERROR && state == AL_STOPPED);
    alDeleteSources(1, &source);
    alDeleteBuffers(1, &buffer);
    CHECK(alGetError() == AL_NO_ERROR);
    CHECK(alcMakeContextCurrent(NULL));
    alcDestroyContext(context);
    CHECK(alcCloseDevice(device));
    puts("LXE_OPENAL_OK");
    return 0;
}
