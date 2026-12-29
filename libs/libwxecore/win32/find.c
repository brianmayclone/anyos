// SPDX-License-Identifier: MIT
// Both PE formats use the same WIN32_FIND_DATAW layout. The WXE kernel
// keeps the search cursor and allocates an ABI-sized handle.
#include "dispatcher.h"

#ifdef _M_IX86
unsigned char WIN(CreateSymbolicLinkW, 12) CreateSymbolicLinkW(const u16 *link, const u16 *target, u32 flags) {
    return wxe_call(0x02da, U(link), U(target), flags, 0) != 0;
}

int WIN(SetEndOfFile, 4) SetEndOfFile(u32 handle) { return wxe_call(0x0261, handle, 0, 0, 0); }
int WIN(FlushFileBuffers, 4) FlushFileBuffers(u32 handle) { return wxe_call(0x02ca, handle, 0, 0, 0); }

u32 WIN(FindFirstFileW, 8) FindFirstFileW(const u16 *name, void *data) {
    return wxe_call(0x262, U(name), U(data), 0, 0);
}

int WIN(FindNextFileW, 8) FindNextFileW(u32 handle, void *data) {
    return wxe_call(0x295, handle, U(data), 0, 0);
}

int WIN(FindClose, 4) FindClose(u32 handle) { return wxe_call(0x263, handle, 0, 0, 0); }

int WIN(SetFileAttributesA, 8) SetFileAttributesA(const char *path, u32 attrs) {
    return wxe_call(0x02d5, U(path), attrs, 0, 0);
}
int WIN(SetFileAttributesW, 8) SetFileAttributesW(const u16 *path, u32 attrs) {
    return wxe_call(0x02d6, U(path), attrs, 0, 0);
}

u32 WIN(GetFinalPathNameByHandleW, 16) GetFinalPathNameByHandleW(u32 handle, u16 *out, u32 capacity, u32 flags) {
    return wxe_call(0x030a, handle, U(out), capacity, flags);
}
int WIN(GetFileInformationByHandle, 8) GetFileInformationByHandle(u32 handle, void *data) {
    return wxe_call(0x291, handle, U(data), 0, 0);
}

// The kernel refuses the classes whose records contain a handle.
int WIN(GetFileInformationByHandleEx, 16) GetFileInformationByHandleEx(u32 handle, u32 class, void *data, u32 bytes) {
    return wxe_call(0x2d2, handle, class, U(data), bytes);
}
int WIN(SetFileInformationByHandle, 16) SetFileInformationByHandle(u32 handle, u32 class, const void *data, u32 bytes) {
    return wxe_call(0x313, handle, class, U(data), bytes);
}

int WIN(GetFileAttributesExW, 12) GetFileAttributesExW(const u16 *name, u32 level, void *data) {
    return wxe_call(0x292, U(name), level, U(data), 0);
}
#else
DISPATCH_IMPORT uintptr_t FindFirstFileW(const u16 *, void *);
DISPATCH_IMPORT int GetFileInformationByHandle(uintptr_t, void *);
#endif

#ifndef _M_IX86
DISPATCH_IMPORT int FindNextFileW(uintptr_t, void *);
DISPATCH_IMPORT int FindClose(uintptr_t);
#endif
DISPATCH_IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
DISPATCH_IMPORT int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
DISPATCH_IMPORT u32 __stdcall GetLastError(void);
DISPATCH_IMPORT u32 __stdcall GetLogicalDrives(void);
DISPATCH_IMPORT u32 __stdcall GetModuleFileNameW(uintptr_t, u16 *, u32);
DISPATCH_IMPORT size_t __stdcall VirtualQuery(const void *, void *, size_t);
extern void *malloc(size_t);
extern void free(void *);

typedef struct { u32 fields[11]; u16 name[260], alternate[14]; } FindDataW;
typedef struct { u32 fields[11]; char name[260], alternate[14]; } FindDataA;
_Static_assert(sizeof(FindDataW) == 592 && sizeof(FindDataA) == 320, "WIN32_FIND_DATA");

static int narrow_record(const FindDataW *src, FindDataA *dst) {
    FindDataA result = {0};
    __builtin_memcpy(result.fields, src->fields, sizeof result.fields);
    if (!WideCharToMultiByte(0, 0, src->name, -1, result.name, sizeof result.name, NULL, NULL) ||
        !WideCharToMultiByte(0, 0, src->alternate, -1, result.alternate, sizeof result.alternate, NULL, NULL))
        return 0;
    *dst = result;
    return 1;
}

uintptr_t WIN(FindFirstFileA, 8) FindFirstFileA(const char *pattern, FindDataA *data) {
    if (!pattern || !data) {
        SetLastError(87);
        return UINTPTR_MAX;
    }
    u16 name[1024];
    if (!MultiByteToWideChar(0, 0, pattern, -1, name, 1024))
        return UINTPTR_MAX;
    FindDataW wide;
    uintptr_t h = FindFirstFileW(name, &wide);
    if (h != UINTPTR_MAX && !narrow_record(&wide, data)) {
        u32 error = GetLastError();
        FindClose(h);
        SetLastError(error);
        return UINTPTR_MAX;
    }
    return h;
}

