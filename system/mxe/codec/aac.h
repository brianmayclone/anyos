// AAC sound by FFmpeg. libmxe_codec.dylib has the code; AudioToolbox loads it
// when a program converts to or from AAC. Samples are floats, one block of
// memory for each channel, in the order left, right, centre, bass, back.
#pragma once
#include <stdint.h>

enum { MXE_AAC_FRAMES = 1024, MXE_AAC_CHANNELS = 6 };
typedef struct MXEAac MXEAac;

/// NULL if the rate or the number of channels is not possible.
MXEAac *mxe_aac_encoder(int rate, int channels, int bits_per_second);
/// Samples of silence that a decoder gives before the first of the sound.
int mxe_aac_delay(const MXEAac *);
/// The AudioSpecificConfig; returns its length.
int mxe_aac_config(const MXEAac *, uint8_t *out, int room);
/// Takes MXE_AAC_FRAMES samples of each channel, or fewer at the end, or NULL
/// after it. Returns the bytes of a packet, 0 without one, below 0 for an error.
int mxe_aac_encode(MXEAac *, float *const *samples, int count, uint8_t *out, int room);

/// `config` is an AudioSpecificConfig.
MXEAac *mxe_aac_decoder(const uint8_t *config, int length);
/// Decodes one packet; returns the number of samples of each channel, below 0
/// for damaged data.
int mxe_aac_decode(MXEAac *, const uint8_t *packet, int length);
/// The samples of the last packet. A channel that it does not have is NULL.
const float *mxe_aac_samples(const MXEAac *, int channel);
int mxe_aac_rate(const MXEAac *);

void mxe_aac_reset(MXEAac *);
void mxe_aac_close(MXEAac *);
