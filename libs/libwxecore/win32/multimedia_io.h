// SPDX-License-Identifier: MIT
// RIFF files read through the mmio functions of winmm, and the answers of
// Video for Windows, which has neither codecs nor files here.
typedef struct {
    u32 flags, id;
    void *proc;
    u32 result, task;
    int size;
    char *memory, *next, *end_read, *end_write;
    int buffer_offset, disk_offset;
    u32 info[3], reserved1, reserved2, handle;
} MediaInfo;
_Static_assert(sizeof(MediaInfo) == 72, "MMIOINFO");
typedef struct {
    u32 id, size, type, offset, flags;
} Chunk;
typedef struct {
    u32 file;           // UINT32_MAX for a file in memory
    const u8 *memory;
    u32 size, at;
} Media;
enum { MEDIA_NOT_FOUND = 257, MEDIA_NO_MEMORY, MEDIA_NO_OPEN, MEDIA_NO_CHUNK = 265 };

static Media *media_open(u32 file, MediaInfo *info, u32 flags) {
    int memory = info && info->id == 0x204d454du && info->memory && info->size >= 0; // "MEM "
    Media *m = (flags & 3) || (!memory && file == UINT32_MAX) ? NULL : malloc(sizeof *m);
    if (info) info->result = m ? 0 : flags & 3 ? MEDIA_NO_OPEN : MEDIA_NOT_FOUND;
    if (!m) {
        if (file != UINT32_MAX) CloseHandle(file);
        return NULL;
    }
    *m = (Media){file, memory ? (const u8 *)info->memory : NULL, memory ? (u32)info->size : 0, 0};
    if (!memory) {
        m->size = SetFilePointer(file, 0, NULL, 2);
        SetFilePointer(file, 0, NULL, 0);
    }
    return m;
}
// Only reading is offered. Writing reports MMIOERR_CANNOTOPEN.
Media *WIN(mmioOpenW, 12) mmioOpenW(const u16 *name, MediaInfo *info, u32 flags) {
    u32 file = name && !(flags & 3) ? CreateFileW(name, 0x80000000u, 1, NULL, 3, 0x80, 0) : UINT32_MAX;
    return media_open(file, info, flags);
}
Media *WIN(mmioOpenA, 12) mmioOpenA(const char *name, MediaInfo *info, u32 flags) {
    u32 file = name && !(flags & 3) ? CreateFileA(name, 0x80000000u, 1, NULL, 3, 0x80, 0) : UINT32_MAX;
    return media_open(file, info, flags);
}
u32 WIN(mmioClose, 8) mmioClose(Media *m, u32 flags) {
    (void)flags;
    if (!m) return 5; // MMSYSERR_INVALHANDLE
    if (m->file != UINT32_MAX) CloseHandle(m->file);
    free(m);
    return 0;
}
int WIN(mmioRead, 12) mmioRead(Media *m, void *out, int bytes) {
    if (!m || !out || bytes < 0) return -1;
    u32 n = m->size - m->at;
    if (n > (u32)bytes) n = (u32)bytes;
    if (m->memory) __builtin_memcpy(out, m->memory + m->at, n);
    else if (!ReadFile(m->file, out, n, &n, NULL)) return -1;
    m->at += n;
    return (int)n;
}
int WIN(mmioSeek, 12) mmioSeek(Media *m, int offset, int origin) {
    if (!m || (u32)origin > 2) return -1;
    double at = (double)offset + (origin == 1 ? m->at : origin == 2 ? m->size : 0);
    if (at < 0 || at > m->size) return -1;
    m->at = (u32)at;
    if (!m->memory) SetFilePointer(m->file, (int)m->at, NULL, 0);
    return (int)m->at;
}
u32 WIN(mmioDescend, 16) mmioDescend(Media *m, Chunk *c, const Chunk *parent, u32 flags) {
    enum { RIFF = 0x46464952, LIST = 0x5453494c, FIND_CHUNK = 0x10, FIND_RIFF = 0x20, FIND_LIST = 0x40 };
    if (!m) return 5;
    if (!c) return 11; // MMSYSERR_INVALPARAM
    u32 id = flags & FIND_RIFF ? RIFF : flags & FIND_LIST ? LIST : c->id, type = c->type;
    u32 end = parent && parent->size <= m->size - 8 && parent->offset <= m->size - parent->size
                  ? parent->offset + parent->size : m->size;
    for (;;) {
        u32 head[3];
        if (m->at > end || end - m->at < 8 || mmioRead(m, head, 8) != 8) return MEDIA_NO_CHUNK;
        int list = head[0] == RIFF || head[0] == LIST;
        *c = (Chunk){head[0], head[1], 0, m->at, 0};
        if (list && mmioRead(m, &c->type, 4) != 4) return MEDIA_NO_CHUNK;
        if (!(flags & (FIND_CHUNK | FIND_RIFF | FIND_LIST))) return 0;
        if (c->id == id && (!(flags & (FIND_RIFF | FIND_LIST)) || !type || c->type == type)) return 0;
        u32 next = head[1] + (head[1] & 1);
        if (next < head[1] || next > m->size - c->offset) return MEDIA_NO_CHUNK;
        mmioSeek(m, (int)(c->offset + next), 0);
    }
}
u32 WIN(mmioAscend, 12) mmioAscend(Media *m, Chunk *c, u32 flags) {
    (void)flags;
    if (!m) return 5;
    if (!c) return 11;
    u32 next = c->size + (c->size & 1);
    // The last chunk may lack its padding byte.
    if (c->offset > m->size || next < c->size || next > m->size - c->offset) mmioSeek(m, 0, 2);
    else mmioSeek(m, (int)(c->offset + next), 0);
    return 0;
}

