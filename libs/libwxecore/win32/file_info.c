// SPDX-License-Identifier: MIT
// SHGetFileInfoW: name, type, attributes and icon of a file or folder.
// The icon comes from the file itself, from the program that registered its
// extension, or from the icons of anyOS that WXE keeps on drive C.
#include "dispatcher.h"
#include "image_list_object.h"
#ifdef _M_IX86
#define API __stdcall
#define IMPORT
#else
#define API
#define IMPORT DISPATCH_IMPORT
#endif
IMPORT u32 API GetFileAttributesW(const u16 *);
IMPORT u32 API ExpandEnvironmentStringsW(const u16 *, u16 *, u32);
IMPORT int API RegOpenKeyExW(uintptr_t, const u16 *, u32, u32, uintptr_t *);
IMPORT int API RegQueryValueExW(uintptr_t, const u16 *, u32 *, u32 *, void *, u32 *);
IMPORT int API RegCloseKey(uintptr_t);
int API SHGetPathFromIDListW(const void *, u16 *);
u32 API ExtractIconExW(const u16 *, int, uintptr_t *, uintptr_t *, u32);
uintptr_t API ImageList_Create(int, int, u32, int, int);
int API ImageList_ReplaceIcon(uintptr_t, int, uintptr_t);
int API DestroyIcon(uintptr_t);
int API GetSystemMetrics(int);
int API ImageList_GetIconSize(uintptr_t, int *, int *);
uintptr_t API ImageList_GetIcon(uintptr_t, int, u32);
void *malloc(size_t);
void free(void *);

enum { PATH = 260, FOLDER = 16, CACHED = 256 };
enum {
    SMALL = 1, OPEN = 2, SHELL_SIZE = 4, PIDL = 8, USE_ATTRIBUTES = 0x10, OVERLAYS = 0x20,
    ICON = 0x100, DISPLAY = 0x200, TYPE = 0x400, ATTRIBUTES = 0x800, LOCATION = 0x1000, INDEX = 0x4000,
    SELECTED = 0x10000
};

typedef struct {
    uintptr_t icon;
    u32 index, attributes;
    u16 name[PATH], type[80];
} FileInfo;
_Static_assert(sizeof(FileInfo) == 688 + sizeof(uintptr_t), "SHFILEINFOW size");

typedef struct { u16 path[PATH]; int index; } Source;

static u32 copy(u16 *out, const u16 *s, u32 cap) {
    u32 n = 0;
    for (; s[n] && n + 1 < cap; ++n) out[n] = s[n];
    out[n] = 0;
    return n;
}
static u16 lower(u16 c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }
static int same(const u16 *a, const u16 *b) {
    while (*a && lower(*a) == lower(*b)) ++a, ++b;
    return lower(*a) == lower(*b);
}
// The last part of a path. A root keeps its whole name.
static const u16 *leaf(const u16 *path) {
    const u16 *name = path;
    for (const u16 *p = path; *p; ++p)
        if ((*p == '\\' || *p == '/') && p[1]) name = p + 1;
    return name;
}
static const u16 *extension(const u16 *path) {
    const u16 *dot = L"";
    for (const u16 *p = leaf(path); *p; ++p)
        if (*p == '.') dot = p;
    return dot;
}

