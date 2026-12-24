// SPDX-License-Identifier: MIT
// PE32 EDITSTREAM callbacks execute on the calling guest's stack. Transfer
// the entire validated buffer in one operation so errors preserve old text.
#include "rtf_text.h"

typedef u32 (__stdcall *ReadEditStream)(u32, u8 *, u32, u32 *);
typedef struct { u32 cookie, error; ReadEditStream read; } EditStream32;

static int edit_stream_in(u32 hwnd, u32 format, EditStream32 *stream) {
    if (!stream) return 0;
    stream->error = 87;
    if (!stream->read || (format != 1 && format != 17 && format != 2)) return 0;
    // Pictures make an RTF document far larger than its text.
    const u32 shown = 512 << 10, limit = format == 2 ? 32 << 20 : shown;
    u32 room = 65536;
    u8 *bytes = malloc(room);
    if (!bytes) { stream->error = 8; return 0; }
    u16 *text = NULL;
    int result = 0;
    u32 received = 0;
    do {
        enum { BLOCK = 4096 };
        if (room - received < BLOCK) {
            u8 *more = malloc(2 * room);
            if (!more) { stream->error = 8; goto done; }
            for (u32 i = 0; i < received; ++i) more[i] = bytes[i];
            free(bytes);
            bytes = more;
            room *= 2;
        }
        u32 n = 0, ask = BLOCK;
        u32 err = stream->read(stream->cookie, bytes + received, ask, &n);
        if (err) { stream->error = err; goto done; }
        stream->error = 13;
        if (n > ask || n > limit - received) goto done;
        if (!n) break;
        received += n;
    } while (1);
    const void *input = bytes;
    if (format == 2) { // SF_RTF
        text = malloc(shown);
        if (!text) { stream->error = 8; goto done; }
        int units = rtf_text(bytes, received, text, shown / 2);
        if (units < 0) goto done;
        input = text;
        received = 2 * units;
        format = 17; // SF_TEXT | SF_UNICODE
    }
    u32 accepted = wxe_call(0x133, hwnd, format, U(input), received);
    if (accepted != UINT32_MAX) {
        result = accepted;
        stream->error = 0;
    }
done:
    if (text) free(text);
    free(bytes);
    return result;
}
