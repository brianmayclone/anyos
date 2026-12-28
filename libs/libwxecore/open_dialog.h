// SPDX-License-Identifier: MIT
// Win64 IFileOpenDialog for files or a folder, and IFileSaveDialog. The native picker owns the modal
// input loop and validates the selected path against the guest filesystem.
#pragma once
#include "win32/dialog_controls.h"
#include "win32/item_array.h"
typedef struct {
    uint32_t size;
    uintptr_t owner, instance;
    const uint16_t *filters;
    uintptr_t custom;
    uint32_t custom_capacity, index;
    uint16_t *file;
    uint32_t capacity;
    uintptr_t title_buffer;
    uint32_t title_capacity;
    uintptr_t initial_dir, title;
    uint32_t flags;
    uint16_t offset, extension_offset;
    uintptr_t default_extension, data, hook, template_name, reserved;
    uint32_t reserved_flags, flags_ex;
} OpenName64;
_Static_assert(sizeof(OpenName64) == 152 && offsetof(OpenName64, file) == 48 &&
               offsetof(OpenName64, flags) == 96, "OPENFILENAMEW layout");
__declspec(dllimport) int GetOpenFileNameW(OpenName64 *);
__declspec(dllimport) int GetSaveFileNameW(OpenName64 *);
uint32_t CommDlgExtendedError(void);
int wxe_choose_folder(uintptr_t owner, const uint16_t *title, uint16_t *path); // win32/folder_dialog.c

// Win64 IFileDialogEvents prefix. Pin the sink during callbacks so an
// event handler can unadvise itself without freeing its active frame.
typedef struct DialogEvents DialogEvents;
typedef struct {
    void *query;
    uint32_t (*add)(DialogEvents *);
    uint32_t (*release)(DialogEvents *);
    uint32_t (*file_ok)(DialogEvents *, void *);
} DialogEventMethods;
struct DialogEvents {
    const DialogEventMethods *vt;
};

typedef struct {
    const void *const *vt;
    uint32_t refs, options, index, count;
    int save, showing;
    DialogEvents *sink;
    uint32_t cookie;
    uint16_t name[ITEM_LIMIT], extension[32], title[256], folder[ITEM_LIMIT];
    uint16_t *filters;
    ShellItem *result; // a single choice
    ShellItem **results; // several, `chosen` of them
    uint32_t chosen;
    DialogControls custom; // IFileDialogCustomize
} OpenDialog;
static const void *const open_factory_vt[5], *const open_dialog_vt[29], *const save_dialog_vt[32];