// ---- What programs registered for an extension
static int class_text(const u16 *name, const u16 *below, u16 *out, u32 cap) {
    u16 key[PATH + 32];
    u32 n = copy(key, name, PATH), type = 0, bytes = (cap - 1) * 2;
    uintptr_t h;
    copy(key + n, below, 32);
    out[0] = 0;
    if (RegOpenKeyExW((uintptr_t)(intptr_t)(int32_t)0x80000000u, key, 0, 0x20019, &h)) return 0; // KEY_READ
    int status = RegQueryValueExW(h, NULL, NULL, &type, out, &bytes);
    RegCloseKey(h);
    if (status || (type != 1 && type != 2)) bytes = 0;
    out[bytes / 2] = 0;
    return out[0] != 0;
}
// The command that opens a file, as the program of its extension registered it.
int wxe_open_command(const u16 *path, u16 *out, u32 capacity) {
    static const u16 below[] = L"\\shell\\open\\command";
    u16 class[PATH], text[1024];
    const u16 *ext = extension(path);
    if (!*ext || !class_text(ext, L"", class, PATH)) copy(class, ext, PATH);
    if (!*class || !class_text(class, below, text, 1024)) return 0;
    const u32 n = ExpandEnvironmentStringsW(text, out, capacity);
    return n && n <= capacity;
}
// Office registers most of its icons this way: C:\...\WINWORD.EXE,13
static int registered_icon(const u16 *path, const u16 *ext, Source *out) {
    u16 class[PATH], text[PATH];
    if (!*ext || !class_text(ext, L"", class, PATH)) copy(class, ext, PATH);
    if (!*class || !class_text(class, L"\\DefaultIcon", text, PATH)) return 0;
    u32 n = ExpandEnvironmentStringsW(text, out->path, PATH);
    if (!n || n > PATH) return 0;
    out->index = 0;
    u16 *comma = NULL, *p = out->path;
    int quoted = *p == '"';
    for (; *p; ++p) if (*p == ',') comma = p;
    if (comma) {
        int negative = comma[1] == '-', value = 0;
        const u16 *digit = comma + 1 + negative;
        for (; *digit >= '0' && *digit <= '9' && value < 100000; ++digit) value = value * 10 + *digit - '0';
        if (!*digit && digit > comma + 1 + negative) {
            out->index = negative ? -value : value;
            *comma = 0;
        }
    }
    if (quoted) {
        for (p = out->path; p[1] && p[1] != '"'; ++p) *p = p[1];
        *p = 0;
    }
    if (same(out->path, L"%1")) copy(out->path, path, PATH);
    return out->path[0] != 0;
}

// ---- Icons of anyOS for common kinds of files
static void system_icon(const u16 *ext, u32 attributes, Source *out) {
    static const struct { const u16 *icon, *extensions; } kinds[] = {
        {L"text", L".txt.log.ini.md.csv.rtf."},
        {L"document", L".doc.docx.docm.dot.dotx.odt.pdf.xls.xlsx.xlsm.ods.ppt.pptx.pptm.odp.xps."},
        {L"image", L".png.jpg.jpeg.gif.bmp.tif.tiff.svg.webp.heic.emf.wmf."},
        {L"audio", L".mp3.wav.wma.flac.ogg.m4a.aac.mid."},
        {L"video", L".mp4.avi.mkv.mov.wmv.webm.mpg.mpeg.m4v."},
        {L"archive", L".zip.rar.7z.cab.gz.tar.xz.bz2.iso."},
        {L"package", L".msi.msix.appx.msixbundle.appxbundle."},
        {L"program", L".exe.com.bat.cmd.scr."},
        {L"dll", L".dll.ocx.sys.drv.cpl."},
        {L"font", L".ttf.otf.ttc.fon."},
        {L"certificate", L".cer.crt.pfx.p7b.p12.pem."},
        {L"code", L".c.h.cpp.cs.js.ts.py.html.htm.xml.json.css.sql.ps1.vbs."},
        {L"config", L".reg.inf.cfg.conf.config."},
    };
    const u16 *name = attributes & FOLDER ? L"folder" : L"default";
    if (!(attributes & FOLDER) && *ext) {
        u16 list[128], wanted[24];
        u32 n = copy(wanted, ext, 22);
        wanted[n] = '.', wanted[n + 1] = 0;
        for (u32 i = 0; i < sizeof kinds / sizeof *kinds; ++i) {
            copy(list, kinds[i].extensions, 128);
            for (const u16 *p = list; *p; ++p) {
                u32 k = 0;
                while (wanted[k] && p[k] == lower(wanted[k])) ++k;
                if (!wanted[k]) name = kinds[i].icon;
            }
        }
    }
    u32 n = copy(out->path, L"C:\\Windows\\WXEIcons\\", PATH);
    n += copy(out->path + n, name, PATH - n);
    copy(out->path + n, L".ico", PATH - n);
    out->index = 0;
}

