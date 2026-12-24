// SPDX-License-Identifier: MIT
// LZ32: files packed with COMPRESS.EXE (SZDD, LZSS with a window of 4 KiB).
// Unpacked files pass through unchanged, as on Windows. VerInstallFile copies
// such a file unless a newer version is already there.
#include "runtime.h"
u32 __stdcall CreateFileW(const u16 *, u32, u32, const void *, u32, u32, u32);
int __stdcall ReadFile(u32, void *, u32, u32 *, void *);
int __stdcall WriteFile(u32, const void *, u32, u32 *, void *);
u32 __stdcall SetFilePointer(u32, int, int *, u32);
int __stdcall CloseHandle(u32);
int __stdcall DeleteFileW(const u16 *);
int __stdcall MoveFileExW(const u16 *, const u16 *, u32);
u32 __stdcall GetFileAttributesW(const u16 *);
u32 __stdcall GetFullPathNameW(const u16 *, u32, u16 *, u16 **);
u32 __stdcall GetTempFileNameW(const u16 *, const u16 *, u32, u16 *);
int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
u32 __stdcall GetProcessHeap(void);
void *__stdcall HeapAlloc(u32, u32, u32);
int __stdcall HeapFree(u32, u32, void *);
u32 __stdcall GetLastError(void);
u32 __stdcall GetFileVersionInfoSizeW(const u16 *, u32 *);
int __stdcall GetFileVersionInfoW(const u16 *, u32, u32, void *);
int __stdcall VerQueryValueW(const void *, const u16 *, void **, u32 *);

enum { BAD_IN = -1, BAD_OUT = -2, READ_ERROR = -3, WRITE_ERROR = -4, NO_MEMORY = -5, BAD_VALUE = -7 };
enum { FIRST = 0x400, SLOTS = 16, HEAD = 14, WINDOW = 4096, INPUT = 4096, PATH = 260 };
typedef struct {
    u32 file, size, position; // unpacked size and next byte for the program
    u32 done;                 // unpacked so far
    u32 have, at, flags, copy, from; // state of the unpacker
    int failed;
    u8 window[WINDOW], input[INPUT];
} Packed;
static Packed *slots[SLOTS];

static void restart(Packed *p) {
    SetFilePointer(p->file, HEAD, NULL, 0);
    p->done = p->have = p->at = p->copy = p->from = 0;
    p->flags = 1;
    p->failed = 0;
    for (u32 i = 0; i < WINDOW; ++i) p->window[i] = ' ';
}
static int input(Packed *p) {
    if (p->at == p->have) {
        p->at = p->have = 0;
        if (!ReadFile(p->file, p->input, INPUT, &p->have, NULL) || !p->have) return -1;
    }
    return p->input[p->at++];
}
// The next byte, or -1 at a damaged end.
static int unpack(Packed *p) {
    if (!p->copy) {
        if (p->flags == 1) {
            int b = input(p);
            if (b < 0) return -1;
            p->flags = (u32)b | 0x100;
        }
        int literal = p->flags & 1, b = input(p);
        p->flags >>= 1;
        if (b < 0) return -1;
        if (literal) {
            // The window starts being filled 16 bytes before its end.
            p->window[(WINDOW - 16 + p->done++) % WINDOW] = (u8)b;
            return b;
        }
        int high = input(p);
        if (high < 0) return -1;
        p->from = (u32)b | (u32)(high & 0xf0) << 4;
        p->copy = (u32)(high & 15) + 3;
    }
    u8 b = p->window[p->from++ % WINDOW];
    --p->copy;
    p->window[(WINDOW - 16 + p->done++) % WINDOW] = b;
    return b;
}
static Packed *packed(int handle) {
    return handle >= FIRST && handle < FIRST + SLOTS ? __atomic_load_n(&slots[handle - FIRST], __ATOMIC_ACQUIRE) : NULL;
}

