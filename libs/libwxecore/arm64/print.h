// SPDX-License-Identifier: MIT
// One page per EMF. Keep all records in memory until EndDoc succeeds
// in creating every output file. No spooler, physical printer or implicit path.
extern Handle CreateEnhMetaFileW(Handle, const uint16_t *, const Rect *, const uint16_t *);
extern Handle CloseEnhMetaFile(Handle);
extern int DeleteEnhMetaFile(Handle);
extern unsigned GetEnhMetaFileBits(Handle, unsigned, uint8_t *);
extern int WriteFile(Handle, const void *, unsigned, unsigned *, void *);
extern int DeleteFileW(const uint16_t *);

typedef struct {
    int size;
    const uint16_t *title, *output, *datatype;
    unsigned flags;
} PrintInfo;
enum { PRINT_PAGES = 64 };
typedef struct {
    Handle dc, recording, pages[PRINT_PAGES];
    unsigned count;
    uint16_t output[260];
} PrintJob;
static PrintJob printers[DCS];

static PrintJob *printer(Handle dc) {
    PrintJob *p = &printers[dc % DCS];
    return dc && p->dc == dc ? p : 0;
}

Handle CreateDCW(const uint16_t *driver, const uint16_t *device,
                 const uint16_t *output, const void *mode) {
    if (!driver || !display_name_is(driver, 1, "WINSPOOL"))
        return ScreenCreateDCW(driver, device, output, mode);
    if (!device || !display_name_is(device, 1, "ANYOS EMF") || output || mode) return 0;
    Handle dc = CreateCompatibleDC(0);
    if (dc) printers[dc % DCS].dc = dc;
    return dc;
}

int GetDeviceCaps(Handle dc, int index) {
    if (printer(dc)) {
        switch (index) {
        case 2: return 2; // DT_RASPRINTER
        case 4: return 210;
        case 6: return 297;
        case 8: case 110: return 794;
        case 10: case 111: return 1123;
        case 88: case 90: return 96;
        case 112: case 113: return 0;
        }
    }
    return ScreenGetDeviceCaps(dc, index);
}

int StartDocW(Handle dc, const PrintInfo *info) {
    PrintJob *p = printer(dc);
    if (!p || p->output[0] || !info || info->size < (int)sizeof *info ||
        !info->output || !*info->output || info->datatype || info->flags) return -1;
    unsigned n = 0;
    while (n < 260 && info->output[n]) ++n;
    if (n == 260) return -1;
    for (unsigned i = 0; i <= n; ++i) p->output[i] = info->output[i];
    return 1;
}

int StartPage(Handle dc) {
    PrintJob *p = printer(dc);
    if (!p || !p->output[0] || p->recording || p->count == PRINT_PAGES) return -1;
    Rect page = {0, 0, 21000, 29700};
    p->recording = CreateEnhMetaFileW(dc, 0, &page, 0);
    if (!p->recording) return -1;
    // Keep the caller's HDC and selections. Only one DC owns the recorder.
    Context *source = context(p->recording);
    context(dc)->recorder = source->recorder;
    source->recorder = 0;
    return 1;
}

int AbortDoc(Handle dc) {
    PrintJob *p = printer(dc);
    if (!p || !p->output[0]) return -1;
    if (p->recording) {
        Context *d = context(dc);
        if (d->recorder) wxe_meta_drop(d->recorder);
        d->recorder = 0;
        ReleaseGdiDC(p->recording);
    }
    while (p->count) DeleteEnhMetaFile(p->pages[--p->count]);
    *p = (PrintJob){.dc = dc};
    return 1;
}

int DeleteDC(Handle dc) {
    PrintJob *p = printer(dc);
    if (p) {
        AbortDoc(dc);
        p->dc = 0;
    }
    return ReleaseGdiDC(dc);
}

int EndPage(Handle dc) {
    PrintJob *p = printer(dc);
    if (!p || !p->recording) return -1;
    Context *d = context(dc);
    context(p->recording)->recorder = d->recorder;
    d->recorder = 0;
    Handle page = CloseEnhMetaFile(p->recording);
    p->recording = 0;
    if (!page) return AbortDoc(dc), -1;
    p->pages[p->count++] = page;
    return 1;
}

// Append the page number to the complete caller-supplied path. Directory
// components and extensions are never interpreted or replaced.
static int page_name(const PrintJob *p, unsigned page, uint16_t *name) {
    unsigned n = 0;
    while (p->output[n]) {
        name[n] = p->output[n];
        ++n;
    }
    if (page > 1) {
        if (n + (page >= 10 ? 7 : 6) >= 260) return 0;
        name[n++] = '.';
        if (page >= 10) name[n++] = '0' + page / 10;
        name[n++] = '0' + page % 10;
        name[n++] = '.';
        name[n++] = 'e';
        name[n++] = 'm';
        name[n++] = 'f';
    }
    name[n] = 0;
    return 1;
}

static int write_page(Handle file, Handle page) {
    unsigned n = GetEnhMetaFileBits(page, 0, 0), wrote = 0;
    uint8_t *bits = n ? HeapAlloc(GetProcessHeap(), 0, n) : 0;
    if (!bits) return 0;
    int ok = GetEnhMetaFileBits(page, n, bits) == n &&
             WriteFile(file, bits, n, &wrote, 0) && wrote == n;
    HeapFree(GetProcessHeap(), 0, bits);
    return ok;
}

int EndDoc(Handle dc) {
    PrintJob *p = printer(dc);
    if (!p || !p->count || p->recording) return -1;

    // Reserve all names with CREATE_NEW before writing any page. On a
    // collision only the files created by this job are candidates for cleanup.
    Handle files[PRINT_PAGES];
    uint16_t name[260];
    unsigned created = 0;
    while (created < p->count && page_name(p, created + 1, name)) {
        Handle f = CreateFileW(name, 0x40000000, 0, 0, 1, 0x80, 0);
        if (!f || f == (Handle)-1) break;
        files[created++] = f;
    }
    int ok = created == p->count;
    for (unsigned i = 0; i < created && ok; ++i)
        ok = write_page(files[i], p->pages[i]);
    for (unsigned i = 0; i < created; ++i)
        if (!CloseHandle(files[i])) ok = 0;
    if (!ok) {
        for (unsigned i = 0; i < created; ++i)
            if (page_name(p, i + 1, name)) DeleteFileW(name);
    }
    AbortDoc(dc);
    return ok ? 1 : -1;
}
