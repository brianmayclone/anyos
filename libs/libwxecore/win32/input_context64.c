// SPDX-License-Identifier: MIT
// Input contexts of PE32+ programs (imm32.dll). No input method is installed,
// so a context keeps what the program sets and never composes any text. A
// window without a context of its own has none. PE32: ime32.h, messages.c.
#include "dispatcher.h"
#include <stddef.h>
#define EXPORT __declspec(dllexport)
DISPATCH_IMPORT int IsWindow(uintptr_t);
DISPATCH_IMPORT void AcquireSRWLockExclusive(void *);
DISPATCH_IMPORT void ReleaseSRWLockExclusive(void *);
DISPATCH_IMPORT int MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
DISPATCH_IMPORT int WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);

typedef struct { int x, y; } Place;
typedef struct { u32 style; int place[2], area[4]; } CompositionForm;
typedef struct { u32 index, style; int place[2], area[4]; } CandidateForm;
typedef struct { uint8_t metrics[28]; u16 face[32]; } FontW;
typedef struct { uint8_t metrics[28]; char face[32]; } FontA;
_Static_assert(sizeof(CompositionForm) == 28 && sizeof(CandidateForm) == 32, "forms");
_Static_assert(sizeof(FontW) == 92 && sizeof(FontA) == 60, "LOGFONT");

typedef struct {
    u32 serial; // zero: free
    int open;
    u32 conversion, sentence, candidates; // bits of the candidate forms in use
    int has_composition, has_font;
    CompositionForm composition;
    CandidateForm candidate[4];
    FontW font;
} Context;
enum { CONTEXTS = 256, LINKS = 512, TAG = 0x49000000 };
static Context contexts[CONTEXTS];
static struct { uintptr_t window, context; } links[LINKS];
static void *lock;
static u32 last_serial;

static int fail(u32 error) {
    SetLastError(error);
    return 0;
}
static void enter(void) { AcquireSRWLockExclusive(&lock); }
static void leave(void) { ReleaseSRWLockExclusive(&lock); }

// The low byte is the slot. The serial tells a new context from an old one.
static uintptr_t handle_of(const Context *c) {
    return TAG | (c->serial & 0xffff) << 8 | (u32)(c - contexts);
}
static Context *find(uintptr_t handle) {
    Context *c = &contexts[handle & 0xff];
    return c->serial && handle_of(c) == handle ? c : NULL;
}
/// Enter the lock with a valid context, or fail without the lock.
static Context *use(uintptr_t handle) {
    enter();
    Context *c = find(handle);
    if (!c) {
        leave();
        SetLastError(6);
    }
    return c;
}
static uintptr_t *link_of(uintptr_t window) {
    for (int i = 0; i < LINKS; ++i)
        if (links[i].window == window) return &links[i].context;
    return NULL;
}
/// A free entry; those of destroyed windows are free as well.
static uintptr_t *new_link(uintptr_t window) {
    for (int i = 0; i < LINKS; ++i)
        if (!links[i].window || !IsWindow(links[i].window)) {
            links[i].window = window;
            return &links[i].context;
        }
    return NULL;
}

EXPORT uintptr_t ImmCreateContext(void) {
    enter();
    for (int i = 0; i < CONTEXTS; ++i)
        if (!contexts[i].serial) {
            Context *c = &contexts[i];
            __builtin_memset(c, 0, sizeof *c);
            last_serial = last_serial % 0xffff + 1;
            c->serial = last_serial;
            uintptr_t handle = handle_of(c);
            leave();
            return handle;
        }
    leave();
    return (uintptr_t)fail(8);
}

EXPORT int ImmDestroyContext(uintptr_t handle) {
    Context *c = use(handle);
    if (!c) return 0;
    c->serial = 0;
    for (int i = 0; i < LINKS; ++i)
        if (links[i].context == handle) links[i].window = links[i].context = 0;
    leave();
    return 1;
}

EXPORT uintptr_t ImmGetContext(uintptr_t window) {
    if (!IsWindow(window)) return (uintptr_t)fail(1400);
    enter();
    uintptr_t *link = link_of(window), handle = link ? *link : 0;
    leave();
    return handle;
}