// Without readers, writers and codecs every request for one reports
// AVIERR_UNSUPPORTED. Release and exit stay harmless.
enum { AVI_UNSUPPORTED = 0x80044065 };
u32 WIN(AVIFileRelease, 4) AVIFileRelease(void *file) { return (void)file, 0; }
u32 WIN(AVIStreamRelease, 4) AVIStreamRelease(void *stream) { return (void)stream, 0; }
void WIN(AVIFileInit, 0) AVIFileInit(void) {}
void WIN(AVIFileExit, 0) AVIFileExit(void) {}
u32 WIN(AVIFileOpenW, 16) AVIFileOpenW(void **file, const u16 *name, u32 mode, const void *handler) {
    (void)name, (void)mode, (void)handler;
    if (file) *file = NULL;
    return AVI_UNSUPPORTED;
}
u32 WIN(AVIFileInfoW, 12) AVIFileInfoW(void *file, void *info, int size) {
    return (void)file, (void)info, (void)size, AVI_UNSUPPORTED;
}
u32 WIN(AVIFileGetStream, 16) AVIFileGetStream(void *file, void **stream, u32 type, int index) {
    (void)file, (void)type, (void)index;
    if (stream) *stream = NULL;
    return AVI_UNSUPPORTED;
}
u32 WIN(AVIFileCreateStreamW, 12) AVIFileCreateStreamW(void *file, void **stream, const void *info) {
    (void)file, (void)info;
    if (stream) *stream = NULL;
    return AVI_UNSUPPORTED;
}
u32 WIN(AVIMakeCompressedStream, 16)
AVIMakeCompressedStream(void **out, void *stream, const void *options, const void *handler) {
    (void)stream, (void)options, (void)handler;
    if (out) *out = NULL;
    return AVI_UNSUPPORTED;
}
// The dialog offers nothing to choose from: the same answer as Cancel.
int WIN(AVISaveOptions, 20) AVISaveOptions(u32 owner, u32 flags, int count, void **streams, void **options) {
    return (void)owner, (void)flags, (void)count, (void)streams, (void)options, 0;
}
u32 WIN(AVIStreamInfoW, 12) AVIStreamInfoW(void *stream, void *info, int size) {
    return (void)stream, (void)info, (void)size, AVI_UNSUPPORTED;
}
u32 WIN(AVIStreamSetFormat, 16) AVIStreamSetFormat(void *stream, int at, const void *format, int size) {
    return (void)stream, (void)at, (void)format, (void)size, AVI_UNSUPPORTED;
}
int WIN(AVIStreamStart, 4) AVIStreamStart(void *stream) { return (void)stream, -1; }
int WIN(AVIStreamLength, 4) AVIStreamLength(void *stream) { return (void)stream, -1; }
int WIN(AVIStreamSampleToTime, 8) AVIStreamSampleToTime(void *stream, int at) { return (void)stream, (void)at, -1; }
u32 WIN(AVIStreamBeginStreaming, 16) AVIStreamBeginStreaming(void *stream, int first, int last, int rate) {
    return (void)stream, (void)first, (void)last, (void)rate, AVI_UNSUPPORTED;
}
u32 WIN(AVIStreamEndStreaming, 4) AVIStreamEndStreaming(void *stream) { return (void)stream, 0; }
void *WIN(AVIStreamGetFrameOpen, 8) AVIStreamGetFrameOpen(void *stream, const void *wanted) {
    return (void)stream, (void)wanted, NULL;
}
void *WIN(AVIStreamGetFrame, 8) AVIStreamGetFrame(void *frames, int at) { return (void)frames, (void)at, NULL; }
u32 WIN(AVIStreamGetFrameClose, 4) AVIStreamGetFrameClose(void *frames) { return (void)frames, 0; }
u32 WIN(AVIStreamWrite, 32) AVIStreamWrite(void *stream, int start, int samples, void *data, int bytes, u32 flags,
                                           int *written, int *size) {
    (void)stream, (void)start, (void)samples, (void)data, (void)bytes, (void)flags;
    if (written) *written = 0;
    if (size) *size = 0;
    return AVI_UNSUPPORTED;
}