// Wrap an open file. An unpacked one keeps its own handle.
int WIN(LZInit, 4) LZInit(int file) {
    static const u8 magic[9] = {'S', 'Z', 'D', 'D', 0x88, 0xf0, 0x27, 0x33, 'A'};
    u8 head[HEAD];
    u32 n = 0;
    SetFilePointer((u32)file, 0, NULL, 0);
    if (!ReadFile((u32)file, head, HEAD, &n, NULL)) return BAD_IN;
    if (n != HEAD || __builtin_memcmp(head, magic, sizeof magic)) {
        SetFilePointer((u32)file, 0, NULL, 0);
        return file;
    }
    Packed *p = HeapAlloc(GetProcessHeap(), 8, sizeof *p);
    if (!p) return NO_MEMORY;
    p->file = (u32)file;
    __builtin_memcpy(&p->size, head + 10, 4);
    restart(p);
    for (int i = 0; i < SLOTS; ++i) {
        Packed *empty = NULL;
        if (__atomic_compare_exchange_n(&slots[i], &empty, p, 0, __ATOMIC_ACQ_REL, __ATOMIC_RELAXED)) return FIRST + i;
    }
    HeapFree(GetProcessHeap(), 0, p);
    return NO_MEMORY;
}
void WIN(LZClose, 4) LZClose(int handle) {
    Packed *p = packed(handle);
    if (!p) {
        CloseHandle((u32)handle);
        return;
    }
    __atomic_store_n(&slots[handle - FIRST], NULL, __ATOMIC_RELEASE);
    CloseHandle(p->file);
    HeapFree(GetProcessHeap(), 0, p);
}
int WIN(LZRead, 12) LZRead(int handle, void *out, int bytes) {
    Packed *p = packed(handle);
    u32 n = 0;
    if (bytes < 0) return BAD_VALUE;
    if (!p) return ReadFile((u32)handle, out, (u32)bytes, &n, NULL) ? (int)n : READ_ERROR;
    // Seeking back starts over, as the packed data has no index.
    if (p->position < p->done) restart(p);
    while (p->done < p->position && !p->failed) p->failed = unpack(p) < 0;
    while (n < (u32)bytes && p->position < p->size && !p->failed) {
        int b = unpack(p);
        if (b < 0) {
            p->failed = 1;
            break;
        }
        ((u8 *)out)[n++] = (u8)b;
        ++p->position;
    }
    return p->failed && !n ? READ_ERROR : (int)n;
}
int WIN(LZSeek, 12) LZSeek(int handle, int offset, int origin) {
    Packed *p = packed(handle);
    if (origin < 0 || origin > 2) return BAD_VALUE;
    if (!p) {
        u32 at = SetFilePointer((u32)handle, offset, NULL, (u32)origin);
        return at == UINT32_MAX ? BAD_VALUE : (int)at;
    }
    int64_t at = (int64_t)offset + (origin == 1 ? p->position : origin == 2 ? p->size : 0);
    if (at < 0 || at > p->size) return BAD_VALUE;
    p->position = (u32)at;
    return (int)at;
}
int WIN(LZCopy, 8) LZCopy(int from, int to) {
    enum { CHUNK = 65536 };
    Packed *out = packed(to), *in = packed(from);
    u8 *buffer = HeapAlloc(GetProcessHeap(), 0, CHUNK);
    if (!buffer) return NO_MEMORY;
    int total = 0, n;
    while ((n = LZRead(from, buffer, CHUNK)) > 0) {
        u32 done = 0;
        if (!WriteFile(out ? out->file : (u32)to, buffer, (u32)n, &done, NULL) || done != (u32)n) {
            n = WRITE_ERROR;
            break;
        }
        total += n;
    }
    if (!n && in && in->failed) n = READ_ERROR;
    HeapFree(GetProcessHeap(), 0, buffer);
    return n < 0 ? n : total;
}