int WIN(FindNextFileA, 8) FindNextFileA(uintptr_t h, FindDataA *data) {
    if (!data) {
        SetLastError(87);
        return 0;
    }
    FindDataW wide;
    return FindNextFileW(h, &wide) && narrow_record(&wide, data);
}

#ifdef _M_IX86
#include "crt_search32.h"
#endif

// FILETIME has DWORD alignment, even in a 64-bit process. Read all three
// values from the same BY_HANDLE_FILE_INFORMATION snapshot.
typedef struct { u32 lo, hi; } FileTicks;
int WIN(GetFileTime, 16)
GetFileTime(uintptr_t handle, FileTicks *creation, FileTicks *access, FileTicks *write) {
    struct {
        u32 attributes;
        FileTicks created, accessed, written;
        u32 volume, size_high, size_low, links, index_high, index_low;
    } info;
    _Static_assert(sizeof(info) == 52, "BY_HANDLE_FILE_INFORMATION layout");
    if (!GetFileInformationByHandle(handle, &info)) {
        SetLastError(6);
        return 0;
    }
    if (creation) *creation = info.created;
    if (access) *access = info.accessed;
    if (write) *write = info.written;
    return 1;
}

int WIN(CompareFileTime, 8) CompareFileTime(const FileTicks *left, const FileTicks *right) {
    if (left->hi != right->hi)
        return left->hi < right->hi ? -1 : 1;
    return (left->lo > right->lo) - (left->lo < right->lo);
}

uintptr_t WIN(FindFirstFileExW, 24)
    FindFirstFileExW(const u16 *name, u32 level, void *data, u32 operation, const void *filter, u32 flags) {
    if (!name || !data || level > 1 || operation > 2 || filter || (flags & ~7u)) {
        SetLastError(87);
        return UINTPTR_MAX;
    }
    if (operation == 2 || (flags & 1)) {
        // The WXE directory cursor supports neither device enumeration
        // nor case-sensitive wildcard matching.
        SetLastError(50);
        return UINTPTR_MAX;
    }
    // Both standard and basic records have an empty alternate filename.
    // The cursor already batches real VFS entries. Directory-only is an
    // advisory hint on file systems without a separate directory filter.
    return FindFirstFileW(name, data);
}

DISPATCH_IMPORT uintptr_t __stdcall GetProcessHeap(void);
DISPATCH_IMPORT void *__stdcall HeapAlloc(uintptr_t, u32, size_t);
DISPATCH_IMPORT int __stdcall HeapFree(uintptr_t, u32, void *);
DISPATCH_IMPORT uintptr_t __stdcall CreateFileW(const u16 *, u32, u32, const void *, u32, u32, uintptr_t);
DISPATCH_IMPORT int __stdcall CloseHandle(uintptr_t);
DISPATCH_IMPORT int __stdcall ReadFile(uintptr_t, void *, u32, u32 *, void *);
DISPATCH_IMPORT int __stdcall WriteFile(uintptr_t, const void *, u32, u32 *, void *);
DISPATCH_IMPORT int __stdcall GetFileSizeEx(uintptr_t, int64_t *);
DISPATCH_IMPORT int __stdcall DeleteFileW(const u16 *);
DISPATCH_IMPORT int __stdcall MoveFileExW(const u16 *, const u16 *, u32);
typedef struct {
    u32 size, attributes, flags, qos;
    const void *security;
    uintptr_t template_file;
} ExtendedFile;
_Static_assert(sizeof(ExtendedFile) == 16 + 2 * sizeof(void *), "CREATEFILE2_EXTENDED_PARAMETERS");
// The same call as CreateFileW: its one number of attributes and flags is
// only split into three here, whose bits do not overlap.
uintptr_t WIN(CreateFile2, 20)
CreateFile2(const u16 *name, u32 access, u32 share, u32 disposition, const ExtendedFile *params) {
    const u32 attributes = 0xffff, flags = 0xfff00000, qos = 0x1f0000;
    if (!name || disposition < 1 || disposition > 5 || (share & ~7u) ||
        (params && (params->size != sizeof(*params) || (params->attributes & ~attributes) ||
                    (params->flags & ~flags) || (params->qos & ~qos)))) {
        SetLastError(87);
        return UINTPTR_MAX;
    }
    if (!params)
        return CreateFileW(name, access, share, NULL, disposition, 0, 0);
    return CreateFileW(name, access, share, params->security, disposition,
                       params->attributes | params->flags | params->qos, params->template_file);
}

#ifdef _WIN64
int WIN(MoveFileW, 8) MoveFileW(const u16 *from, const u16 *to) {
    return MoveFileExW(from, to, 2); // MOVEFILE_COPY_ALLOWED, no replacement
}
#endif
DISPATCH_IMPORT u32 __stdcall GetFileAttributesW(const u16 *);
DISPATCH_IMPORT u32 __stdcall GetFullPathNameW(const u16 *, u32, u16 *, u16 **);
DISPATCH_IMPORT u32 __stdcall GetTempFileNameW(const u16 *, const u16 *, u32, u16 *);
DISPATCH_IMPORT u32 __stdcall GetLastError(void);
extern u16 wxe_uppercase(u16);

enum { PATH_CAP = 4096, BLOCK = 65536 };
DISPATCH_IMPORT u32 __stdcall GetModuleFileNameW(uintptr_t, u16 *, u32);
DISPATCH_IMPORT u32 __stdcall GetEnvironmentVariableW(const u16 *, u16 *, u32);