static int associate(uintptr_t window, uintptr_t handle, uintptr_t *previous) {
    if (!IsWindow(window)) return fail(1400);
    enter();
    uintptr_t *link = link_of(window);
    *previous = link ? *link : 0;
    u32 error = handle && !find(handle) ? 6 : 0;
    if (!error && handle && !link && !(link = new_link(window))) error = 8;
    if (!error && link) *link = handle;
    leave();
    return error ? fail(error) : 1;
}
EXPORT uintptr_t ImmAssociateContext(uintptr_t window, uintptr_t handle) {
    uintptr_t previous = 0;
    return associate(window, handle, &previous) ? previous : 0;
}
// IACE_CHILDREN has nothing to do beyond the window: children have no context
// of their own either. IACE_DEFAULT returns to none.
EXPORT int ImmAssociateContextEx(uintptr_t window, uintptr_t handle, u32 flags) {
    uintptr_t previous;
    if (flags & ~0x31u) return fail(87);
    if (flags & 0x20) { // IACE_IGNORENOCONTEXT
        uintptr_t now = ImmGetContext(window);
        if (!now) return IsWindow(window) ? 1 : 0;
    }
    return associate(window, flags & 0x10 ? 0 : handle, &previous);
}
EXPORT int ImmReleaseContext(uintptr_t window, uintptr_t handle) {
    if (!IsWindow(window)) return fail(1400);
    if (!use(handle)) return 0;
    leave();
    return 1;
}

EXPORT int ImmGetOpenStatus(uintptr_t handle) {
    Context *c = use(handle);
    if (!c) return 0;
    int open = c->open;
    leave();
    return open;
}
EXPORT int ImmSetOpenStatus(uintptr_t handle, int open) {
    Context *c = use(handle);
    if (!c) return 0;
    c->open = !!open;
    leave();
    return 1;
}
EXPORT int ImmGetConversionStatus(uintptr_t handle, u32 *conversion, u32 *sentence) {
    Context *c = use(handle);
    if (!c) return 0;
    u32 values[2] = {c->conversion, c->sentence};
    leave();
    if (conversion) *conversion = values[0];
    if (sentence) *sentence = values[1];
    return 1;
}
EXPORT int ImmSetConversionStatus(uintptr_t handle, u32 conversion, u32 sentence) {
    Context *c = use(handle);
    if (!c) return 0;
    c->conversion = conversion, c->sentence = sentence;
    leave();
    return 1;
}

EXPORT int ImmGetCompositionWindow(uintptr_t handle, CompositionForm *out) {
    if (!out) return fail(87);
    Context *c = use(handle);
    if (!c) return 0;
    int known = c->has_composition;
    CompositionForm form = c->composition;
    leave();
    if (known) *out = form;
    return known;
}
EXPORT int ImmSetCompositionWindow(uintptr_t handle, const CompositionForm *in) {
    if (!in) return fail(87);
    CompositionForm form = *in;
    Context *c = use(handle);
    if (!c) return 0;
    c->composition = form, c->has_composition = 1;
    leave();
    return 1;
}
EXPORT int ImmGetCandidateWindow(uintptr_t handle, u32 index, CandidateForm *out) {
    if (!out || index > 3) return fail(87);
    Context *c = use(handle);
    if (!c) return 0;
    int known = c->candidates >> index & 1;
    CandidateForm form = c->candidate[index];
    leave();
    if (known) *out = form;
    return known;
}
EXPORT int ImmSetCandidateWindow(uintptr_t handle, const CandidateForm *in) {
    if (!in || in->index > 3) return fail(87);
    CandidateForm form = *in;
    if (form.index > 3) return fail(87);
    Context *c = use(handle);
    if (!c) return 0;
    c->candidate[form.index] = form, c->candidates |= 1u << form.index;
    leave();
    return 1;
}
// There is no status window to move.
EXPORT int ImmSetStatusWindowPos(uintptr_t handle, const Place *place) {
    if (!place) return fail(87);
    if (!use(handle)) return 0;
    leave();
    return 1;
}