static int load(const Source *s, uintptr_t icons[2]) {
    icons[0] = icons[1] = 0;
    u32 n = ExtractIconExW(s->path, s->index, &icons[0], &icons[1], 1);
    if (n && n != UINT32_MAX && icons[0] && icons[1]) return 1;
    for (int i = 0; i < 2; ++i) if (icons[i]) DestroyIcon(icons[i]);
    icons[0] = icons[1] = 0;
    return 0;
}

// The first source that has an icon, and its two sizes.
static int find(const u16 *path, u32 attributes, int exists, Source *s, uintptr_t icons[2]) {
    const u16 *ext = extension(path);
    if (!(attributes & FOLDER)) {
        if (exists && (same(ext, L".exe") || same(ext, L".ico") || same(ext, L".scr"))) {
            copy(s->path, path, PATH);
            s->index = 0;
            if (load(s, icons)) return 1;
        }
        if (registered_icon(path, ext, s) && load(s, icons)) return 1;
    }
    system_icon(ext, attributes, s);
    return load(s, icons);
}

// ---- The system image lists: the same index in all sizes. The two for large
// pictures come into being when a program asks for one of them.
enum { LARGE_LIST, SMALL_LIST, EXTRA_LIST, JUMBO_LIST, LISTS };
static uintptr_t lists[LISTS];
static struct { u32 hash; int index; Source *source; } cache[CACHED];
static u32 cached;
static uint8_t busy;

static u32 hash_of(const Source *s) {
    u32 h = 2166136261u;
    for (const u16 *p = s->path; *p; ++p) h = (h ^ lower(*p)) * 16777619u;
    return (h ^ (u32)s->index) * 16777619u;
}
// The picture of a source in the size of a list. Without one, the usual icon
// keeps the place, so that the index stays the same.
static void add_picture(int which, const Source *s, uintptr_t instead) {
    int w, h;
    if (!lists[which] || !ImageList_GetIconSize(lists[which], &w, &h)) return;
    uintptr_t icon = s ? wxe_file_icon(s->path, s->index, w, h) : 0;
    ImageList_ReplaceIcon(lists[which], -1, icon ? icon : instead);
    if (icon) DestroyIcon(icon);
}
static int listed(const Source *s, uintptr_t large, uintptr_t small) {
    u32 hash = hash_of(s);
    int index = -1;
    while (__atomic_test_and_set(&busy, __ATOMIC_ACQUIRE)) __asm__ volatile("pause");
    for (u32 i = 0; i < cached; ++i) if (cache[i].hash == hash) index = cache[i].index;
    if (!lists[0]) lists[0] = ImageList_Create(GetSystemMetrics(11), GetSystemMetrics(12), 0x21, 16, 16);
    if (!lists[1]) lists[1] = ImageList_Create(GetSystemMetrics(49), GetSystemMetrics(50), 0x21, 16, 16);
    if (index < 0 && cached < CACHED && lists[0] && lists[1]) {
        index = ImageList_ReplaceIcon(lists[0], -1, large);
        Source *source = malloc(sizeof *source);
        if (source) *source = *s;
        for (int i = EXTRA_LIST; index >= 0 && i < LISTS; ++i) add_picture(i, s, large);
        if (index >= 0 && ImageList_ReplaceIcon(lists[1], -1, small) == index) {
            cache[cached].source = source;
            cache[cached].hash = hash;
            cache[cached++].index = index;
        } else {
            free(source);
            index = -1;
        }
    }
    __atomic_clear(&busy, __ATOMIC_RELEASE);
    return index;
}

static void type_name(const u16 *path, u32 attributes, u16 *out) {
    u16 class[PATH];
    const u16 *ext = extension(path);
    if (attributes & FOLDER) {
        copy(out, L"File folder", 80);
        return;
    }
    if (*ext && class_text(ext, L"", class, PATH) && class_text(class, L"", out, 80)) return;
    // Without a description: TXT File
    u32 n = *ext ? copy(out, ext + 1, 70) : 0;
    for (u32 i = 0; i < n; ++i) if (out[i] >= 'a' && out[i] <= 'z') out[i] -= 32;
    if (n) out[n++] = ' ';
    copy(out + n, L"File", 80 - n);
}

