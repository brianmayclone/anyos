// SPDX-License-Identifier: MIT
// One page per EMF. Keep all records in memory until EndDoc succeeds
// in creating a new file. No spooler, physical printer or implicit path.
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
typedef struct {
    Handle dc, recording, finished;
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
    if (!p || !p->output[0] || p->recording || p->finished) return -1;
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
    if (p->finished) DeleteEnhMetaFile(p->finished);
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
    p->finished = CloseEnhMetaFile(p->recording);
    p->recording = 0;
    if (!p->finished) return AbortDoc(dc), -1;
    return 1;
}

int EndDoc(Handle dc) {
    PrintJob *p = printer(dc);
    if (!p || !p->finished) return -1;
    unsigned n = GetEnhMetaFileBits(p->finished, 0, 0), wrote = 0;
    uint8_t *bits = n ? HeapAlloc(GetProcessHeap(), 0, n) : 0;
    int ok = 0;
    if (bits && GetEnhMetaFileBits(p->finished, n, bits) == n) {
        Handle f = CreateFileW(p->output, 0x40000000, 0, 0, 1, 0x80, 0);
        if (f && f != (Handle)-1) {
            ok = WriteFile(f, bits, n, &wrote, 0) && wrote == n;
            if (!CloseHandle(f)) ok = 0;
            if (!ok) DeleteFileW(p->output);
        }
    }
    if (bits) HeapFree(GetProcessHeap(), 0, bits);
    AbortDoc(dc);
    return ok ? 1 : -1;
}
