// SPDX-License-Identifier: MIT
// ALSA transfer endpoint for anyOS audio. ALSA's plug PCM performs the
// application-specific format conversion and resampling in the guest.
#define _GNU_SOURCE
#include <alsa/asoundlib.h>
#include <alsa/pcm_external.h>
#include <stdint.h>
#include <sys/eventfd.h>
#include <unistd.h>

#define ANYOS_PCM 0x41595043L

struct output {
    snd_pcm_ioplug_t io;
    uint64_t submitted, played;
};

static int start(snd_pcm_ioplug_t *io) {
    (void)io;
    return 0;
}

static int reset(snd_pcm_ioplug_t *io) {
    struct output *out = io->private_data;
    out->submitted = out->played = 0;
    return 0;
}

static snd_pcm_sframes_t position(snd_pcm_ioplug_t *io) {
    struct output *out = io->private_data;
    long queued = syscall(ANYOS_PCM, 2);
    if (queued < 0) return -errno;
    // A second output can add frames. Never move the cursor backwards.
    if (out->submitted - out->played > (uint64_t)queued)
        out->played = out->submitted - queued;
    return io->buffer_size ? out->played % io->buffer_size : 0;
}

static snd_pcm_sframes_t transfer(snd_pcm_ioplug_t *io,
    const snd_pcm_channel_area_t *areas, snd_pcm_uframes_t offset,
    snd_pcm_uframes_t frames) {
    struct output *out = io->private_data;
    if (areas[0].step != 32 || (areas[0].first % 8)) return -EINVAL;
    if (!frames) return 0;
    const unsigned char *p = areas[0].addr;
    p += areas[0].first / 8 + offset * 4;
    // ALSA's rate converter commits whole mmap periods. A blocking slave
    // must not expose temporary FIFO pressure as a short commit: doing so
    // makes the converter fail with EIO. Preserve the accepted prefix and
    // offer only its suffix on retry. Nonblocking clients never sleep here.
    snd_pcm_uframes_t done = 0;
    unsigned stalls = 0;
    while (done < frames) {
        snd_pcm_uframes_t count = frames - done;
        if (count > 4096) count = 4096;
        long n = syscall(ANYOS_PCM, 1, p + 4 * done, count);
        if (n < 0) return done ? (snd_pcm_sframes_t)done : -errno;
        if (!n) {
            if (io->nonblock) return done ? (snd_pcm_sframes_t)done : -EAGAIN;
            if (++stalls >= 1000)
                return done ? (snd_pcm_sframes_t)done : -ETIMEDOUT;
            usleep(2000);
            continue;
        }
        done += n;
        out->submitted += n;
        stalls = 0;
        if (io->nonblock) break;
    }
    return (snd_pcm_sframes_t)done;
}

static int finish(snd_pcm_ioplug_t *io) {
    // Limit waits on a disconnected device or another active stream.
    for (unsigned attempt = 0; attempt < 1000; ++attempt) {
        struct output *out = io->private_data;
        snd_pcm_sframes_t pos = position(io);
        if (pos < 0) return (int)pos;
        if (out->played == out->submitted) return 0;
        if (io->nonblock) return -EAGAIN;
        usleep(2000);
    }
    return -ETIMEDOUT;
}

static int revents(snd_pcm_ioplug_t *io, struct pollfd *fds, unsigned n,
                   unsigned short *events) {
    if (n != 1) return -EINVAL;
    *events = fds[0].revents;
    // eventfd provides an ALSA-compatible descriptor. Sample the DMA cursor
    // after yielding so a blocking writer does not spin on POLLOUT.
    if ((*events & POLLOUT) && !io->nonblock) usleep(2000);
    return 0;
}

static int release(snd_pcm_ioplug_t *io) {
    close(io->poll_fd);
    free(io->private_data);
    return 0;
}

static const snd_pcm_ioplug_callback_t callbacks = {
    .start = start, .stop = reset, .prepare = reset, .pointer = position,
    .transfer = transfer, .drain = finish, .poll_revents = revents, .close = release,
};

SND_PCM_PLUGIN_DEFINE_FUNC(anyos) {
    (void)root;
    (void)conf;
    if (stream != SND_PCM_STREAM_PLAYBACK) return -ENODEV;
    if (syscall(ANYOS_PCM, 0) != 48000) return -ENODEV;
    struct output *out = calloc(1, sizeof(*out));
    if (!out) return -ENOMEM;
    snd_pcm_ioplug_t *io = &out->io;
    io->version = SND_PCM_IOPLUG_VERSION;
    io->name = "anyOS Audio";
    io->callback = &callbacks;
    io->private_data = out;
    io->poll_fd = eventfd(0, EFD_NONBLOCK | EFD_CLOEXEC);
    if (io->poll_fd < 0) { int err = -errno; free(out); return err; }
    io->poll_events = POLLOUT;
    int err = snd_pcm_ioplug_create(io, name, stream, mode);
    if (err < 0) { release(io); return err; }
    const unsigned access[] = {SND_PCM_ACCESS_RW_INTERLEAVED, SND_PCM_ACCESS_MMAP_INTERLEAVED};
    const unsigned format = SND_PCM_FORMAT_S16_LE;
    if ((err = snd_pcm_ioplug_set_param_list(io, SND_PCM_IOPLUG_HW_ACCESS, 2, access)) < 0 ||
        (err = snd_pcm_ioplug_set_param_list(io, SND_PCM_IOPLUG_HW_FORMAT, 1, &format)) < 0 ||
        (err = snd_pcm_ioplug_set_param_minmax(io, SND_PCM_IOPLUG_HW_RATE, 48000, 48000)) < 0 ||
        (err = snd_pcm_ioplug_set_param_minmax(io, SND_PCM_IOPLUG_HW_CHANNELS, 2, 2)) < 0 ||
        (err = snd_pcm_ioplug_set_param_minmax(io, SND_PCM_IOPLUG_HW_PERIOD_BYTES, 256, 16384)) < 0 ||
        (err = snd_pcm_ioplug_set_param_minmax(io, SND_PCM_IOPLUG_HW_BUFFER_BYTES, 1024, 65536)) < 0 ||
        (err = snd_pcm_ioplug_set_param_minmax(io, SND_PCM_IOPLUG_HW_PERIODS, 2, 32)) < 0) {
        snd_pcm_ioplug_delete(io);
        return err;
    }
    *pcmp = io->pcm;
    return 0;
}
SND_PCM_PLUGIN_SYMBOL(anyos);
