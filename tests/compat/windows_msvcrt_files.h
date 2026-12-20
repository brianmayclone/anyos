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
    int (*fd)(void *) = GetProcAddress(crt, "_fileno");
    int64_t (*tell)(int) = GetProcAddress(crt, "_telli64");
    int (*get)(void *) = GetProcAddress(crt, "getc");
    int (*push)(int, void *) = GetProcAddress(crt, "ungetc");
    if (!temp || !create || !remove || !open || !wide_open || !close || !flush || !write ||
        !read || !getpos || !setpos || !fd || !tell || !get || !push)
        ExitProcess(2801);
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
        push('C', s) != 'C' || get(s) != 'C' || close(s) || !remove(path))
        ExitProcess(2805);
}
