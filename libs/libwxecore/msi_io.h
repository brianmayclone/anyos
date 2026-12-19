// SPDX-License-Identifier: MIT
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

static int read_bytes(unsigned fd, void *target, unsigned size) {
    Byte *p = target;
    while (size) {
        unsigned n = 0;
        if (!ReadFile(fd, p, size, &n, NULL) || !n || n > size)
            return 0;
        p += n;
        size -= n;
    }
    return 1;
}
