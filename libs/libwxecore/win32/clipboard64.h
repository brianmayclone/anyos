// SPDX-License-Identifier: MIT
// Text and file lists are shared with anyOS. Other formats stay local.
// A change outside of the process, visible in the sequence counter of the
// compositor, replaces them once the reading thread closes the clipboard.
#ifdef _M_IX86
static u32 WxeClipboardSequenceNumber(void) { return wxe_call(0x174, 0, 0, 0, 0); }
void *__stdcall GlobalFree(void *);
size_t __stdcall GlobalSize(void *);
int __stdcall IsWindow(u32);
#else
DISPATCH_IMPORT u32 WxeClipboardSequenceNumber(void);
void *GlobalFree(void *);
size_t GlobalSize(void *);
int IsWindow(uintptr_t);
#endif
#include "clipboard_text.h"
#include "clipboard_files.h"
static u32 clipboard_thread, clipboard_native, clipboard_changes;
// Pending desktop read and preferred format to publish on CloseClipboard.
static int clipboard_unread, clipboard_unsent;
static uintptr_t clipboard_window, clipboard_owner;
enum { CLIP_FORMATS = 32 };
typedef struct { u32 format; void *data; int converted; } ClipboardEntry;
static ClipboardEntry clipboard_formats[CLIP_FORMATS];

static int clipboard_refresh(int empty) {
    u32 native = WxeClipboardSequenceNumber();
    void *release[CLIP_FORMATS];
    enter();
    if (empty && clipboard_thread != me()) {
        leave();
        return fail(1418);
    }
    if (!empty && (clipboard_thread || native == clipboard_native)) {
        leave();
        return 1;
    }
    for (unsigned i = 0; i < CLIP_FORMATS; ++i) {
        release[i] = clipboard_formats[i].data;
        clipboard_formats[i] = (ClipboardEntry){0};
    }
    clipboard_owner = empty ? clipboard_window : 0;
    clipboard_native = native;
    clipboard_unread = !empty && native;
    clipboard_unsent = 0;
    if (empty) ++clipboard_changes;
    leave();
    for (unsigned i = 0; i < CLIP_FORMATS; ++i)
        if (release[i]) GlobalFree(release[i]);
    return 1;
}

int WIN(EmptyClipboard, 0) EmptyClipboard(void) {
    return clipboard_refresh(1);
}

u32 WIN(GetClipboardSequenceNumber, 0) GetClipboardSequenceNumber(void) {
    clipboard_refresh(0);
    enter();
    u32 sequence = clipboard_native + clipboard_changes;
    leave();
    return sequence;
}

uintptr_t WIN(GetClipboardOwner, 0) GetClipboardOwner(void) {
    clipboard_refresh(0);
    enter();
    uintptr_t h = clipboard_owner;
    leave();
    return h;
}

// Keeps an entry unless the clipboard changed meanwhile. Takes the data.
static void clipboard_keep(u32 format, void *data, u32 native, u32 changes, int converted) {
    ClipboardEntry *slot = NULL;
    if (!data) return;
    enter();
    int current = native == clipboard_native && changes == clipboard_changes;
    for (unsigned i = 0; current && i < CLIP_FORMATS; ++i) {
        ClipboardEntry *e = &clipboard_formats[i];
        if (e->data && e->format == format) current = 0;
        else if (!slot && !e->data) slot = e;
    }
    if (current && slot) {
        *slot = (ClipboardEntry){format, data, converted};
        data = NULL;
    }
    if (current && !converted) clipboard_unread = 0;
    leave();
    if (data) GlobalFree(data);
}