int WIN(PathFileExistsW, 4) PathFileExistsW(const u16 *path) {
    return path && *path && GetFileAttributesW(path) != UINT32_MAX;
}
int WIN(PathIsDirectoryW, 4) PathIsDirectoryW(const u16 *path) {
    u32 attrs = path && *path ? GetFileAttributesW(path) : UINT32_MAX;
    return attrs != UINT32_MAX && (attrs & 0x10);
}

typedef struct {
    u16 directory[PATH_CAP], candidate[PATH_CAP], full[PATH_CAP];
    const u16 *name, *extension;
    u32 length, suffix;
} SearchBuffer;

static int separator(u16 c) { return c == '\\' || c == '/'; }

static u32 search_candidate(SearchBuffer *s, const u16 *dir, u32 n) {
    if (n >= 2 && dir[0] == '"' && dir[n - 1] == '"') {
        ++dir;
        n -= 2;
    }
    if (n + s->length + s->suffix + (n && !separator(dir[n - 1])) >= PATH_CAP)
        return 0;
    for (u32 i = 0; i < n; ++i)
        s->candidate[i] = dir[i];
    if (n && !separator(dir[n - 1]))
        s->candidate[n++] = '\\';
    for (u32 i = 0; i < s->length; ++i)
        s->candidate[n++] = s->name[i];
    for (u32 i = 0; i < s->suffix; ++i)
        s->candidate[n++] = s->extension[i];
    s->candidate[n] = 0;
    n = GetFullPathNameW(s->candidate, PATH_CAP, s->full, NULL);
    if (!n || n >= PATH_CAP)
        return 0;
    u32 attr = GetFileAttributesW(s->full);
    return attr != UINT32_MAX && !(attr & 16) ? n : 0;
}

static u32 search_list(SearchBuffer *s, const u16 *list) {
    for (u32 i = 0; i < 32768 && list[i];) {
        u32 start = i;
        while (i < 32768 && list[i] && list[i] != ';')
            ++i;
        if (i == 32768)
            return 0;
        if (i != start) {
            u32 found = search_candidate(s, list + start, i - start);
            if (found)
                return found;
        }
        if (list[i])
            ++i;
    }
    return 0;
}

static u32 search_default(SearchBuffer *s) {
    u32 n = GetModuleFileNameW(0, s->directory, PATH_CAP);
    if (n && n < PATH_CAP) {
        while (n && !separator(s->directory[n - 1]))
            --n;
        if (n && (n = search_candidate(s, s->directory, n)))
            return n;
    }
    // Safe search order puts system locations before the current directory.
    n = search_list(s, L"C:\\Windows\\System32;C:\\Windows\\System;C:\\Windows");
    if (n || (n = search_candidate(s, NULL, 0)))
        return n;
    n = GetEnvironmentVariableW(L"PATH", s->directory, PATH_CAP);
    return n && n < PATH_CAP ? search_list(s, s->directory) : 0;
}

u32 WIN(SearchPathW, 24) SearchPathW(const u16 *list, const u16 *name, const u16 *ext,
                                     u32 cap, u16 *out, u16 **part) {
    if (!name || !*name || (cap && !out)) {
        SetLastError(87);
        return 0;
    }
    u32 n = 0, suffix = 0;
    int direct = 0, dotted = 0;
    while (n < PATH_CAP && name[n]) {
        if (separator(name[n]) || name[n] == ':') {
            direct = 1;
            dotted = 0;
        } else if (name[n] == '.') {
            dotted = 1;
        }
        ++n;
    }
    if (!dotted && ext && *ext == '.')
        while (suffix < PATH_CAP && ext[suffix])
            ++suffix;
    if (n + suffix >= PATH_CAP) {
        SetLastError(206);
        return 0;
    }
    uintptr_t heap = GetProcessHeap();
    SearchBuffer *s = HeapAlloc(heap, 0, sizeof(*s));
    if (!s) {
        SetLastError(8);
        return 0;
    }
    s->name = name;
    s->extension = ext;
    s->length = n;
    s->suffix = suffix;
    u32 found = direct ? search_candidate(s, NULL, 0)
                       : list ? search_list(s, list) : search_default(s);
    if (found && found < cap) {
        u32 first = 0;
        for (u32 i = 0; i <= found; ++i) {
            out[i] = s->full[i];
            if (separator(out[i]))
                first = i + 1;
        }
        if (part)
            *part = out + first;
    }
    HeapFree(heap, 0, s);
    if (!found)
        SetLastError(2);
    return found && found >= cap ? found + 1 : found;
}