static uint32_t open_add(OpenDialog *d) {
    return __atomic_add_fetch(&d->refs, 1, __ATOMIC_RELAXED);
}
static void forget_choice(OpenDialog *d) {
    if (d->result) desktop_release(d->result);
    for (uint32_t i = 0; i < d->chosen; ++i) desktop_release(d->results[i]);
    free(d->results);
    d->result = NULL, d->results = NULL, d->chosen = 0;
}
static uint32_t open_release(OpenDialog *d) {
    uint32_t refs = __atomic_sub_fetch(&d->refs, 1, __ATOMIC_ACQ_REL);
    if (!refs) {
        if (d->sink) d->sink->vt->release(d->sink);
        forget_choice(d);
        wxe_dialog_controls_free(&d->custom);
        free(d->filters);
        free(d);
    }
    return refs;
}
static uint32_t open_query(OpenDialog *d, const Guid *iid, void **out) {
    static const Guid unknown = {{[8] = 0xc0, [15] = 0x46}};
    static const Guid factory = {{1, [8] = 0xc0, [15] = 0x46}};
    static const Guid modal = {{0x57,0x16,0xdb,0xb4,0xd7,0x70,0x5e,0x48,
                                0x8e,0x3e,0x6f,0xcb,0x5a,0x5c,0x18,0x02}};
    static const Guid dialog = {{0x36,0x51,0xf8,0x42,0x7e,0xdb,0x9c,0x43,
                                 0x85,0xf1,0xe4,0x07,0x5d,0x13,0x5f,0xc8}};
    static const Guid open = {{0x88,0x72,0x7c,0xd5,0xad,0xd4,0x68,0x47,
                               0xbe,0x02,0x9d,0x96,0x95,0x32,0xd9,0x60}};
    static const Guid save = {{0x23,0xcd,0xbc,0x84,0xde,0x5f,0xdb,0x4c,
                               0xae,0xa4,0xaf,0x64,0xb8,0x3d,0x78,0xab}};
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!iid) return INVALID_ARG;
    static const Guid customize = {{0x1a,0xd2,0xfd,0xe6,0x3f,0x16,0x75,0x49,
                                    0x9c,0x8c,0xa6,0x9f,0x1b,0xa3,0x70,0x34}};
    if ((d->vt == open_dialog_vt || d->vt == save_dialog_vt) && equal_id(iid, &customize)) {
        *out = &d->custom;
        open_add(d);
        return 0;
    }
    int supported = d->vt == open_factory_vt ? equal_id(iid, &factory) :
        equal_id(iid, &modal) || equal_id(iid, &dialog) || equal_id(iid, d->save ? &save : &open);
    if (!supported && !equal_id(iid, &unknown)) return 0x80004002u;
    *out = d;
    open_add(d);
    return 0;
}
static uint32_t open_make(const void *const *vt, const Guid *iid, void **out, int save) {
    OpenDialog *d = malloc(sizeof *d);
    if (!d) return 0x8007000eu;
    *d = (OpenDialog){.vt = vt, .refs = 1, .options = save ? 0x80a : 0x1808,
                      .save = save, .index = 1};
    wxe_dialog_controls_init(&d->custom, d);
    uint32_t hr = open_query(d, iid, out);
    open_release(d);
    return hr;
}
static uint32_t file_dialog_factory(const Guid *iid, void **out, int save) {
    return open_make(open_factory_vt, iid, out, save);
}
static uint32_t open_create(OpenDialog *d, void *outer, const Guid *iid, void **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    if (outer) return 0x80040110u;
    return open_make(d->save ? save_dialog_vt : open_dialog_vt, iid, out, d->save);
}
static uint32_t open_lock(OpenDialog *d, int lock) {
    (void)d; (void)lock;
    return 0;
}
static uint32_t open_set_types(OpenDialog *d, uint32_t count, const uint16_t *const *types) {
    if (!types || !count || count > 256) return INVALID_ARG;
    if (d->filters) return 0x8000ffffu;
    // The existing picker selects a matching filter by extension. A program
    // can name the endings of all its languages in one type.
    enum { TYPES_LIMIT = 64 * 1024 }; // of the desktop
    size_t total = 1, n = 0;
    for (unsigned i = 0; i < count * 2; ++i) {
        const uint16_t *s = types[i];
        if (!s || !*s) return INVALID_ARG;
        while (*s && total <= TYPES_LIMIT) ++s, ++total;
        if (++total > TYPES_LIMIT) return INVALID_ARG;
    }
    uint16_t *filters = malloc(total * sizeof *filters);
    if (!filters) return 0x8007000eu;
    for (unsigned i = 0; i < count * 2; ++i)
        for (const uint16_t *s = types[i]; (filters[n++] = *s); ++s) {}
    filters[n] = 0;
    d->filters = filters;
    d->count = count;
    return 0;
}
static uint32_t open_set_index(OpenDialog *d, uint32_t index) {
    if (!index || index > d->count) return INVALID_ARG;
    d->index = index;
    return 0;
}
static uint32_t open_index(OpenDialog *d, uint32_t *out) {
    if (!out) return BAD_PTR;
    *out = d->index;
    return 0;
}
static uint32_t open_options(OpenDialog *d, uint32_t *out) {
    if (!out) return BAD_PTR;
    *out = d->options;
    return 0;
}
static uint32_t open_set_options(OpenDialog *d, uint32_t flags) {
    // NOCHANGEDIR, FORCEFILESYSTEM, PATHMUSTEXIST, FILEMUSTEXIST,
    // DONTADDTORECENT, DEFAULTNOMINIMODE, and PICKFOLDERS and ALLOWMULTISELECT
    // to open. No virtual items.
    if (flags & ~(d->save ? 0x2200084au : 0x22001a68u)) return NOT_IMPL;
    d->options = flags;
    return 0;
}
static uint32_t dialog_advise(OpenDialog *d, DialogEvents *sink, uint32_t *cookie) {
    if (!cookie) return BAD_PTR;
    *cookie = 0;
    if (!sink) return INVALID_ARG;
    if (d->sink) return 0x80040201u; // CONNECT_E_ADVISELIMIT
    sink->vt->add(sink);
    d->sink = sink;
    if (!++d->cookie) ++d->cookie;
    *cookie = d->cookie;
    return 0;
}
static uint32_t dialog_unadvise(OpenDialog *d, uint32_t cookie) {
    DialogEvents *sink = d->sink;
    if (!sink || d->cookie != cookie) return 0x80040200u; // CONNECT_E_NOCONNECTION
    d->sink = NULL;
    sink->vt->release(sink);
    return 0;
}
static uint32_t item_of(const uint16_t *path, ShellItem **out) {
    return SHCreateItemFromParsingName(path, NULL, &shell_item_id, (void **)out);
}
// The folder, then the names in it, each terminated, with an empty one last.
static uint32_t take_several(OpenDialog *d, const uint16_t *text) {
    uint16_t path[ITEM_LIMIT];
    unsigned length = 0, count = 0;
    while (text[length]) ++length;
    if (!length || length + 1 >= ITEM_LIMIT) return 0x800700ceu;
    __builtin_memcpy(path, text, length * sizeof *path);
    unsigned folder = length;
    if (path[length - 1] != '\\' && path[length - 1] != '/') path[folder++] = path[0] == '/' ? '/' : '\\';
    text += length + 1; // to the first name
    for (const uint16_t *s = text; *s; ++count) while (*s++) {}
    if (!(d->results = malloc(count * sizeof *d->results))) return 0x8007000eu;
    while (*text) {
        unsigned n = 0;
        while (text[n] && folder + n < ITEM_LIMIT) ++n;
        if (folder + n == ITEM_LIMIT) return 0x800700ceu;
        __builtin_memcpy(path + folder, text, (n + 1) * sizeof *path);
        uint32_t hr = item_of(path, &d->results[d->chosen]);
        if (hr) return hr;
        ++d->chosen;
        text += n + 1;
    }
    return 0;
}
static uint32_t pick_several(OpenDialog *d, uintptr_t owner) {
    enum { ROOM = 65536 }; // characters for all names
    uint16_t *text = malloc(ROOM * sizeof *text);
    if (!text) return 0x8007000eu;
    text[0] = 0;
    OpenName64 name = {.size = sizeof name, .owner = owner, .filters = d->filters, .index = d->index, .file = text,
                       .capacity = ROOM, .title = (uintptr_t)d->title, .initial_dir = (uintptr_t)d->folder,
                       .flags = 0x80200, .default_extension = (uintptr_t)d->extension}; // OFN_EXPLORER, ALLOWMULTISELECT
    uint32_t hr = GetOpenFileNameW(&name) ? 0 : CommDlgExtendedError() ? 0x80004005u : 0x800704c7u;
    if (!hr) {
        d->index = name.index;
        unsigned n = 0;
        while (text[n]) ++n;
        hr = text[n + 1] ? take_several(d, text) : item_of(text, &d->result);
        if (hr) forget_choice(d);
    }
    free(text);
    return hr;
}
static uint32_t dialog_pick(OpenDialog *d, uintptr_t owner) {
    forget_choice(d);
    uint16_t path[ITEM_LIMIT] = {0};
    if (d->options & 0x20) { // FOS_PICKFOLDERS
        __builtin_memcpy(path, d->folder, sizeof path);
        if (!wxe_choose_folder(owner, d->title, path)) return CommDlgExtendedError() ? 0x80004005u : 0x800704c7u;
        return item_of(path, &d->result);
    }
    if (d->options & 0x200) return pick_several(d, owner);
    if (d->save) __builtin_memcpy(path, d->name, sizeof path);
    OpenName64 name = {.size = sizeof name, .owner = owner, .filters = d->filters,
                       .index = d->index, .file = path, .capacity = ITEM_LIMIT,
                       .title = (uintptr_t)d->title, .initial_dir = (uintptr_t)d->folder, .flags = d->options & 2, .default_extension = (uintptr_t)d->extension};
    if (!(d->save ? GetSaveFileNameW(&name) : GetOpenFileNameW(&name)))
        return CommDlgExtendedError() ? 0x80004005u : 0x800704c7u;
    d->index = name.index;
    if (d->save) {
        ItemList list;
        uint32_t hr = parse_item_path(path, &list, 0, NULL, 1);
        return hr ? hr : item_take(list, &shell_item_id, (void **)&d->result);
    }
    return item_of(path, &d->result);
}
static uint32_t open_show(OpenDialog *d, uintptr_t owner) {
    if (d->showing) return 0x8000ffffu;
    open_add(d);
    d->showing = 1;
    uint32_t hr;
    do {
        hr = dialog_pick(d, owner);
        if (hr || !d->sink) break;
        DialogEvents *sink = d->sink;
        sink->vt->add(sink);
        hr = sink->vt->file_ok(sink, d);
        sink->vt->release(sink);
        if (hr) forget_choice(d);
    } while (hr == 1); // S_FALSE vetoes this selection. Ask again.
    d->showing = 0;
    open_release(d);
    return hr;
}
static uint32_t open_result(OpenDialog *d, ShellItem **out) {
    if (!out) return BAD_PTR;
    *out = d->result;
    if (!*out) return 0x8000ffffu;
    desktop_add(*out);
    return 0;
}
static uint32_t open_filename(OpenDialog *d, uint16_t **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    if (!d->result && d->name[0]) {
        unsigned n = 0;
        while (d->name[n]) ++n;
        *out = CoTaskMemAlloc((n + 1) * sizeof(uint16_t));
        if (!*out) return 0x8007000eu;
        __builtin_memcpy(*out, d->name, (n + 1) * sizeof(uint16_t));
        return 0;
    }
    return d->result ? item_name(d->result, 0, out) : 0x8000ffffu;
}
// SetDefaultFolder and SetFolder. The later call counts.
static uint32_t open_set_folder(OpenDialog *d, ShellItem *item) {
    if (!item) return INVALID_ARG;
    uint16_t *path;
    uint32_t hr = item_name(item, 0x80058000u, &path); // SIGDN_FILESYSPATH
    if (hr) return hr;
    unsigned n = 0;
    while (path[n] && n < ITEM_LIMIT) ++n;
    if (n < ITEM_LIMIT) __builtin_memcpy(d->folder, path, (n + 1) * sizeof *path);
    CoTaskMemFree(path);
    return n < ITEM_LIMIT ? 0 : 0x800700ceu;
}
static uint32_t open_folder(OpenDialog *d, void **out) {
    if (!out) return BAD_PTR;
    *out = NULL;
    ShellItem *first = d->chosen ? d->results[0] : d->result;
    return first ? item_parent(first, out) : 0x8000ffffu;
}
static uint32_t open_unsupported(OpenDialog *d, ...) {
    (void)d;
    return NOT_IMPL;
}
static uint32_t open_no_array(OpenDialog *d, void **out) {
    (void)d;
    if (!out) return BAD_PTR;
    *out = NULL;
    return NOT_IMPL;
}
// The choice as a list, which stays as it is during later Show calls.
static uint32_t open_results(OpenDialog *d, void **out) {
    static const Guid array = {{0x6d,0xa7,0x3e,0xb6,0x85,0x1f,0x6f,0x45,
                                0xa1,0x9c,0x48,0x15,0x9e,0xfa,0x85,0x8b}};
    if (!out) return BAD_PTR;
    *out = NULL;
    if (d->chosen) return wxe_item_array((void *const *)d->results, d->chosen, &array, out);
    return d->result ? wxe_item_array((void *const *)&d->result, 1, &array, out) : 0x8000ffffu;
}
static const void *const open_factory_vt[5] = {
    open_query, open_add, open_release, open_create, open_lock
};
static uint32_t dialog_copy(uint16_t *dest, unsigned capacity, const uint16_t *src) {
    if (!src) return INVALID_ARG;
    unsigned n = 0;
    while (n < capacity && src[n]) ++n;
    if (n == capacity) return 0x800700ceu;
    __builtin_memcpy(dest, src, (n + 1) * sizeof(uint16_t));
    return 0;
}
static uint32_t dialog_set_title(OpenDialog *d, const uint16_t *title) {
    return dialog_copy(d->title, 256, title);
}
static uint32_t dialog_set_extension(OpenDialog *d, const uint16_t *extension) {
    return dialog_copy(d->extension, 32, extension);
}
static const void *const open_dialog_vt[29] = {
    open_query, open_add, open_release, open_show,
    open_set_types, open_set_index, open_index,
    dialog_advise, dialog_unadvise,
    open_set_options, open_options,
    open_set_folder, open_set_folder, open_folder, open_result,
    open_unsupported, open_filename,
    dialog_set_title, open_unsupported, open_unsupported, // custom labels
    open_result,
    open_unsupported, dialog_set_extension, open_unsupported, // places, Close
    open_unsupported, open_unsupported, open_unsupported, // persisted state, filter
    open_results, open_no_array
};

static uint32_t save_set_filename(OpenDialog *d, const uint16_t *name) {
    return dialog_copy(d->name, ITEM_LIMIT, name);
}
static const void *const save_dialog_vt[32] = {
    open_query, open_add, open_release, open_show,
    open_set_types, open_set_index, open_index,
    dialog_advise, dialog_unadvise,
    open_set_options, open_options,
    open_set_folder, open_set_folder, open_folder, open_result,
    save_set_filename, open_filename,
    dialog_set_title, open_unsupported, open_unsupported,
    open_result,
    open_unsupported, dialog_set_extension, open_unsupported,
    open_unsupported, open_unsupported, open_unsupported,
    // SaveAsItem, Properties, CollectedProperties, GetProperties, ApplyProperties
    open_unsupported, open_unsupported, open_unsupported, open_unsupported, open_unsupported
};
