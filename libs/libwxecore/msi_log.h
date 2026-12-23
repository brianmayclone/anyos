// SPDX-License-Identifier: MIT
// The log a setup program asks for. The transaction worker reports a result
// only, so the log holds the beginning and the end of every operation.
IMPORT int WriteFile(uintptr_t, const void *, unsigned, unsigned *, void *);
IMPORT unsigned GetFullPathNameW(const Unit *, unsigned, Unit *, Unit **);
static struct {
    unsigned char lock;
    Unit path[512];
} install_log;

static uintptr_t open_log(const Unit *path, int append) {
    // OPEN_ALWAYS keeps an earlier log, CREATE_ALWAYS starts a new one.
    uintptr_t file = CreateFileW(path, 0x40000000u, 1, NULL, append ? 4 : 2, 0x80, 0);
    uint64_t size = 0;
    if (file == UINTPTR_MAX)
        return file;
    unsigned done;
    static const Unit mark = 0xfeff;
    if (!GetFileSizeEx(file, &size) || !SetFilePointerEx(file, 0, NULL, 2) ||
        (!size && !WriteFile(file, &mark, sizeof mark, &done, NULL))) {
        CloseHandle(file);
        return UINTPTR_MAX;
    }
    return file;
}

unsigned API MsiEnableLogW(unsigned mode, const Unit *path, unsigned attributes) {
    enum { APPEND = 1, LOG_FAILURE = 1622 };
    Unit full[512];
    if (path && !*path)
        return INVALID;
    if (path) {
        // Every kind of message is accepted, the two lines are always written.
        (void)mode;
        unsigned n = GetFullPathNameW(path, 512, full, NULL);
        uintptr_t file = n && n < 512 ? open_log(full, attributes & APPEND) : UINTPTR_MAX;
        if (file == UINTPTR_MAX)
            return LOG_FAILURE;
        CloseHandle(file);
    } else
        full[0] = 0;
    while (__atomic_test_and_set(&install_log.lock, __ATOMIC_ACQUIRE))
        __builtin_ia32_pause();
    unsigned i = 0;
    do install_log.path[i] = full[i];
    while (full[i++]);
    __atomic_clear(&install_log.lock, __ATOMIC_RELEASE);
    return 0;
}

static unsigned log_text(Unit *line, unsigned n, const Unit *text) {
    while (*text && n < 700)
        line[n++] = *text++;
    return n;
}
// The outcome of the operation never depends on the log.
static void log_operation(int remove, const Unit *package, const unsigned *status) {
    Unit path[512], line[720], digits[11];
    while (__atomic_test_and_set(&install_log.lock, __ATOMIC_ACQUIRE))
        __builtin_ia32_pause();
    unsigned i = 0;
    do path[i] = install_log.path[i];
    while (path[i++]);
    __atomic_clear(&install_log.lock, __ATOMIC_RELEASE);
    if (!path[0])
        return;
    unsigned n = log_text(line, 0, remove ? L"Removal" : L"Installation");
    if (status) {
        n = log_text(line, n, L" completed, error status: ");
        unsigned value = *status, at = 10;
        digits[10] = 0;
        do digits[--at] = '0' + value % 10;
        while (value /= 10);
        n = log_text(line, n, digits + at);
    } else {
        n = log_text(line, n, L" started: ");
        n = log_text(line, n, package ? package : L"registered product");
    }
    n = log_text(line, n, L"\r\n");
    uintptr_t file = open_log(path, 1);
    if (file == UINTPTR_MAX)
        return;
    unsigned done;
    WriteFile(file, line, n * sizeof(Unit), &done, NULL);
    CloseHandle(file);
}
