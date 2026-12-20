// SPDX-License-Identifier: MIT
// MinGW applications mix the legacy FILE API with descriptor-level reads.
IMPORT uintptr_t LoadLibraryA(const char *);
static void test_msvcrt_files(void) {
    uintptr_t crt = LoadLibraryA("msvcrt.dll"), k = GetModuleHandleA("kernel32.dll");
    unsigned (*temp)(unsigned, char *) = GetProcAddress(k, "GetTempPathA");
    unsigned (*create)(const char *, const char *, unsigned, char *) = GetProcAddress(k, "GetTempFileNameA");
    int (*remove)(const Unit *) = GetProcAddress(k, "DeleteFileW");
    void *(*open)(const char *, const char *) = GetProcAddress(crt, "fopen");
    void *(*wide_open)(const Unit *, const Unit *) = GetProcAddress(crt, "_wfopen");
    int (*close)(void *) = GetProcAddress(crt, "fclose");
    int (*flush)(void *) = GetProcAddress(crt, "fflush");
    size_t (*write)(const void *, size_t, size_t, void *) = GetProcAddress(crt, "fwrite");
    size_t (*read)(void *, size_t, size_t, void *) = GetProcAddress(crt, "fread");
    int (*getpos)(void *, int64_t *) = GetProcAddress(crt, "fgetpos");
    int (*setpos)(void *, const int64_t *) = GetProcAddress(crt, "fsetpos");
    uintptr_t stdio = LoadLibraryA("api-ms-win-crt-stdio-l1-1-0.dll");
    int (*save_pos)(void *, int64_t *) = GetProcAddress(stdio, "fgetpos");
    int (*restore_pos)(void *, const int64_t *) = GetProcAddress(stdio, "fsetpos");
    if (!save_pos || !restore_pos) ExitProcess(2821);
    int (*fd)(void *) = GetProcAddress(crt, "_fileno");
    int64_t (*tell)(int) = GetProcAddress(crt, "_telli64");
    int (*get)(void *) = GetProcAddress(crt, "getc");
    int (*push)(int, void *) = GetProcAddress(crt, "ungetc");
    if (!temp || !create || !remove || !open || !wide_open || !close || !flush || !write ||
        !read || !getpos || !setpos || !fd || !tell || !get || !push)
        ExitProcess(2801);
    char *(*resolve)(char *, const char *, size_t) = GetProcAddress(crt, "_fullpath");
    void (*release)(void *) = GetProcAddress(crt, "free");
    char full[260];
    static const char expected[] = "C:\\fonts\\a.ttf";
    if (!resolve || !release || resolve(full, "C:\\bin\\..\\fonts\\a.ttf", sizeof full) != full)
        ExitProcess(2806);
    for (unsigned i = 0; i < sizeof expected; ++i)
        if (full[i] != expected[i]) ExitProcess(2807);
    if (resolve(full, expected, sizeof expected - 1) || resolve(full, expected, sizeof expected) != full)
        ExitProcess(2808);
    char *cwd = resolve(NULL, ".\\child\\..", 0);
    if (!cwd || !cwd[0] || cwd[1] != ':' || cwd[2] != '\\')
        ExitProcess(2809);
    release(cwd);
    char dir[260], name[260], data[4];
    Unit path[260];
    unsigned n = temp(sizeof dir, dir);
    if (!n || n >= sizeof dir || !create(dir, "CRT", 0, name))
        ExitProcess(2802);
    for (unsigned i = 0; i < 260; ++i)
        if (!(path[i] = (unsigned char)name[i])) break;
    void *s = open(name, "wt");
    int64_t pos;
    if (!s || write("A\n", 1, 2, s) != 2 || flush(s) || getpos(s, &pos) || pos != 3 ||
        tell(fd(s)) != pos || close(s))
        ExitProcess(2803);
    s = open(name, "ab");
    if (!s || write("B", 1, 1, s) != 1 || close(s))
        ExitProcess(2804);
    s = wide_open(path, (const Unit *)L"rb");
    if (!s || read(data, 2, 2, s) != 2 || data[0] != 'A' || data[1] != '\r' ||
        data[2] != '\n' || data[3] != 'B' || setpos(s, &pos) || get(s) != 'B' ||
        push('C', s) != 'C' || get(s) != 'C')
        ExitProcess(2805);
    int64_t end;
    if (save_pos(s, &end) || end != 4 || restore_pos(s, &pos) || get(s) != 'B' || close(s))
        ExitProcess(2822);
    void *(*shared)(const char *, const char *, int) = GetProcAddress(stdio, "_fsopen");
    void *(*legacy)(const char *, const char *, int) = GetProcAddress(crt, "_fsopen");
    if (!shared || !legacy || shared(name, "rb", 123) || shared(NULL, "rb", 0x40))
        ExitProcess(2823);
    s = shared(name, "rb", 0x10);
    if (!s || get(s) != 'A' || open(name, "rb") || close(s))
        ExitProcess(2824);
    s = legacy(name, "rb", 0x20);
    if (!s || open(name, "wb") || get(s) != 'A' || close(s))
        ExitProcess(2825);
    int (*sopen)(const char *, int, int, ...) = GetProcAddress(crt, "_sopen");
    int (*duplicate)(int) = GetProcAddress(crt, "_dup");
    int (*raw_close)(int) = GetProcAddress(crt, "_close");
    int (*raw_read)(int, void *, unsigned) = GetProcAddress(crt, "_read");
    if (!sopen || !duplicate || !raw_close || !raw_read || sopen(name, 0x8000, 0) != -1)
        ExitProcess(2820);
    int src = sopen(name, 0x8000, 0x40);
    int copy = duplicate(src);
    if (src < 3 || copy < 3 || copy == src || raw_read(src, data, 1) != 1 || data[0] != 'A' ||
        raw_close(src) || raw_read(copy, data, 1) != 1 || data[0] != '\r' || raw_close(copy))
        ExitProcess(2821);
    int (*move)(const char *, const char *, unsigned) = GetProcAddress(k, "MoveFileExA");
    int (*unlink_file)(const char *) = GetProcAddress(crt, "remove");
    char target[260];
    if (!move || !unlink_file || !create(dir, "OLD", 0, target) ||
        move(name, target, 0) || GetLastError() != 183 || !move(name, target, 9) ||
        remove(path))
        ExitProcess(2816);
    s = open(target, "rb");
    if (!s || get(s) != 'A' || close(s) || unlink_file(target) || !unlink_file(target))
        ExitProcess(2817);
    Unit *(*wide_path)(Unit *, const Unit *, size_t) = GetProcAddress(crt, "_wfullpath");
    Unit *(*wide_cwd)(Unit *, int) = GetProcAddress(crt, "_wgetcwd");
    int (*mkdir)(const Unit *) = GetProcAddress(crt, "_wmkdir");
    int (*rmdir)(const Unit *) = GetProcAddress(k, "RemoveDirectoryW");
    Unit resolved[260];
    if (!wide_path || !wide_cwd || !mkdir || !rmdir || wide_path(resolved, L"C:\\bin\\..", 3) ||
        wide_path(resolved, L"C:\\bin\\..", 4) != resolved ||
        resolved[0] != 'C' || resolved[1] != ':' || resolved[2] != '\\' || resolved[3])
        ExitProcess(2818);
    Unit *current = wide_cwd(NULL, 0);
    if (!current || !current[0] || current[1] != ':' || current[2] != '\\' ||
        mkdir(path) || !mkdir(path) || !rmdir(path))
        ExitProcess(2819);
    release(current);
    int (*create_wide)(const Unit *) = GetProcAddress(LoadLibraryA("ucrtbase.dll"), "_wmkdir");
    int (*api_create)(const Unit *) =
        GetProcAddress(LoadLibraryA("api-ms-win-crt-filesystem-l1-1-0.dll"), "_wmkdir");
    if (!create_wide || !api_create || api_create(path) || create_wide(path) != -1 || !rmdir(path))
        ExitProcess(2822);
}
