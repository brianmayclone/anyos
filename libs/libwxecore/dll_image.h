// SPDX-License-Identifier: MIT
// Read only the DOS header and the COFF/optional header prefix. This
// identifies a DLL architecture without loading or running the server.
static unsigned dll_word(const uint8_t *p) { return p[0] | p[1] << 8; }
static unsigned dll_dword(const uint8_t *p) { return dll_word(p) | dll_word(p + 2) << 16; }

static int dll_image_matches(uintptr_t file, unsigned machine, unsigned magic) {
    uint8_t dos[64], pe[26];
    uint64_t size;
    unsigned got;
    if (!GetFileSizeEx(file, &size) || size < sizeof dos ||
        !ReadFile(file, dos, sizeof dos, &got, NULL) || got != sizeof dos || dll_word(dos) != 0x5a4d)
        return 0;
    unsigned off = dll_dword(dos + 60);
    if (off < sizeof dos || size - sizeof pe < off || !SetFilePointerEx(file, off, NULL, 0) ||
        !ReadFile(file, pe, sizeof pe, &got, NULL) || got != sizeof pe ||
        dll_dword(pe) != 0x4550 || !(dll_word(pe + 22) & 0x2000) || dll_word(pe + 20) < 2 ||
        dll_word(pe + 20) > size - off - 24)
        return 0;
    return dll_word(pe + 4) == machine && dll_word(pe + 24) == magic;
}