typedef struct {
    u8 bytes, fixed;
    u16 error, reserved[2];
    char path[128];
} OpenStruct;
_Static_assert(sizeof(OpenStruct) == 136, "OFSTRUCT");
int WIN(LZOpenFileW, 12) LZOpenFileW(const u16 *name, OpenStruct *about, u32 mode) {
    enum { WRITE = 1, READ_WRITE = 2, PARSE = 0x100, DELETE = 0x200, CREATE = 0x1000, EXIST = 0x4000 };
    if (!name || !about) return BAD_IN;
    u16 full[PATH];
    u32 n = GetFullPathNameW(name, PATH, full, NULL);
    *about = (OpenStruct){.bytes = sizeof *about, .fixed = 1};
    if (!n || n >= PATH) {
        about->error = 3;
        return BAD_IN;
    }
    WideCharToMultiByte(0, 0, full, -1, about->path, sizeof about->path - 1, NULL, NULL);
    if (mode & PARSE) return 0;
    if (mode & DELETE) {
        if (DeleteFileW(full)) return 1;
        about->error = (u16)GetLastError();
        return BAD_IN;
    }
    u32 kind = mode & 3, access = mode & CREATE || kind == READ_WRITE ? 0xc0000000u : kind == WRITE ? 0x40000000u : 0x80000000u;
    u32 share = (mode & 0x70) == 0x10 ? 0 : (mode & 0x70) == 0x20 ? 1 : (mode & 0x70) == 0x30 ? 2 : 3;
    u32 file = CreateFileW(full, access, share, NULL, mode & CREATE ? 2 : 3, 0x80, 0);
    if (file == UINT32_MAX) {
        about->error = (u16)GetLastError();
        return mode & CREATE ? BAD_OUT : BAD_IN;
    }
    if (mode & EXIST) {
        CloseHandle(file);
        return 1;
    }
    if (mode & CREATE || kind) return (int)file;
    int handle = LZInit((int)file);
    if (handle < 0) CloseHandle(file);
    return handle;
}
static int widen(const char *text, u16 *out) { return MultiByteToWideChar(0, 0, text, -1, out, PATH); }
int WIN(LZOpenFileA, 12) LZOpenFileA(const char *name, OpenStruct *about, u32 mode) {
    u16 wide[PATH];
    return name && widen(name, wide) ? LZOpenFileW(wide, about, mode) : BAD_IN;
}

