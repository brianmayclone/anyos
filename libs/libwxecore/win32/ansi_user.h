// SPDX-License-Identifier: MIT
// ANSI forms of text and accelerator calls for both Windows ABIs.
int __stdcall DrawTextExW(uintptr_t, u16 *, int, UserRect *, u32, void *);
DISPATCH_IMPORT uintptr_t __stdcall LoadAcceleratorsW(uintptr_t, const u16 *);

int WIN(DrawTextExA, 24) DrawTextExA(uintptr_t dc, char *text, int n, UserRect *r, u32 flags, void *params) {
    if (!text) return 0;
    int units = MultiByteToWideChar(0, 0, text, n, NULL, 0);
    u16 *wide = malloc(((size_t)units + 5) * 2);
    if (!wide) return 0;
    MultiByteToWideChar(0, 0, text, n, wide, units);
    int result = DrawTextExW(dc, wide, n < 0 ? -1 : units, r, flags & ~0x10000u, params); // no DT_MODIFYSTRING
    free(wide);
    return result;
}

uintptr_t WIN(LoadAcceleratorsA, 8) LoadAcceleratorsA(uintptr_t module, const char *name) {
    u16 wide[256];
    if ((uintptr_t)name <= UINT16_MAX) return LoadAcceleratorsW(module, (const u16 *)name);
    return MultiByteToWideChar(0, 0, name, -1, wide, 256) ? LoadAcceleratorsW(module, wide) : 0;
}
uintptr_t WIN(CreateAcceleratorTableA, 8) CreateAcceleratorTableA(const AccelEntry *entries, int count) {
    return CreateAcceleratorTableW(entries, count);
}
int WIN(CopyAcceleratorTableA, 12) CopyAcceleratorTableA(uintptr_t id, AccelEntry *out, int cap) {
    return CopyAcceleratorTableW(id, out, cap);
}
int WIN(TranslateAcceleratorA, 12) TranslateAcceleratorA(uintptr_t h, uintptr_t id, const WinMessage *msg) {
    return TranslateAcceleratorW(h, id, msg);
}