uintptr_t WIN(SHGetFileInfoW, 20) SHGetFileInfoW(const u16 *path, u32 attrs, FileInfo *info, u32 size, u32 flags) {
    u16 resolved[PATH];
    if (!info || size < sizeof *info || !path || (!*path && !(flags & USE_ATTRIBUTES)) || ((flags & PIDL) && (flags & USE_ATTRIBUTES))) {
        SetLastError(87);
        return 0;
    }
    if (flags & ~(SMALL | OPEN | SHELL_SIZE | PIDL | USE_ATTRIBUTES | OVERLAYS | ICON | DISPLAY | TYPE | ATTRIBUTES |
                  LOCATION | INDEX | SELECTED)) {
        SetLastError(50);
        return 0;
    }
    if (flags & PIDL) {
        if (!SHGetPathFromIDListW(path, resolved)) {
            SetLastError(87);
            return 0;
        }
        path = resolved;
    }
    if (!(flags & USE_ATTRIBUTES)) {
        attrs = GetFileAttributesW(path);
        if (attrs == UINT32_MAX) return 0;
    }
    uintptr_t result = 1;
    if (flags & (ICON | LOCATION | INDEX)) {
        Source source;
        uintptr_t icons[2] = {0};
        int small = (flags & SMALL) != 0;
        int found = find(path, attrs, !(flags & USE_ATTRIBUTES), &source, icons);
        int index = found && flags & INDEX ? listed(&source, icons[0], icons[1]) : 0;
        if (found && index >= 0) {
            if (flags & INDEX) {
                info->index = (u32)index;
                result = lists[small];
            }
            if (flags & LOCATION) {
                copy(info->name, source.path, PATH);
                info->index = (u32)source.index;
            }
            if (flags & ICON) {
                info->icon = icons[small];
                icons[small] = 0; // The caller destroys it.
            }
        } else {
            found = 0;
        }
        for (int i = 0; i < 2; ++i) if (icons[i]) DestroyIcon(icons[i]);
        if (!found) {
            SetLastError(2);
            return 0;
        }
    }
    if (flags & DISPLAY) copy(info->name, leaf(path), PATH);
    if (flags & TYPE) type_name(path, attrs, info->type);
    if (flags & ATTRIBUTES) {
        // SFGAO_FILESYSTEM, FOLDER, READONLY and HIDDEN.
        info->attributes = 0x40000000 | (attrs & 16 ? 0x20000000 : 0) | (attrs & 1 ? 0x40000 : 0) | (attrs & 2 ? 0x80000 : 0);
    }
    return result;
}

u32 WIN(SHGetImageList, 12) SHGetImageList(int kind, const void *interface, void **out) {
    if (!out) return 0x80004003;
    *out = NULL;
    if (kind < 0 || kind > 4 || !interface) return 0x80070057;
    // SHIL_SYSSMALL has the size of small icons, as SHIL_SMALL here.
    int which = kind == 3 ? SMALL_LIST : kind == 4 ? JUMBO_LIST : kind;
    while (__atomic_test_and_set(&busy, __ATOMIC_ACQUIRE)) __asm__ volatile("pause");
    if (!lists[which]) {
        int side = which == EXTRA_LIST ? 48 : 256;
        lists[which] = which == LARGE_LIST ? ImageList_Create(GetSystemMetrics(11), GetSystemMetrics(12), 0x21, 16, 16)
                     : which == SMALL_LIST ? ImageList_Create(GetSystemMetrics(49), GetSystemMetrics(50), 0x21, 16, 16)
                                           : ImageList_Create(side, side, 0x21, 16, 16);
        for (u32 i = 0; which >= EXTRA_LIST && i < cached; ++i) {
            uintptr_t usual = ImageList_GetIcon(lists[LARGE_LIST], cache[i].index, 0);
            add_picture(which, cache[i].source, usual);
            if (usual) DestroyIcon(usual);
        }
    }
    uintptr_t list = lists[which];
    __atomic_clear(&busy, __ATOMIC_RELEASE);
    if (!list) return 0x8007000e;
    typedef u32(__stdcall *Query)(uintptr_t, const void *, void **);
    return ((Query)wxe_image_list_methods[0])(list, interface, out);
}