// Fetch the single desktop item on first use.
static int clipboard_fetch(void) {
    clipboard_refresh(0);
    enter();
    u32 native = clipboard_native, changes = clipboard_changes;
    int unread = clipboard_unread;
    leave();
    if (!unread) return 1;
    int busy = 0;
    void *text = desktop_text(&busy);
    if (busy) return fail(5);
    if (text) {
        clipboard_keep(CF_UNICODE, text, native, changes, 0);
        return 1;
    }
    void *files = desktop_files(&busy);
    if (busy) return fail(5);
    if (files) {
        clipboard_keep(CF_HDROP, files, native, changes, 0);
        return 1;
    }
    enter();
    if (native == clipboard_native) clipboard_unread = 0;
    leave();
    return 1;
}

// Windows offers a text in all three formats. ANSI and OEM text goes through
// Unicode. NESTED marks these two steps, which never start again: without
// memory there is no Unicode text for the second one.
static void clipboard_step(u32 format, int nested) {
    static const u32 order[] = {CF_UNICODE, CF_ANSI, CF_OEM};
    void *source = NULL;
    u32 from = 0;
    enter();
    u32 native = clipboard_native, changes = clipboard_changes;
    for (unsigned k = 0; k < 3 && !source; ++k)
        for (unsigned i = 0; i < CLIP_FORMATS; ++i) {
            const ClipboardEntry *e = &clipboard_formats[i];
            if (!e->data || e->format != order[k]) continue;
            source = e->data;
            from = e->format;
        }
    leave();
    if (!source || from == format) return;
    if (from != CF_UNICODE && format != CF_UNICODE) {
        if (nested) return;
        clipboard_step(CF_UNICODE, 1);
        clipboard_step(format, 1);
        return;
    }
    clipboard_keep(format, convert_text(source, from, format), native, changes, 1);
}
static void clipboard_convert(u32 format) { clipboard_step(format, 0); }

static uintptr_t clipboard_read(u32 format, int probe) {
    if (!clipboard_fetch()) return 0;
    enter();
    int open = clipboard_thread == me();
    leave();
    if (!probe && !open) return fail(1418);
    // Only the thread that has the clipboard open can rely on its data.
    if (open && text_format(format)) clipboard_convert(format);
    uintptr_t result = 0;
    enter();
    for (unsigned i = 0; i < CLIP_FORMATS; ++i) {
        const ClipboardEntry *e = &clipboard_formats[i];
        if (e->data && (e->format == format || (probe && text_format(format) && text_format(e->format))))
            result = (uintptr_t)e->data;
    }
    leave();
    return result;
}

int WIN(IsClipboardFormatAvailable, 4) IsClipboardFormatAvailable(u32 format) {
    return clipboard_read(format, 1) != 0;
}

// The first format of the list that the clipboard has, 0 for an empty
// clipboard and -1 for one with other formats only.
int WIN(GetPriorityClipboardFormat, 8) GetPriorityClipboardFormat(const u32 *formats, int count) {
    if (!formats) return (int)fail(87);
    for (int i = 0; i < count; ++i)
        if (IsClipboardFormatAvailable(formats[i])) return (int)formats[i];
    int used = 0;
    enter();
    for (unsigned i = 0; i < CLIP_FORMATS; ++i) used |= !!clipboard_formats[i].data;
    leave();
    return -used;
}

uintptr_t WIN(GetClipboardData, 4) GetClipboardData(u32 format) {
    return clipboard_read(format, 0);
}

