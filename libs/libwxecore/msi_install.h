// SPDX-License-Identifier: MIT
// The transaction worker accepts only package bytes or a validated product
// code. Never pass a path, an executable or a native command line to it.
IMPORT unsigned WxeMsiStart(unsigned, unsigned);
IMPORT unsigned WxePipe(unsigned *, unsigned);
IMPORT int WriteFile(uintptr_t, const void *, unsigned, unsigned *, void *);

static int send_bytes(unsigned fd, const Byte *p, unsigned size) {
    while (size) {
        unsigned n = 0;
        if (!WriteFile(fd, p, size, &n, NULL) || !n || n > size)
            return 0;
        p += n;
        size -= n;
    }
    return 1;
}

static unsigned transact(unsigned action, const Byte *data, unsigned size) {
    unsigned in[2], out[2], header[2] = {action, size};
    if (WxePipe(in, 0x10))
        return 1601;
    if (WxePipe(out, 0x10)) {
        CloseHandle(in[0]);
        CloseHandle(in[1]);
        return 1601;
    }
    unsigned tid = WxeMsiStart(in[0], out[1]);
    CloseHandle(in[0]);
    CloseHandle(out[1]);
    int ok = tid && send_bytes(in[1], (const Byte *)header, sizeof(header)) &&
             send_bytes(in[1], data, size);
    CloseHandle(in[1]);
    unsigned status = 1601, n = 0;
    if (!ok || !ReadFile(out[0], &status, sizeof(status), &n, NULL) || n != sizeof(status))
        status = 1601;
    CloseHandle(out[0]);
    return status;
}

unsigned API MsiInstallProductW(const Unit *file, const Unit *properties) {
    if (!file || !*file)
        return INVALID;
    if (properties && *properties)
        return 1639;
    uintptr_t f = CreateFileW(file, 0x80000000u, 1, NULL, 3, 0, 0);
    if (f == UINTPTR_MAX)
        return 1619;
    uint64_t size;
    unsigned status = 1620;
    if (GetFileSizeEx(f, &size) && size >= 512 && size <= 6 * LIMIT) {
        Byte *data = allocate((unsigned)size);
        if (!data)
            status = NO_MEMORY;
        unsigned got = 0;
        while (data && got < size) {
            unsigned n = 0;
            if (!ReadFile(f, data + got, (unsigned)size - got, &n, NULL) || !n || n > size - got)
                break;
            got += n;
        }
        if (got == size)
            status = transact(1, data, got);
        discard(data);
    }
    CloseHandle(f);
    return status;
}

unsigned API MsiConfigureProductExW(const Unit *code, int level, int state,
                                    const Unit *properties) {
    if (!guid(code))
        return INVALID;
    if (level < 0 || level > 32767)
        return INVALID;
    if (state != STATE_ABSENT)
        return NOT_SUPPORTED;
    if (properties && *properties && compare(properties, L"REMOVE=ALL"))
        return 1639;
    Byte guid_bytes[38];
    for (unsigned i = 0; i < 38; ++i)
        guid_bytes[i] = (Byte)code[i];
    return transact(2, guid_bytes, sizeof(guid_bytes));
}