// The volume mount point is a drive root or a network share, always with a
// trailing backslash. The path itself does not have to exist. A \\?\ prefix
// stays part of the result.
int WIN(GetVolumePathNameW, 12) GetVolumePathNameW(const u16 *path, u16 *out, u32 cap) {
    if (!path || !*path || !out || !cap) {
        SetLastError(87);
        return 0;
    }
    uintptr_t heap = GetProcessHeap();
    u16 *full = HeapAlloc(heap, 0, PATH_CAP * sizeof(u16));
    if (!full) {
        SetLastError(8);
        return 0;
    }
    u32 n = 0, error = 0, root = 0;
    // Prefixed and network paths are complete already.
    if (separator(path[0]) && separator(path[1])) {
        for (; n < PATH_CAP && path[n]; ++n)
            full[n] = path[n] == '/' ? '\\' : path[n];
    } else {
        n = GetFullPathNameW(path, PATH_CAP, full, NULL);
    }
    if (!n || n >= PATH_CAP) {
        error = n ? 206 : 123;
    } else {
        int prefixed = n > 4 && separator(full[0]) && separator(full[1]) && full[2] == '?' && separator(full[3]);
        u32 at = prefixed ? 4 : 0, share = 0;
        if (prefixed && n > 8 && (full[4] | 32) == 'u' && (full[5] | 32) == 'n' &&
            (full[6] | 32) == 'c' && separator(full[7]))
            share = 8;
        else if (!prefixed && n > 2 && separator(full[0]) && separator(full[1]) && full[2] != '.')
            share = 2;
        if (share) {
            u32 host = share;
            while (host < n && !separator(full[host]))
                ++host;
            root = host + 1;
            while (root < n && !separator(full[root]))
                ++root;
            if (host == share || root <= host + 1)
                root = 0;
        } else if (n >= at + 2 && full[at + 1] == ':' && (full[at] | 32) >= 'a' && (full[at] | 32) <= 'z') {
            root = at + 2;
        }
        error = !root ? 123 : root + 2 > cap ? 206 : 0;
    }
    if (!error) {
        for (u32 i = 0; i < root; ++i)
            out[i] = full[i];
        out[root] = '\\';
        out[root + 1] = 0;
    }
    HeapFree(heap, 0, full);
    if (error)
        SetLastError(error);
    return !error;
}

// Drives have no volume names of the form \\?\Volume{GUID}\ here, so there is
// none to tell and none that could be found.
int WIN(GetVolumeNameForVolumeMountPointW, 12)
    GetVolumeNameForVolumeMountPointW(const u16 *root, u16 *out, u32 cap) {
    u32 n = 0;
    while (root && n < PATH_CAP && root[n]) ++n;
    if (out && cap) *out = 0;
    SetLastError(!out || !cap ? 87 : !n || root[n - 1] != '\\' ? 123 : 50);
    return 0;
}
int WIN(GetVolumePathNamesForVolumeNameW, 16)
    GetVolumePathNamesForVolumeNameW(const u16 *volume, u16 *out, u32 cap, u32 *needed) {
    (void)volume;
    if (out && cap) *out = 0;
    if (needed) *needed = 0;
    SetLastError(2);
    return 0;
}

// Volumes have no short names here, and Windows says the same of such volumes.
int WIN(SetFileShortNameW, 8) SetFileShortNameW(uintptr_t file, const u16 *name) {
    SetLastError(!file || file == (uintptr_t)-1 ? 6 : !name ? 87 : 50);
    return 0;
}

// The return value and the file-part offset are measured in ACP bytes.
// Do not modify either caller output for a sizing query or short buffer.
u32 WIN(SearchPathA, 24) SearchPathA(const char *list, const char *name, const char *ext,
                                     u32 cap, char *out, char **part) {
    if (!name || !*name || (cap && !out)) {
        SetLastError(87);
        return 0;
    }
    uintptr_t heap = GetProcessHeap();
    u16 *wide = HeapAlloc(heap, 0, 4 * PATH_CAP * sizeof(u16));
    if (!wide) {
        SetLastError(8);
        return 0;
    }
    u16 *dirs = wide + PATH_CAP, *file = dirs + PATH_CAP, *suffix = file + PATH_CAP;
    u32 result = 0;
    if (MultiByteToWideChar(0, 0, name, -1, file, PATH_CAP) &&
        (!list || MultiByteToWideChar(0, 0, list, -1, dirs, PATH_CAP)) &&
        (!ext || MultiByteToWideChar(0, 0, ext, -1, suffix, PATH_CAP))) {
        u32 n = SearchPathW(list ? dirs : NULL, file, ext ? suffix : NULL, PATH_CAP, wide, NULL);
        if (n && n < PATH_CAP) {
            int bytes = WideCharToMultiByte(0, 0, wide, n + 1, NULL, 0, NULL, NULL);
            if (bytes > 0 && (u32)bytes > cap) result = bytes;
            else if (bytes > 0 && WideCharToMultiByte(0, 0, wide, n + 1, out, bytes, NULL, NULL)) {
                result = bytes - 1;
                if (part) {
                    char *p = out + result;
                    while (p > out && !separator((unsigned char)p[-1])) --p;
                    *part = p;
                }
            }
        }
    }
    u32 error = GetLastError();
    HeapFree(heap, 0, wide);
    if (!result) SetLastError(error == 122 ? 206 : error);
    return result;
}

DISPATCH_IMPORT int __stdcall SetFileTime(uintptr_t, const FileTicks *, const FileTicks *, const FileTicks *);
typedef struct {
    u16 src[PATH_CAP], dst[PATH_CAP], temporary[260];
    unsigned char data[BLOCK];
} CopyBuffer;

static u32 copy_error(void) {
    u32 error = GetLastError();
    return error ? error : 5;
}