uintptr_t WIN(SetClipboardData, 8) SetClipboardData(u32 format, void *data) {
    // No delayed rendering or GDI handles. GlobalSize validates the
    // supplied handle without dereferencing application memory.
    if (!data || !(format == 1 || format == 7 || format == 8 || format == 13 ||
                   format == CF_HDROP || format == 16 || format == 17 ||
                   (format >= 0xc000 && format <= 0xffff)))
        return fail(50);
    if (!GlobalSize(data)) return fail(6);
    enter();
    if (clipboard_thread != me() || !clipboard_owner || clipboard_owner != clipboard_window) {
        leave();
        return fail(1418);
    }
    // New text makes the copies in the other formats obsolete.
    void *stale[3];
    unsigned stales = 0;
    for (unsigned i = 0; text_format(format) && i < CLIP_FORMATS; ++i) {
        ClipboardEntry *e = &clipboard_formats[i];
        if (!e->data || !e->converted || e->data == data || stales == 3) continue;
        stale[stales++] = e->data;
        *e = (ClipboardEntry){0};
    }
    ClipboardEntry *slot = NULL;
    for (unsigned i = 0; i < CLIP_FORMATS; ++i) {
        ClipboardEntry *e = &clipboard_formats[i];
        if (e->data == data && e->format != format) {
            leave();
            return fail(87);
        }
        if (e->format == format || (!slot && !e->data)) slot = e;
    }
    if (!slot) {
        leave();
        return fail(8);
    }
    void *old = slot->data;
    *slot = (ClipboardEntry){format, data, 0};
    ++clipboard_changes;
    // A file list takes precedence over a text rendering of the same selection.
    if (format == CF_HDROP) clipboard_unsent = CF_HDROP;
    else if (text_format(format) && !clipboard_unsent) clipboard_unsent = CF_UNICODE;
    leave();
    while (stales) GlobalFree(stale[--stales]);
    if (old && old != data) GlobalFree(old);
    return (uintptr_t)data;
}

uintptr_t WIN(GetOpenClipboardWindow, 0) GetOpenClipboardWindow(void) {
    enter();
    uintptr_t h = clipboard_window;
    leave();
    return h;
}

int WIN(OpenClipboard, 4) OpenClipboard(uintptr_t h) {
    if (!ensure_queue()) return 0;
    clipboard_refresh(0);
    u32 tid = me(), error = 0;
    int known = !h || IsWindow(h); // includes windows of system classes
    enter();
    if (!known) error = 1400;
    else if (clipboard_thread && (clipboard_thread != tid || clipboard_window != h))
        error = 5;
    else {
        clipboard_thread = tid;
        clipboard_window = h;
    }
    leave();
    return error ? fail(error) : 1;
}

// Keep the clipboard open during the transfer so the handles stay valid.
static int clipboard_publish(void) {
    enter();
    u32 format = clipboard_thread == me() ? clipboard_unsent : 0;
    if (format) clipboard_unsent = 0;
    leave();
    if (!format) return 1;
    if (format == CF_UNICODE) clipboard_convert(CF_UNICODE);
    void *data = NULL;
    enter();
    for (unsigned i = 0; i < CLIP_FORMATS; ++i)
        if (clipboard_formats[i].format == format) data = clipboard_formats[i].data;
    leave();
    if (!data) return 1;
    int busy = 0;
    u32 sequence = format == CF_HDROP ? publish_files(data, &busy) : publish_text(data, &busy);
    if (busy) {
        enter();
        clipboard_unsent = format;
        leave();
        return fail(5);
    }
    if (!sequence) return 1;
    enter();
    // The program sees one number from its last change on.
    clipboard_changes -= sequence - clipboard_native;
    clipboard_native = sequence;
    leave();
    return 1;
}

int WIN(CloseClipboard, 0) CloseClipboard(void) {
    u32 tid = me();
    if (!clipboard_publish()) return 0;
    enter();
    int opened = clipboard_thread == tid;
    if (opened) {
        clipboard_thread = 0;
        clipboard_window = 0;
    }
    leave();
    return opened ? 1 : fail(1418);
}

u32 WIN(EnumClipboardFormats, 4) EnumClipboardFormats(u32 previous) {
    u32 result = 0;
    if (!previous && !clipboard_fetch()) return 0;
    enter();
    int open = clipboard_thread == me(), found = !previous;
    for (unsigned i = 0; open && i < CLIP_FORMATS; ++i) {
        if (!clipboard_formats[i].data) continue;
        if (found) { result = clipboard_formats[i].format; break; }
        found = clipboard_formats[i].format == previous;
    }
    leave();
    SetLastError(open ? 0 : 1418);
    return result;
}
