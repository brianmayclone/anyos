// SPDX-License-Identifier: MIT
// The compositor publishes a sequence counter, not data. Advertise only
// HGLOBAL formats supplied within this process. A change outside WXE
// invalidates them once the reading thread closes the clipboard.
#ifdef _M_IX86
static u32 WxeClipboardSequenceNumber(void) { return wxe_call(0x174, 0, 0, 0, 0); }
void *__stdcall GlobalFree(void *);
size_t __stdcall GlobalSize(void *);
#define binding(h) find_window(h)
#else
DISPATCH_IMPORT u32 WxeClipboardSequenceNumber(void);
void *GlobalFree(void *);
size_t GlobalSize(void *);
#endif
static u32 clipboard_thread, clipboard_native, clipboard_changes;
static uintptr_t clipboard_window, clipboard_owner;
enum { CLIP_FORMATS = 32 };
typedef struct { u32 format; void *data; } ClipboardEntry;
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

static uintptr_t clipboard_read(u32 format, int probe) {
    clipboard_refresh(0);
    enter();
    if (!probe && clipboard_thread != me()) {
        leave();
        return fail(1418);
    }
    uintptr_t result = 0;
    for (unsigned i = 0; i < CLIP_FORMATS; ++i)
        if (clipboard_formats[i].format == format)
            result = (uintptr_t)clipboard_formats[i].data;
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
                   format == 15 || format == 16 || format == 17 ||
                   (format >= 0xc000 && format <= 0xffff)))
        return fail(50);
    if (!GlobalSize(data)) return fail(6);
    enter();
    if (clipboard_thread != me() || !clipboard_owner || clipboard_owner != clipboard_window) {
        leave();
        return fail(1418);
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
    *slot = (ClipboardEntry){format, data};
    ++clipboard_changes;
    leave();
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
    enter();
    if (h && !binding(h)) error = 1400;
    else if (clipboard_thread && (clipboard_thread != tid || clipboard_window != h))
        error = 5;
    else {
        clipboard_thread = tid;
        clipboard_window = h;
    }
    leave();
    return error ? fail(error) : 1;
}

int WIN(CloseClipboard, 0) CloseClipboard(void) {
    u32 tid = me();
    enter();
    int opened = clipboard_thread == tid;
    if (opened) {
        clipboard_thread = 0;
        clipboard_window = 0;
    }
    leave();
    return opened ? 1 : fail(1418);
}
#ifdef _M_IX86
#undef binding
#endif