EXPORT int ImmGetCompositionFontW(uintptr_t handle, FontW *out) {
    if (!out) return fail(87);
    Context *c = use(handle);
    if (!c) return 0;
    int known = c->has_font;
    FontW font = c->font;
    leave();
    if (known) *out = font;
    return known;
}
EXPORT int ImmSetCompositionFontW(uintptr_t handle, const FontW *in) {
    if (!in) return fail(87);
    FontW font = *in;
    font.face[31] = 0;
    Context *c = use(handle);
    if (!c) return 0;
    c->font = font, c->has_font = 1;
    leave();
    return 1;
}
EXPORT int ImmGetCompositionFontA(uintptr_t handle, FontA *out) {
    FontW font;
    if (!out) return fail(87);
    if (!ImmGetCompositionFontW(handle, &font)) return 0;
    __builtin_memcpy(out->metrics, font.metrics, sizeof out->metrics);
    if (!WideCharToMultiByte(0, 0, font.face, -1, out->face, 32, NULL, NULL)) out->face[31] = 0;
    return 1;
}
EXPORT int ImmSetCompositionFontA(uintptr_t handle, const FontA *in) {
    FontW font = {0};
    char face[33] = {0};
    if (!in) return fail(87);
    __builtin_memcpy(font.metrics, in->metrics, sizeof font.metrics);
    __builtin_memcpy(face, in->face, 32);
    if (!MultiByteToWideChar(0, 0, face, -1, font.face, 32)) font.face[31] = 0;
    return ImmSetCompositionFontW(handle, &font);
}

// Completing or cancelling the composition: there is none, which is what the
// program wants. Everything else would need an input method.
EXPORT int ImmNotifyIME(uintptr_t handle, u32 action, u32 index, u32 value) {
    (void)value;
    if (!use(handle)) return 0;
    leave();
    return action == 0x15 && (index == 1 || index == 4); // CPS_COMPLETE, CPS_CANCEL
}
EXPORT int ImmGetCompositionStringW(uintptr_t handle, u32 kind, void *out, u32 bytes) {
    return (void)handle, (void)kind, (void)out, (void)bytes, 0;
}
EXPORT int ImmGetCompositionStringA(uintptr_t handle, u32 kind, void *out, u32 bytes) {
    return (void)handle, (void)kind, (void)out, (void)bytes, 0;
}
#define SET_STRING(name) \
    EXPORT int name(uintptr_t handle, u32 index, void *text, u32 bytes, void *reading, u32 size) { \
        return (void)handle, (void)index, (void)text, (void)bytes, (void)reading, (void)size, 0; \
    }
SET_STRING(ImmSetCompositionStringA)
SET_STRING(ImmSetCompositionStringW)
#define CANDIDATES(name) \
    EXPORT u32 name(uintptr_t handle, u32 index, void *list, u32 bytes) { \
        return (void)handle, (void)index, (void)list, (void)bytes, 0; \
    }
CANDIDATES(ImmGetCandidateListA)
CANDIDATES(ImmGetCandidateListW)

// Questions to the input method of a keyboard layout. No layout has one.
EXPORT u32 ImmGetDescriptionW(uintptr_t layout, u16 *out, u32 cap) {
    (void)layout;
    if (out && cap) *out = 0;
    return 0;
}
EXPORT u32 ImmGetDescriptionA(uintptr_t layout, char *out, u32 cap) {
    (void)layout;
    if (out && cap) *out = 0;
    return 0;
}
EXPORT u32 ImmGetIMEFileNameA(uintptr_t layout, char *out, u32 cap) {
    return ImmGetDescriptionA(layout, out, cap);
}
#define CONFIGURE(name) \
    EXPORT int name(uintptr_t layout, uintptr_t window, u32 mode, void *data) { \
        return (void)layout, (void)window, (void)mode, (void)data, 0; \
    }
CONFIGURE(ImmConfigureIMEA)
CONFIGURE(ImmConfigureIMEW)
#define ESCAPE(name) \
    EXPORT intptr_t name(uintptr_t layout, uintptr_t handle, u32 code, void *data) { \
        return (void)layout, (void)handle, (void)code, (void)data, 0; \
    }
ESCAPE(ImmEscapeA)
ESCAPE(ImmEscapeW)
#define REGISTER_WORD(name) \
    EXPORT int name(uintptr_t layout, const void *reading, u32 style, const void *word) { \
        return (void)layout, (void)reading, (void)style, (void)word, 0; \
    }
REGISTER_WORD(ImmRegisterWordA)
REGISTER_WORD(ImmRegisterWordW)
#define UI_MESSAGE(name) \
    EXPORT int name(uintptr_t ime, u32 message, uintptr_t w, intptr_t l) { \
        return (void)ime, (void)message, (void)w, (void)l, 0; \
    }
UI_MESSAGE(ImmIsUIMessageA)
UI_MESSAGE(ImmIsUIMessageW)
EXPORT u32 ImmGetVirtualKey(uintptr_t window) { return (void)window, 0xe5; } // VK_PROCESSKEY