// VerInstallFile
static int join(u16 *out, const u16 *folder, const u16 *file) {
    u32 n = 0;
    for (; folder && *folder; ++folder)
        if (n < PATH - 2) out[n++] = *folder;
    if (n && out[n - 1] != '\\' && out[n - 1] != '/' && out[n - 1] != ':') out[n++] = '\\';
    for (; *file; ++file) {
        if (n >= PATH - 1) return 0;
        out[n++] = *file;
    }
    out[n] = 0;
    return 1;
}
// Version numbers, type and language. 0 without a version resource.
static int about_version(const u16 *path, u32 version[2], u32 kind[2], u32 *language) {
    u32 ignored, size = GetFileVersionInfoSizeW(path, &ignored), n;
    u8 *data = size ? HeapAlloc(GetProcessHeap(), 0, size) : NULL;
    u32 *fixed, *table;
    int ok = data && GetFileVersionInfoW(path, 0, size, data) && VerQueryValueW(data, L"\\", (void **)&fixed, &n) && n >= 52;
    if (ok) {
        version[0] = fixed[2], version[1] = fixed[3];
        kind[0] = fixed[9], kind[1] = fixed[10];
        *language = VerQueryValueW(data, L"\\VarFileInfo\\Translation", (void **)&table, &n) && n >= 4 ? *table : 0;
    }
    HeapFree(GetProcessHeap(), 0, data);
    return ok;
}
u32 WIN(VerInstallFileW, 32) VerInstallFileW(u32 flags, const u16 *source, const u16 *target, const u16 *source_folder,
                                            const u16 *folder, const u16 *current, u16 *temporary, u32 *length) {
    enum { FORCE = 1, KEEP_OLD = 2, TEMP = 1, MISMATCH = 2, OLDER = 4, OTHER_LANGUAGE = 8, OTHER_CODE_PAGE = 16,
           OTHER_TYPE = 32, NO_SPACE = 0x100, ACCESS = 0x200, SHARING = 0x400, NO_CREATE = 0x800, NO_DELETE_OLD = 0x4000,
           NO_READ = 0x10000, NO_RENAME = 0x2000, OUT_OF_MEMORY = 0x8000 };
    u16 from[PATH], to[PATH], temp[PATH], old[PATH];
    if (!source || !target || !join(from, source_folder, source) || !join(to, folder, target)) return NO_READ;
    OpenStruct about;
    int in = LZOpenFileW(from, &about, 0);
    if (in < 0) return in == NO_MEMORY ? OUT_OF_MEMORY : NO_READ;
    if (!GetTempFileNameW(folder && *folder ? folder : L".", L"ver", 0, temp)) {
        LZClose(in);
        return NO_CREATE;
    }
    int out = LZOpenFileW(temp, &about, 0x1000);
    int copied = out < 0 ? out : LZCopy(in, out);
    LZClose(in);
    if (out >= 0) LZClose(out);
    if (copied < 0) {
        DeleteFileW(temp);
        return out < 0 ? NO_CREATE : copied == WRITE_ERROR ? NO_SPACE : copied == NO_MEMORY ? OUT_OF_MEMORY : NO_READ;
    }
    u32 v1[2], v2[2], k1[2], k2[2], l1, l2, result = 0;
    if (!(flags & FORCE) && about_version(to, v1, k1, &l1) && about_version(temp, v2, k2, &l2)) {
        if (v2[0] < v1[0] || (v2[0] == v1[0] && v2[1] < v1[1])) result |= OLDER | MISMATCH;
        if (k1[0] != k2[0] || k1[1] != k2[1]) result |= OTHER_TYPE | MISMATCH;
        if ((l1 ^ l2) & 0xffff) result |= OTHER_LANGUAGE | MISMATCH;
        if ((l1 ^ l2) >> 16) result |= OTHER_CODE_PAGE | MISMATCH;
    }
    if (result) {
        // The new file stays for a second call that forces it.
        const u16 *name = temp;
        for (const u16 *p = temp; *p; ++p)
            if (*p == '\\' || *p == '/') name = p + 1;
        u32 n = 0;
        while (name[n]) ++n;
        if (length && temporary && *length > n) {
            __builtin_memcpy(temporary, name, (n + 1) * 2);
            result |= TEMP;
        } else {
            DeleteFileW(temp);
        }
        if (length) *length = n + 1;
        return result;
    }
    if (!MoveFileExW(temp, to, 1 | 2)) {
        u32 error = GetLastError();
        DeleteFileW(temp);
        return error == 5 ? ACCESS : error == 32 ? SHARING : NO_RENAME;
    }
    if (!(flags & KEEP_OLD) && current && *current && join(old, current, target) && GetFileAttributesW(old) != UINT32_MAX) {
        // Only an old copy in another folder goes away.
        u16 a[PATH], b[PATH];
        u32 n = GetFullPathNameW(old, PATH, a, NULL), m = GetFullPathNameW(to, PATH, b, NULL);
        int same = n == m;
        for (u32 i = 0; same && i < n; ++i) same = (a[i] | 32) == (b[i] | 32);
        if (!same && !DeleteFileW(old)) result = NO_DELETE_OLD;
    }
    return result;
}
u32 WIN(VerInstallFileA, 32) VerInstallFileA(u32 flags, const char *source, const char *target, const char *source_folder,
                                            const char *folder, const char *current, char *temporary, u32 *length) {
    u16 text[5][PATH], temp[PATH];
    const char *given[5] = {source, target, source_folder, folder, current};
    for (int i = 0; i < 5; ++i) {
        text[i][0] = 0;
        if (given[i] && !widen(given[i], text[i])) return 0x10000;
    }
    if (!source || !target) return 0x10000;
    u32 room = length && temporary && *length ? PATH : 0;
    u32 result = VerInstallFileW(flags, text[0], text[1], text[2], text[3], text[4], temp, &room);
    if (result & 1) {
        if (!WideCharToMultiByte(0, 0, temp, -1, temporary, (int)*length, NULL, NULL)) result &= ~1u;
    }
    if (length) *length = room;
    return result;
}
