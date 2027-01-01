// SPDX-License-Identifier: MIT
// ShellExecute on a document or folder. The command that a Windows program
// registered for the extension comes first. Everything else opens as from the
// Finder, which also asks for a program if there is none. Included by children.c.
#pragma once
extern int wxe_open_command(const u16 *path, u16 *out, u32 capacity); // file_info.c
void *malloc(size_t);
DISPATCH_IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);
u32 __stdcall GetFileAttributesW(const u16 *);
u32 __stdcall GetFullPathNameW(const u16 *, u32, u16 *, u16 **);
enum { DOCUMENT_PATH = 1024, COMMAND_LINE = 2048 };

static u32 put_text(u16 *out, u32 at, const u16 *text) {
    while (*text && at + 1 < COMMAND_LINE) out[at++] = *text++;
    out[at] = 0;
    return at;
}
// "C:\Editor\editor.exe" "%1": %1, %L and %V are the path. %* and other
// numbers are arguments, which a document does not have.
static u32 fill_command(const u16 *command, const u16 *path, u16 *out) {
    u32 n = 0;
    int named = 0;
    for (const u16 *p = command; *p && n + 1 < COMMAND_LINE; ++p) {
        if (*p != '%' || !p[1]) {
            out[n++] = *p;
            continue;
        }
        const u32 c = *++p | 32u;
        if (*p == '1' || c == 'l' || c == 'v') n = put_text(out, n, path), named = 1;
        else if (*p == '%') out[n++] = '%';
        else if (*p != '*' && (*p < '0' || *p > '9')) out[n++] = '%', --p;
    }
    out[n] = 0;
    if (!named) n = put_text(out, n, L" \""), n = put_text(out, n, path), n = put_text(out, n, L"\"");
    return n;
}

// A relative name counts from the folder of the call first. If something is
// there, its full path goes to `out` and the length is the result, otherwise 0.
typedef union { u16 wide[512]; char narrow[1024]; } ShellName;
u32 __stdcall GetFileAttributesA(const char *);
u32 __stdcall GetFullPathNameA(const char *, u32, char *, char **);
static __attribute__((noinline)) u32 in_folder(const void *file, const void *dir, int wide, ShellName *out) {
    ShellName joined;
    const u32 room = wide ? 512 : 1024;
    const u32 first = unit(file, 0, wide), second = first ? unit(file, 1, wide) : 0;
    if (!dir || !unit(dir, 0, wide) || first == '\\' || first == '/' || second == ':') return 0;
    u32 n = 0;
    for (const void *part = dir; ; part = file) {
        for (u32 i = 0, c; (c = unit(part, i, wide)); ++i) {
            if (n + 2 >= room) return 0;
            if (wide) joined.wide[n++] = (u16)c;
            else joined.narrow[n++] = (char)c;
        }
        if (part == file) break;
        if (wide) joined.wide[n++] = '\\';
        else joined.narrow[n++] = '\\';
    }
    if (wide) joined.wide[n] = 0;
    else joined.narrow[n] = 0;
    if ((wide ? GetFileAttributesW(joined.wide) : GetFileAttributesA(joined.narrow)) == UINT32_MAX) return 0;
    n = wide ? GetFullPathNameW(joined.wide, room, out->wide, NULL) : GetFullPathNameA(joined.narrow, room, out->narrow, NULL);
    return n < room ? n : 0;
}

static int open_document(ShellInfo *info, const void *file, const void *dir, int wide) {
    typedef struct { u16 name[DOCUMENT_PATH], path[DOCUMENT_PATH], command[COMMAND_LINE], line[COMMAND_LINE]; } Work;
    Work *w = malloc(sizeof *w);
    if (!w) return shell_error(info, 8, 8);
    u32 n = 0;
    // A relative name counts from the folder of the call.
    const u32 first = unit(file, 0, wide), second = first ? unit(file, 1, wide) : 0;
    if (dir && first != '\\' && first != '/' && second != ':') {
        while (unit(dir, n, wide) && n + 2 < DOCUMENT_PATH) ++n;
        if (wide) for (u32 i = 0; i < n; ++i) w->name[i] = (u16)unit(dir, i, 1);
        else n = (u32)MultiByteToWideChar(0, 0, dir, (int)n, w->name, DOCUMENT_PATH - 1);
        if (n) w->name[n++] = '\\';
    }
    if (wide) {
        u32 i = 0;
        for (; unit(file, i, 1) && n + 1 < DOCUMENT_PATH; ++i) w->name[n++] = (u16)unit(file, i, 1);
        w->name[unit(file, i, 1) ? 0 : n] = 0;
    } else if (!MultiByteToWideChar(0, 0, file, -1, w->name + n, (int)(DOCUMENT_PATH - n))) {
        w->name[0] = 0;
    }
    const u32 length = GetFullPathNameW(w->name, DOCUMENT_PATH, w->path, NULL);
    const u32 attributes = length && length < DOCUMENT_PATH ? GetFileAttributesW(w->path) : UINT32_MAX;
    int ok = 0;
    if (attributes == UINT32_MAX) {
        const u32 error = GetLastError();
        ok = shell_error(info, error == 3 ? 3 : 2, error == 3 ? 3 : 2);
    } else {
        const int batch = !(attributes & 16) && batch_file(w->path, 1);
        if (batch) put_text(w->command, 0, L"\"%1\"");
        if (batch || (!(attributes & 16) && wxe_open_command(w->path, w->command, COMMAND_LINE))) {
            u32 end = fill_command(w->command, w->path, w->line);
            // Only a batch file takes the parameters of the call.
            if (batch && info->parameters && end + 2 < COMMAND_LINE) {
                w->line[end++] = ' ';
                for (u32 i = 0, c; end + 1 < COMMAND_LINE && (c = unit(info->parameters, i, wide)); ++i) w->line[end++] = (u16)c;
                w->line[end] = 0;
            }
            Startup startup = {.size = sizeof startup, .flags = 1, .show = (u16)info->show};
            Result child;
            ok = CreateProcessW(NULL, w->line, NULL, NULL, 0, 0, NULL, NULL, &startup, &child);
            if (ok) {
                dispatch_close(child.thread);
                if (info->mask & 0x40) info->process = child.process;
                else dispatch_close(child.process);
            }
        }
        // No process belongs to a document that another program opened.
        if (!ok) ok = WxeOpenPage(w->path, 1) != 0;
        if (ok) info->instance = 33;
        else shell_error(info, 1155, 31);
    }
    free(w);
    return ok;
}
