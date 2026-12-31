// SPDX-License-Identifier: MIT
// Reuse the PE32 FILE allocation and its trailing critical section.
CRT int getchar(void) { return fgetc(__acrt_iob_func(0)); }
CRT int _chsize(int fd, int32_t size) { return _chsize_s(fd, size) ? -1 : 0; }

static Stream *reopen_stream(const char *path, const char *mode, Stream *s, int sharing) {
    if (!s || !path || !mode) return open_failed(22);
    _lock_file(s);
    int slot = standard_index(s);
    if (s->fd != UINTPTR_MAX) close_stream(s);
    Stream *next = _fsopen(path, mode, sharing);
    if (next && slot >= 0 && !SetStdHandle(-10 - slot, next->fd)) {
        fclose(next);
        next = open_failed(9);
    }
    if (next) {
        s->fd = next->fd;
        s->readable = next->readable;
        s->writable = next->writable;
        s->text = next->text;
        s->append = next->append;
        s->eof = s->pushed = s->pending = s->error = 0;
        if (slot >= 0) {
            set_mode_of(slot, (s->text ? FD_TEXT : 0) | (s->append ? FD_APPEND : 0));
            Stream *main_stream = standard + slot;
            main_stream->reopened = 1;
            main_stream->readable = s->readable;
            main_stream->writable = s->writable;
            main_stream->text = s->text;
            main_stream->append = s->append;
            main_stream->eof = main_stream->pending = main_stream->error = 0;
            replace_slot(slot);
        }
        free(next);
        next = s;
    }
    _unlock_file(s);
    return next;
}

CRT Stream *freopen(const char *path, const char *mode, Stream *s) {
    return reopen_stream(path, mode, s, 0x40);
}

CRT int freopen_s(Stream **out, const char *path, const char *mode, Stream *s) {
    if (!out) return crt_errno = 22;
    *out = reopen_stream(path, mode, s, 0x80);
    return *out ? 0 : crt_errno;
}
