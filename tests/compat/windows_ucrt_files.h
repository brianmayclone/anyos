// Cross-check a wide UCRT stream against independently opened Win32 handles.
CRT void *_wfsopen(const uint16_t *, const uint16_t *, int);
CRT void *_wfopen(const uint16_t *, const uint16_t *);
CRT int fclose(void *);
CRT int feof(void *);
CRT int ferror(void *);
CRT void clearerr(void *);
CRT int fflush(void *);
CRT int _fileno(void *);
CRT int fseek(void *, long, int);
CRT int _fseeki64(void *, int64_t, int);
CRT int64_t _ftelli64(void *);
CRT long ftell(void *);
CRT u32 fread(void *, u32, u32, void *);
CRT u32 fwrite(const void *, u32, u32, void *);

static int shared_stream_test(void) {
    uint16_t dir[260], path[260];
    char data[20];
    if (!GetTempPathW(260, dir) || !GetTempFileNameW(dir, L"UCR", 0, path))
        return 121;
    if (_wfsopen(path, L"wb", 123) || *_errno() != 22 || _wfopen(path, L"wbx") || *_errno() != 17)
        return 122;
    void *s = _wfsopen(path, L"w+bN", 0x20);
    if (!s || _fileno(s) < 3 || fwrite("abcde", 1, 5, s) != 5 || fflush(s) || _ftelli64(s) != 5)
        return 123;
    if (_wfopen(path, L"wb") || *_errno() != 13 || DeleteFileW(path) || GetLastError() != 32 ||
        CreateFileW(path, 0x80000000u, 1, 0, 3, 0, 0) != UINT32_MAX || GetLastError() != 32)
        return 124;
    u32 h = CreateFileW(path, 0x80000000u, 3, 0, 3, 0, 0);
    if (h == UINT32_MAX || !CloseHandle(h) || _fseeki64(s, -5, 1) || fread(data, 2, 3, s) != 2 ||
        !feof(s) || ferror(s) || data[4] != 'e' || ftell(s) != 5 || fseek(s, 0, 0) || feof(s) ||
        fread(data, 1, 3, s) != 3 || data[0] != 'a' || fclose(s))
        return 125;
    s = _wfsopen(path, L"ab", 0x10);
    if (!s || _wfopen(path, L"rb") || *_errno() != 13 || fseek(s, 0, 0) ||
        fwrite("!", 1, 1, s) != 1 || ftell(s) != 6 || fread(data, 1, 1, s) || !ferror(s))
        return 126;
    clearerr(s);
    if (ferror(s) || fclose(s))
        return 127;
    s = _wfopen(path, L"wt");
    if (!s || fwrite("a\nb\rX\032z", 1, 7, s) != 7 || ftell(s) != 8 || fclose(s))
        return 128;
    s = _wfopen(path, L"rt");
    if (!s || fread(data, 1, 2, s) != 2 || data[1] != '\n' || ftell(s) != 3 ||
        fread(data, 1, 2, s) != 2 || data[1] != '\r' || fread(data, 1, 5, s) != 1 ||
        data[0] != 'X' || !feof(s) || fclose(s) || !DeleteFileW(path))
        return 129;
    return 0;
}