typedef u32 (__stdcall *CopyProgress)(int64_t, int64_t, int64_t, int64_t, u32, u32,
                                      uintptr_t, uintptr_t, void *);
typedef struct {
    CopyProgress callback;
    void *context;
    const volatile int *cancel;
} CopyOptions;

static u32 copy_bytes(uintptr_t in, uintptr_t out, unsigned char *data, CopyOptions *options) {
    int64_t remaining;
    if (!GetFileSizeEx(in, &remaining) || remaining < 0)
        return 30; // ERROR_READ_FAULT
    const int64_t size = remaining;
    for (;;) {
        if (options->cancel && *options->cancel)
            return 1235; // ERROR_REQUEST_ABORTED
        if (options->callback) {
            int64_t copied = size - remaining;
            u32 action = options->callback(size, copied, size, copied, 1, copied == 0,
                                           in, out, options->context);
            if (action == 3)
                options->callback = NULL; // PROGRESS_QUIET
            else if (action != 0)
                return 1235;
        }
        if (!remaining)
            break;
        u32 n = remaining > BLOCK ? BLOCK : (u32)remaining, got;
        if (!ReadFile(in, data, n, &got, NULL))
            return copy_error();
        if (!got || got > n)
            return 30;
        for (u32 i = 0; i < got;) {
            u32 written;
            // Setup programs tell a full disk (112) from a broken one.
            if (!WriteFile(out, data + i, got - i, &written, NULL))
                return copy_error();
            if (!written || written > got - i)
                return 29; // ERROR_WRITE_FAULT
            i += written;
        }
        remaining -= got;
    }
    return 0;
}

// Keep the destination intact on failure. Stage beside it so the same WXE
// rename and replacement checks apply even when another caller creates
// the target between the initial attribute query and the final rename.
static u32 copy_regular(const u16 *from, const u16 *to, int exclusive, CopyBuffer *buf, CopyOptions *options) {
    u16 *part = NULL;
    u32 a = GetFullPathNameW(from, PATH_CAP, buf->src, NULL);
    u32 b = GetFullPathNameW(to, PATH_CAP, buf->dst, &part);
    if (a >= PATH_CAP || b >= PATH_CAP)
        return 206;
    if (!a || !b || !part)
        return 123;
    u32 attrs = GetFileAttributesW(from);
    if (attrs == UINT32_MAX)
        return 2;
    if (attrs & 0x10)
        return 5;
    attrs = GetFileAttributesW(to);
    if (attrs != UINT32_MAX && exclusive)
        return 80;
    if (attrs != UINT32_MAX && (attrs & 0x13)) // read-only, hidden or directory
        return 5;
    if (a == b) {
        u32 i = 0;
        while (i < a && wxe_uppercase(buf->src[i]) == wxe_uppercase(buf->dst[i]))
            i++;
        if (i == a)
            return 32; // ERROR_SHARING_VIOLATION
    }
    uintptr_t in = CreateFileW(from, 0x80000000u, 1, NULL, 3, 0, 0);
    if (in == UINTPTR_MAX)
        return copy_error();
    // Do not let the temporary name generator pick the destination itself.
    const u16 *prefix = wxe_uppercase(*part) == 'C' ? L"TMP" : L"CPY";
    *part = 0;
    u32 error = 0;
    if (!GetTempFileNameW(buf->dst, prefix, 0, buf->temporary)) {
        error = copy_error();
        CloseHandle(in);
        return error;
    }
    uintptr_t out = CreateFileW(buf->temporary, 0x40000000u, 0, NULL, 3, 0, 0);
    if (out == UINTPTR_MAX)
        error = copy_error();
    else {
        error = copy_bytes(in, out, buf->data, options);
        // A copy is as old as its source. Updaters compare these times.
        FileTicks written;
        if (!error && GetFileTime(in, NULL, NULL, &written)) SetFileTime(out, NULL, NULL, &written);
        if (!CloseHandle(out) && !error)
            error = copy_error();
    }
    CloseHandle(in);
    if (!error && !MoveFileExW(buf->temporary, to, exclusive ? 0 : 1)) {
        error = copy_error();
        if (error == 183)
            error = 80;
    }
    if (error)
        DeleteFileW(buf->temporary);
    return error;
}

static int copy_with_options(const u16 *from, const u16 *to, int exclusive, CopyOptions options) {
    if (!from || !*from || !to || !*to) {
        SetLastError(87);
        return 0;
    }
    uintptr_t heap = GetProcessHeap();
    CopyBuffer *buf = HeapAlloc(heap, 0, sizeof *buf);
    if (!buf) {
        SetLastError(8);
        return 0;
    }
    u32 error = copy_regular(from, to, exclusive, buf, &options);
    HeapFree(heap, 0, buf);
    if (error)
        SetLastError(error);
    return !error;
}

#ifdef _M_IX86
int WIN(CopyFileA, 12) CopyFileA(const char *from, const char *to, int exclusive) {
    if (!from || !to) {
        SetLastError(87);
        return 0;
    }
    uintptr_t heap = GetProcessHeap();
    u16 *paths = HeapAlloc(heap, 0, 2 * PATH_CAP * sizeof(u16));
    if (!paths) {
        SetLastError(8);
        return 0;
    }
    int ok = MultiByteToWideChar(0, 0, from, -1, paths, PATH_CAP) &&
             MultiByteToWideChar(0, 0, to, -1, paths + PATH_CAP, PATH_CAP) &&
             copy_with_options(paths, paths + PATH_CAP, exclusive, (CopyOptions){0});
    u32 error = GetLastError();
    HeapFree(heap, 0, paths);
    if (!ok)
        SetLastError(error);
    return ok;
}
#endif

