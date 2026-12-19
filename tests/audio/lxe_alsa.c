// SPDX-License-Identifier: MIT
// Build on Linux and run inside LXE with the packaged ALSA plug-in.
// Only playback is opened. Use a private WAV sink for the test VM.
#include <alsa/asoundlib.h>
#include <math.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

static int play(snd_pcm_t *pcm, unsigned rate, unsigned channels) {
    int error = snd_pcm_set_params(pcm, SND_PCM_FORMAT_S16_LE,
                                   SND_PCM_ACCESS_RW_INTERLEAVED, channels,
                                   rate, 1, 100000);
    if (error < 0) return error;
    const unsigned period = rate / 100;
    short samples[480 * 2];
    for (unsigned frame = 0; frame < period; ++frame) {
        for (unsigned c = 0; c < channels; ++c) {
            unsigned hz = channels == 1 ? 600 : 400 * (c + 1);
            samples[frame * channels + c] =
                (short)lrint(8000 * sin(frame * 2 * M_PI * hz / rate));
        }
    }

    for (unsigned i = 0; i < 200; ++i) {
        unsigned attempts = 0;
        for (unsigned n = 0; n < period;) {
            snd_pcm_sframes_t written =
                snd_pcm_writei(pcm, samples + n * channels, period - n);
            if (written == -EAGAIN && ++attempts < 500) {
                usleep(3000);
                continue;
            }
            if (written < 0) return (int)written;
            if (!written || (unsigned long)written > period - n) return -EIO;
            n += (unsigned)written;
        }
    }
    return snd_pcm_drain(pcm);
}

int main(int argc, char **argv) {
    int mono = argc == 2 && !strcmp(argv[1], "mono");
    unsigned rate = mono ? 44100 : 48000;
    unsigned channels = mono ? 1 : 2;
    snd_pcm_t *pcm;
    int error = snd_pcm_open(&pcm, "default", SND_PCM_STREAM_PLAYBACK, 0);
    if (error >= 0) {
        error = play(pcm, rate, channels);
        int closed = snd_pcm_close(pcm);
        if (!error) error = closed;
    }
    if (error < 0) {
        fprintf(stderr, "ALSA: %s\n", snd_strerror(error));
        return 1;
    }
    printf("ALSA drained %u frames at %u Hz (%u channels)\n", 2 * rate, rate, channels);
    return 0;
}