int WIN(CopyFileW, 12) CopyFileW(const u16 *from, const u16 *to, int exclusive) {
    return copy_with_options(from, to, exclusive, (CopyOptions){0});
}

int WIN(CopyFileExW, 24) CopyFileExW(const u16 *from, const u16 *to, CopyProgress callback,
                                    void *context, const volatile int *cancel, u32 flags) {
    if (flags & ~1u) {
        SetLastError(50);
        return 0;
    }
    return copy_with_options(from, to, flags & 1, (CopyOptions){callback, context, cancel});
}

DISPATCH_IMPORT u32 __stdcall GetFileAttributesA(const char *);
// WXE's virtual drive does not maintain a second namespace of 8.3 aliases.
// Check the backing object and return its existing name, including for
// in-place calls. The size query includes the NUL, the copied count does not.
static u32 short_path(const void *src, void *dst, u32 cap, int wide) {
    if (!src || (!dst && cap)) {
        SetLastError(87);
        return 0;
    }
    if ((wide ? GetFileAttributesW(src) : GetFileAttributesA(src)) == UINT32_MAX)
        return 0;
    unsigned n = 0;
    while (wide ? ((const u16 *)src)[n] : ((const uint8_t *)src)[n])
        n++;
    if (cap <= n)
        return n + 1;
    unsigned bytes = (n + 1) * (wide ? 2 : 1);
    if (src != dst)
        for (unsigned i = 0; i < bytes; i++)
            ((uint8_t *)dst)[i] = ((const uint8_t *)src)[i];
    return n;
}
u32 WIN(GetShortPathNameA, 12) GetShortPathNameA(const char *src, char *out, u32 cap) {
    return short_path(src, out, cap, 0);
}
u32 WIN(GetShortPathNameW, 12) GetShortPathNameW(const u16 *src, u16 *out, u32 cap) {
    return short_path(src, out, cap, 1);
}

#ifndef _M_IX86
#include "path_cch.h"

// Return a pointer into the caller's string. Relative paths have no root.
long WIN(PathCchSkipRoot, 8) PathCchSkipRoot(const u16 *path, const u16 **end) {
    const long invalid = (long)0x80070057u;
    if (!end) return invalid;
    *end = 0;
    if (!path || !*path) return invalid;
    const u16 *p = path;
    int unc = p[0] == '\\' && p[1] == '\\';
    if (unc && p[2] == '?' && p[3] == '\\') {
        p += 4;
        unc = wxe_uppercase(p[0]) == 'U' && wxe_uppercase(p[1]) == 'N' &&
              wxe_uppercase(p[2]) == 'C' && p[3] == '\\';
        if (unc) p += 4;
    } else if (unc) {
        p += 2;
    }
    if (unc) {
        for (int i = 0; i < 2; ++i) {
            if (!*p || *p == '\\') return invalid;
            while (*p && *p != '\\') {
                if (p - path >= 32767) return invalid;
                ++p;
            }
            if (*p) ++p;
        }
    } else if (*p == '\\' && p == path) {
        ++p;
    } else if (wxe_uppercase(*p) >= 'A' && wxe_uppercase(*p) <= 'Z' && p[1] == ':') {
        p += 2;
        if (*p == '\\') ++p;
    } else {
        return invalid;
    }
    *end = p;
    return 0;
}

// Lexical only. Do not query the filesystem, expand relative paths against
// the current directory or treat forward slashes as Win32 separators.
// `keep_dots` leaves dots at the end of the path alone.
long wxe_canonical_path(u16 *out, size_t capacity, const u16 *in, u16 *path, size_t limit, int keep_dots) {
    if (!out || !capacity || capacity > 32768 || !in)
        return 0x80070057u;
    size_t n = 0, root = 0;
    int unc = in[0] == '\\' && in[1] == '\\';
    if (unc && in[2] == '?' && in[3] == '\\') {
        if (wxe_uppercase(in[4]) == 'U' && wxe_uppercase(in[5]) == 'N' &&
            wxe_uppercase(in[6]) == 'C' && in[7] == '\\')
            in += 8;
        else if (in[4] && in[5] == ':') {
            unc = 0;
            in += 4;
        } else
            in += 2;
    } else if (unc)
        in += 2;
    if (unc) {
        path[n++] = '\\';
        path[n++] = '\\';
        // Protect the server and share from parent traversal.
        for (int i = 0; i < 2; ++i) {
            while (*in && *in != '\\') {
                if (n >= limit - 1) goto too_long;
                path[n++] = *in++;
            }
            if (!*in) break;
            if (n >= limit - 1) goto too_long;
            path[n++] = *in++;
        }
    } else {
        if (*in && in[1] == ':') {
            path[n++] = *in++;
            path[n++] = *in++;
        }
        if (*in == '\\') path[n++] = *in++;
    }
    root = n;
    while (*in) {
        const u16 *part = in;
        while (*in && *in != '\\') ++in;
        size_t len = in - part;
        if (*in) ++in;
        if (!len || (len == 1 && part[0] == '.')) continue;
        if (len == 2 && part[0] == '.' && part[1] == '.') {
            while (n > root && path[n - 1] != '\\') --n;
            if (n > root) --n;
            continue;
        }
        if (len > 256 || n + (n > root) + len >= limit) goto too_long;
        if (n > root) path[n++] = '\\';
        for (size_t i = 0; i < len; ++i) path[n++] = part[i];
    }
    while (!keep_dots && n > root && path[n - 1] == '.' && (n < 2 || path[n - 2] != '*')) --n;
    if (!n || (n == 2 && path[1] == ':')) path[n++] = '\\';
    if (capacity <= n) {
        out[0] = 0;
        return 0x8007007au;
    }
    for (size_t i = 0; i < n; ++i) out[i] = path[i];
    out[n] = 0;
    return 0;
too_long:
    out[0] = 0;
    return 0x800700ceu;
}

long WIN(PathCchCanonicalize, 12) PathCchCanonicalize(u16 *out, size_t capacity, const u16 *in) {
    u16 path[260];
    return wxe_canonical_path(out, capacity, in, path, 260, 0);
}

long WIN(PathCchCombineEx, 20) PathCchCombineEx(u16 *out, size_t cap, const u16 *base,
                                              const u16 *more, u32 flags) {
    // Support default and ALLOW_LONG_PATHS. Both inputs may alias out.
    if (!out || !cap || cap > 32768 || (!base && !more) || (flags & ~1u))
        return 0x80070057u;
    if (!base) base = L"";
    if (!more) more = L"";
    const u16 *root;
    size_t a = 0, b = 0;
    if ((more[0] == '\\' && more[1] == '\\') || (more[0] && more[1] == ':')) {
        base = L"";
    } else if (*more == '\\' && !PathCchSkipRoot(base, &root)) {
        a = root - base;
        ++more;
    }
    if (!a) while (a < 32768 && base[a]) ++a;
    while (b < 32768 && more[b]) ++b;
    int slash = a && b && base[a - 1] != '\\';
    size_t chars = a + slash + b + 1;
    if (chars > 32768) {
        out[0] = 0;
        return 0x800700ceu;
    }
    uintptr_t heap = GetProcessHeap();
    u16 *buf = HeapAlloc(heap, 0, (chars * 2 + 2) * sizeof(u16));
    if (!buf) return 0x8007000eu;
    for (size_t i = 0; i < a; ++i) buf[i] = base[i];
    if (slash) buf[a++] = '\\';
    for (size_t i = 0; i <= b; ++i) buf[a + i] = more[i];
    long result = wxe_canonical_path(out, cap, buf, buf + chars, flags ? 32768 : 260, 0);
    HeapFree(heap, 0, buf);
    return result;
}
#endif

#ifndef _M_IX86
DISPATCH_IMPORT int *_errno(void);

// Win64 MSVCRT's unsuffixed wide search has 64-bit time fields but a
// 32-bit file size. The filename therefore starts four bytes earlier
// than in _wfinddata64_t. Both APIs share the CRT search cursor.
typedef struct {
    u32 attrs;
    int64_t times[3];
    uint64_t size;
    u16 name[260];
} Find64;
typedef struct {
    u32 attrs;
    int64_t times[3];
    u32 size;
    u16 name[260];
} LegacyFind;
_Static_assert(offsetof(Find64, name) == 40 && offsetof(LegacyFind, name) == 36,
               "Win64 CRT search records");
DISPATCH_IMPORT intptr_t _wfindfirst64(const u16 *, Find64 *);
DISPATCH_IMPORT int _wfindnext64(intptr_t, Find64 *);

static void pack_legacy(LegacyFind *out, const Find64 *record) {
    out->attrs = record->attrs;
    __builtin_memcpy(out->times, record->times, sizeof out->times);
    out->size = (u32)record->size;
    __builtin_memcpy(out->name, record->name, sizeof out->name);
}
__declspec(dllexport) intptr_t _wfindfirst(const u16 *pattern, LegacyFind *out) {
    if (!pattern || !out) { *_errno() = 22; return -1; }
    Find64 record;
    intptr_t h = _wfindfirst64(pattern, &record);
    if (h == -1) *_errno() = 2;
    else pack_legacy(out, &record);
    return h;
}
__declspec(dllexport) int _wfindnext(intptr_t h, LegacyFind *out) {
    if (!out || h == -1) { *_errno() = 22; return -1; }
    Find64 record;
    if (_wfindnext64(h, &record)) return -1;
    pack_legacy(out, &record);
    return 0;
}

#endif

int WIN(MoveFileExA, 12) MoveFileExA(const char *from, const char *to, u32 flags) {
    if (!from) {
        SetLastError(87);
        return 0;
    }
    u16 *paths = HeapAlloc(GetProcessHeap(), 0, 2 * PATH_CAP * sizeof(u16));
    if (!paths) {
        SetLastError(8);
        return 0;
    }
    u16 *dest = to ? paths + PATH_CAP : NULL;
    int ok = MultiByteToWideChar(0, 0, from, -1, paths, PATH_CAP) &&
             (!to || MultiByteToWideChar(0, 0, to, -1, dest, PATH_CAP)) &&
             MoveFileExW(paths, dest, flags);
    u32 error = GetLastError();
    HeapFree(GetProcessHeap(), 0, paths);
    SetLastError(error);
    return ok;
}

#ifdef _M_IX86
int WIN(MoveFileA, 8) MoveFileA(const char *from, const char *to) {
    return MoveFileExA(from, to, 2); // MOVEFILE_COPY_ALLOWED, no replacement
}
#endif

// WXE currently exposes rename within one volume. The progress callback
// describes data copied between volumes. A rename transfers no data and
// must not generate a fabricated copy event or fall back on access errors.
int WIN(MoveFileWithProgressW, 20)
MoveFileWithProgressW(const u16 *from, const u16 *to, CopyProgress progress, void *data, u32 flags) {
    (void)progress;
    (void)data;
    return MoveFileExW(from, to, flags);
}
int WIN(MoveFileWithProgressA, 20)
MoveFileWithProgressA(const char *from, const char *to, CopyProgress progress, void *data, u32 flags) {
    (void)progress;
    (void)data;
    return MoveFileExA(from, to, flags);
}

DISPATCH_IMPORT int *_errno(void);
__declspec(dllexport) int remove(const char *path) {
    u16 name[1024];
    if (!path || !MultiByteToWideChar(0, 0, path, -1, name, 1024)) {
        *_errno() = 22;
        return -1;
    }
    if (DeleteFileW(name)) return 0;
    u32 error = GetLastError();
    *_errno() = error == 2 || error == 3 ? 2 : error == 87 ? 22 : 13;
    return -1;
}

// WXE currently maps only C: (dos_path_to_native). Keep its NT name
// consistent with device_path() in process.c. The last NUL is implicit.
static const u16 volume_device[] = L"\\Device\\HarddiskVolume1\0";
u32 WIN(QueryDosDeviceW, 12) QueryDosDeviceW(const u16 *name, u16 *out, u32 cap) {
    static const u16 aliases[] = L"C:\0";
    if ((name && ((name[0] != 'C' && name[0] != 'c') || name[1] != ':' || name[2])) ||
        !(GetLogicalDrives() & 4)) {
        SetLastError(2);
        return 0;
    }
    const u16 *src = name ? volume_device : aliases;
    u32 count = (name ? sizeof volume_device : sizeof aliases) / sizeof *src;
    if (!out || cap < count) {
        SetLastError(cap < count ? 122 : 87);
        return 0;
    }
    for (u32 i = 0; i < count; ++i)
        out[i] = src[i];
    return count;
}
u32 WIN(QueryDosDeviceA, 12) QueryDosDeviceA(const char *name, char *out, u32 cap) {
    u16 wide[16], result[64];
    if (name && !MultiByteToWideChar(0, 0, name, -1, wide, 16)) {
        SetLastError(2); // longer than any name of a drive
        return 0;
    }
    u32 count = QueryDosDeviceW(name ? wide : NULL, result, 64);
    if (!count) return 0;
    if (!out || cap < count) {
        SetLastError(cap < count ? 122 : 87);
        return 0;
    }
    for (u32 i = 0; i < count; ++i)
        out[i] = (char)result[i]; // ASCII
    return count;
}

// The device path of the image mapped at an address. A cut name fills the
// buffer and reports its size, so callers retry with a larger one.
typedef struct {
    uintptr_t base, allocation;
    u32 initial;
    size_t size;
    u32 state, protect, type;
} MappedRegion;
_Static_assert(sizeof(MappedRegion) == (sizeof(uintptr_t) == 8 ? 48 : 28), "MEMORY_BASIC_INFORMATION ABI");
u32 WIN(K32GetMappedFileNameW, 16)
    K32GetMappedFileNameW(uintptr_t process, const void *address, u16 *out, u32 cap) {
    enum { IMAGE = 0x1000000, PATH = 1024 };
    MappedRegion region;
    if (process != UINTPTR_MAX) {
        SetLastError(6);
        return 0;
    }
    if (!out || !cap) {
        SetLastError(!out ? 87 : 122);
        return 0;
    }
    if (VirtualQuery(address, (void *)&region, sizeof region) != sizeof region || region.type != IMAGE) {
        // Views of data files do not keep their name yet.
        SetLastError(487);
        return 0;
    }
    u16 *path = malloc(PATH * sizeof *path);
    if (!path) {
        SetLastError(8);
        return 0;
    }
    static const u16 outside[] = L"\\Device\\AnyOSRoot";
    u32 n = GetModuleFileNameW(region.allocation, path, PATH), count = 0;
    if (n && n < PATH) {
        int drive = path[0] != '/' && path[1] == ':';
        const u16 *prefix = drive ? volume_device : outside;
        while (*prefix && count < cap)
            out[count++] = *prefix++;
        for (u32 i = drive ? 2 : 0; !*prefix && i < n && count < cap; ++i)
            out[count++] = path[i] == '/' ? '\\' : path[i];
        if (count < cap)
            out[count] = 0;
        else {
            out[cap - 1] = 0;
            SetLastError(122);
        }
    } else
        SetLastError(487);
    free(path);
    return count;
}

#ifdef _M_IX86
#include "shell_files.h"
#endif
